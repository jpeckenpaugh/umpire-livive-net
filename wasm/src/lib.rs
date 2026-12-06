//! UMPIRE RPS-0 wasm ABI adapter.
//!
//! Exposes the authority over fixed static buffers. See `docs/ABI.md` for the
//! exported surface. This crate is an adapter only: all rules, parsing, event
//! encoding, and hashing live in `umpire-core`.
//!
//! # Snapshot format
//!
//! `umpire_snapshot` writes one compact canonical JSON object with a fixed key
//! order, no whitespace:
//!
//! ```text
//! {"phase":"playing","round":2,"rounds":5,"seed":42,"wins":1,"losses":0,"draws":0,"commitment":"0x0123456789abcdef","moves_this_round":0}
//! ```
//!
//! - `phase` is `idle`, `playing`, or `match_over`.
//! - `commitment` is lowercase `0x` + 16 zero-padded hex digits.
//! - `umpire_restore` accepts keys in any order, tolerates JSON whitespace, and
//!   requires every field exactly once with no unknown keys. A malformed or
//!   incomplete snapshot returns `-3` and leaves the authority untouched.

#![no_std]

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    loop {}
}

use umpire_core::{parse_intent, write_event_json, Event, ParseError, Phase, RejectReason, State};

const IN_CAP: usize = 4096;
const OUT_CAP: usize = 8192;

static mut IN_BUF: [u8; IN_CAP] = [0; IN_CAP];
static mut OUT_BUF: [u8; OUT_CAP] = [0; OUT_CAP];
static mut OUT_LEN: usize = 0;
static mut STATE: State = State::new();

/// Build provenance, injected by `build.rs`. Shape: `commit=… rustc=… target=…
/// profile=…`.
const PROVENANCE: &str = env!("UMPIRE_PROVENANCE");

// ---------------------------------------------------------------------------
// Static-buffer access helpers.
//
// wasm32 is single-threaded; each export is a complete critical section. Using
// `addr_of!`/`addr_of_mut!` avoids creating references to `static mut` items,
// which the compiler lints against.
// ---------------------------------------------------------------------------

#[inline]
fn in_slice(len: usize) -> &'static [u8] {
    // SAFETY: `len` is checked by callers against `IN_CAP`; single-threaded.
    unsafe { core::slice::from_raw_parts(core::ptr::addr_of!(IN_BUF) as *const u8, len) }
}

#[inline]
fn out_slice_mut() -> &'static mut [u8] {
    // SAFETY: single-threaded wasm; the caller holds the only live borrow.
    unsafe { core::slice::from_raw_parts_mut(core::ptr::addr_of_mut!(OUT_BUF) as *mut u8, OUT_CAP) }
}

#[inline]
fn state() -> State {
    // SAFETY: `State` is `Copy`; single-threaded.
    unsafe { *core::ptr::addr_of!(STATE) }
}

#[inline]
fn set_state(next: State) {
    // SAFETY: single-threaded write of a `Copy` value.
    unsafe {
        *core::ptr::addr_of_mut!(STATE) = next;
    }
}

#[inline]
fn set_out_len(len: usize) {
    // SAFETY: single-threaded.
    unsafe {
        *core::ptr::addr_of_mut!(OUT_LEN) = len;
    }
}

#[inline]
fn out_len() -> usize {
    // SAFETY: single-threaded read.
    unsafe { *core::ptr::addr_of!(OUT_LEN) }
}

// ---------------------------------------------------------------------------
// Fixed-slice formatter (no alloc).
// ---------------------------------------------------------------------------

struct SliceWriter<'a> {
    buf: &'a mut [u8],
    len: usize,
}

impl<'a> SliceWriter<'a> {
    fn new(buf: &'a mut [u8]) -> Self {
        Self { buf, len: 0 }
    }
}

impl core::fmt::Write for SliceWriter<'_> {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let bytes = s.as_bytes();
        let end = self.len.checked_add(bytes.len()).ok_or(core::fmt::Error)?;
        if end > self.buf.len() {
            return Err(core::fmt::Error);
        }
        self.buf[self.len..end].copy_from_slice(bytes);
        self.len = end;
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Exports.
// ---------------------------------------------------------------------------

#[no_mangle]
pub extern "C" fn umpire_abi_version() -> u32 {
    umpire_core::ABI_VERSION
}

#[no_mangle]
pub extern "C" fn umpire_fingerprint_lo() -> u32 {
    umpire_core::contract_fingerprint() as u32
}

#[no_mangle]
pub extern "C" fn umpire_fingerprint_hi() -> u32 {
    (umpire_core::contract_fingerprint() >> 32) as u32
}

#[no_mangle]
pub extern "C" fn umpire_in_ptr() -> *mut u8 {
    core::ptr::addr_of_mut!(IN_BUF) as *mut u8
}

#[no_mangle]
pub extern "C" fn umpire_in_cap() -> u32 {
    IN_CAP as u32
}

#[no_mangle]
pub extern "C" fn umpire_out_ptr() -> *const u8 {
    core::ptr::addr_of!(OUT_BUF) as *const u8
}

#[no_mangle]
pub extern "C" fn umpire_out_len() -> u32 {
    out_len() as u32
}

/// Apply one JSON intent line from the input buffer. Returns bytes in the
/// output buffer, or a negative error code.
///
/// Parse errors are reported as a canonical `rejected` event line at the
/// adapter boundary; they never panic and never mutate state.
#[no_mangle]
pub extern "C" fn umpire_submit(len: u32) -> i32 {
    let len = len as usize;
    if len > IN_CAP {
        set_out_len(0);
        return -1;
    }

    let intent = match parse_intent(&in_slice(len)) {
        Ok(intent) => intent,
        Err(err) => {
            let reason = match err {
                ParseError::BadMove => RejectReason::InvalidMove,
                ParseError::BadRounds => RejectReason::BadRounds,
                _ => RejectReason::InvalidMove,
            };
            return write_single_event(Event::Rejected { reason });
        }
    };

    let log = {
        let mut next = state();
        let log = next.apply(intent);
        set_state(next);
        log
    };

    let out = out_slice_mut();
    let mut pos = 0usize;
    for event in log.iter() {
        let end = match write_event_json(&mut out[pos..], event) {
            Some(n) => pos + n,
            None => {
                set_out_len(0);
                return -4;
            }
        };
        if end >= OUT_CAP {
            set_out_len(0);
            return -4;
        }
        out[end] = b'\n';
        pos = end + 1;
    }

    set_out_len(pos);
    pos as i32
}

/// Reset the authority to idle.
#[no_mangle]
pub extern "C" fn umpire_reset() {
    set_state(State::new());
    set_out_len(0);
}

/// Write a document to the output buffer. kind: 0 manifest, 1 help, 2 manual.
#[no_mangle]
pub extern "C" fn umpire_doc(kind: u32) -> i32 {
    let doc = match kind {
        0 => umpire_core::manifest(),
        1 => umpire_core::help(),
        2 => umpire_core::manual(),
        _ => {
            set_out_len(0);
            return -2;
        }
    };
    let bytes = doc.as_bytes();
    if bytes.len() > OUT_CAP {
        set_out_len(0);
        return -4;
    }
    out_slice_mut()[..bytes.len()].copy_from_slice(bytes);
    set_out_len(bytes.len());
    bytes.len() as i32
}

/// Write a snapshot to the output buffer; returns its length.
#[no_mangle]
pub extern "C" fn umpire_snapshot() -> i32 {
    let state = state();
    let phase = phase_str(state.phase);

    let out = out_slice_mut();
    let mut writer = SliceWriter::new(out);
    let result = {
        use core::fmt::Write as _;
        write!(
            writer,
            "{{\"phase\":\"{}\",\"round\":{},\"rounds\":{},\"seed\":{},\
             \"wins\":{},\"losses\":{},\"draws\":{},\
             \"commitment\":\"0x{:016x}\",\"moves_this_round\":{}}}",
            phase,
            state.round,
            state.rounds,
            state.seed,
            state.wins,
            state.losses,
            state.draws,
            state.commitment,
            state.moves_this_round
        )
    };

    match result {
        Ok(()) => {
            let len = writer.len;
            set_out_len(len);
            len as i32
        }
        Err(_) => {
            set_out_len(0);
            -4
        }
    }
}

/// Restore a snapshot from the input buffer. Returns 0 on success, negative on
/// error (`-1` bad length, `-3` malformed snapshot).
#[no_mangle]
pub extern "C" fn umpire_restore(len: u32) -> i32 {
    let len = len as usize;
    if len > IN_CAP {
        return -1;
    }
    match parse_snapshot(&in_slice(len)) {
        Some(next) => {
            set_state(next);
            0
        }
        None => -3,
    }
}

/// Pointer to the build provenance string (NUL-free; length from
/// `umpire_provenance_len`).
#[no_mangle]
pub extern "C" fn umpire_provenance() -> *const u8 {
    PROVENANCE.as_ptr()
}

#[no_mangle]
pub extern "C" fn umpire_provenance_len() -> u32 {
    PROVENANCE.len() as u32
}

// ---------------------------------------------------------------------------
// Snapshot parsing.
// ---------------------------------------------------------------------------

fn phase_str(phase: Phase) -> &'static str {
    match phase {
        Phase::Idle => "idle",
        Phase::Playing => "playing",
        Phase::MatchOver => "match_over",
    }
}

fn phase_from_str(text: &[u8]) -> Option<Phase> {
    match text {
        b"idle" => Some(Phase::Idle),
        b"playing" => Some(Phase::Playing),
        b"match_over" => Some(Phase::MatchOver),
        _ => None,
    }
}

fn write_single_event(event: Event) -> i32 {
    let out = out_slice_mut();
    let len = match write_event_json(out, event) {
        Some(n) => n,
        None => {
            set_out_len(0);
            return -4;
        }
    };
    if len >= OUT_CAP {
        set_out_len(0);
        return -4;
    }
    out[len] = b'\n';
    let total = len + 1;
    set_out_len(total);
    total as i32
}

/// Minimal cursor over the snapshot JSON. Not a general parser.
struct Scan<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Scan<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    fn eof(&self) -> bool {
        self.pos >= self.bytes.len()
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn bump(&mut self) {
        self.pos += 1;
    }

    fn skip_ws(&mut self) {
        while let Some(byte) = self.peek() {
            if matches!(byte, b' ' | b'\t' | b'\r' | b'\n') {
                self.bump();
            } else {
                break;
            }
        }
    }

    fn expect(&mut self, byte: u8) -> Option<()> {
        if self.peek() == Some(byte) {
            self.bump();
            Some(())
        } else {
            None
        }
    }

    /// Parse a JSON string. Escapes are rejected (the schema has none).
    fn string(&mut self) -> Option<&'a [u8]> {
        self.expect(b'"')?;
        let start = self.pos;
        while let Some(byte) = self.peek() {
            match byte {
                b'"' => {
                    let value = &self.bytes[start..self.pos];
                    self.bump();
                    return Some(value);
                }
                b'\\' => return None,
                0x00..=0x1f => return None,
                _ => self.bump(),
            }
        }
        None
    }

    /// Parse an unsigned decimal integer into `u64`.
    fn u64(&mut self) -> Option<u64> {
        let mut value: u64 = 0;
        let mut digits = 0usize;
        while let Some(byte) = self.peek() {
            if !byte.is_ascii_digit() {
                break;
            }
            value = value.checked_mul(10)?.checked_add(u64::from(byte - b'0'))?;
            digits += 1;
            self.bump();
        }
        if digits == 0 {
            return None;
        }
        if let Some(byte) = self.peek() {
            if byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'.' {
                return None;
            }
        }
        Some(value)
    }

    /// Parse a `"0x…"` commitment string into `u64`.
    fn hex_u64(&mut self) -> Option<u64> {
        let text = self.string()?;
        let digits = text
            .strip_prefix(b"0x")
            .or_else(|| text.strip_prefix(b"0X"))?;
        if digits.is_empty() || digits.len() > 16 {
            return None;
        }
        let mut value: u64 = 0;
        for &byte in digits {
            let nibble = match byte {
                b'0'..=b'9' => u64::from(byte - b'0'),
                b'a'..=b'f' => u64::from(byte - b'a') + 10,
                b'A'..=b'F' => u64::from(byte - b'A') + 10,
                _ => return None,
            };
            value = value.checked_mul(16)?.checked_add(nibble)?;
        }
        Some(value)
    }

    fn u8_value(&mut self) -> Option<u8> {
        let value = self.u64()?;
        if value > u64::from(u8::MAX) {
            return None;
        }
        Some(value as u8)
    }
}

#[derive(Default)]
struct Fields {
    phase: Option<Phase>,
    round: Option<u8>,
    rounds: Option<u8>,
    seed: Option<u64>,
    wins: Option<u8>,
    losses: Option<u8>,
    draws: Option<u8>,
    commitment: Option<u64>,
    moves_this_round: Option<u8>,
}

fn parse_snapshot(bytes: &[u8]) -> Option<State> {
    let mut scan = Scan::new(bytes);
    let mut fields = Fields::default();

    scan.skip_ws();
    scan.expect(b'{')?;
    scan.skip_ws();

    if scan.peek() == Some(b'}') {
        scan.bump();
    } else {
        loop {
            scan.skip_ws();
            let key = scan.string()?;
            scan.skip_ws();
            scan.expect(b':')?;
            scan.skip_ws();

            match key {
                b"phase" => {
                    if fields.phase.is_some() {
                        return None;
                    }
                    fields.phase = Some(phase_from_str(scan.string()?)?);
                }
                b"round" => {
                    if fields.round.is_some() {
                        return None;
                    }
                    fields.round = Some(scan.u8_value()?);
                }
                b"rounds" => {
                    if fields.rounds.is_some() {
                        return None;
                    }
                    fields.rounds = Some(scan.u8_value()?);
                }
                b"seed" => {
                    if fields.seed.is_some() {
                        return None;
                    }
                    fields.seed = Some(scan.u64()?);
                }
                b"wins" => {
                    if fields.wins.is_some() {
                        return None;
                    }
                    fields.wins = Some(scan.u8_value()?);
                }
                b"losses" => {
                    if fields.losses.is_some() {
                        return None;
                    }
                    fields.losses = Some(scan.u8_value()?);
                }
                b"draws" => {
                    if fields.draws.is_some() {
                        return None;
                    }
                    fields.draws = Some(scan.u8_value()?);
                }
                b"commitment" => {
                    if fields.commitment.is_some() {
                        return None;
                    }
                    fields.commitment = Some(scan.hex_u64()?);
                }
                b"moves_this_round" => {
                    if fields.moves_this_round.is_some() {
                        return None;
                    }
                    fields.moves_this_round = Some(scan.u8_value()?);
                }
                _ => return None,
            }

            scan.skip_ws();
            match scan.peek() {
                Some(b',') => scan.bump(),
                Some(b'}') => {
                    scan.bump();
                    break;
                }
                _ => return None,
            }
        }
    }

    scan.skip_ws();
    if !scan.eof() {
        return None;
    }

    Some(State {
        phase: fields.phase?,
        round: fields.round?,
        rounds: fields.rounds?,
        seed: fields.seed?,
        wins: fields.wins?,
        losses: fields.losses?,
        draws: fields.draws?,
        commitment: fields.commitment?,
        moves_this_round: fields.moves_this_round?,
    })
}
