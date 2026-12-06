//! UMPIRE RPS-0 wasm ABI adapter.
//!
//! Exposes the authority over a fixed static buffer. See `docs/ABI.md` for the
//! exported surface. Implemented by the wasm/web workstream.

#![no_std]

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    loop {}
}

const IN_CAP: usize = 4096;
const OUT_CAP: usize = 8192;

static mut IN_BUF: [u8; IN_CAP] = [0; IN_CAP];
static mut OUT_BUF: [u8; OUT_CAP] = [0; OUT_CAP];
static mut OUT_LEN: usize = 0;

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
    unsafe { OUT_LEN as u32 }
}

/// Apply one JSON intent line from the input buffer. Returns bytes in the
/// output buffer, or a negative error code. Implemented by the workstream.
#[no_mangle]
pub extern "C" fn umpire_submit(len: u32) -> i32 {
    let _ = len;
    -1
}

/// Reset the authority to idle.
#[no_mangle]
pub extern "C" fn umpire_reset() {}

/// Write a document to the output buffer. kind: 0 manifest, 1 help, 2 manual.
#[no_mangle]
pub extern "C" fn umpire_doc(kind: u32) -> i32 {
    let _ = kind;
    -1
}

/// Write a snapshot to the output buffer; returns its length.
#[no_mangle]
pub extern "C" fn umpire_snapshot() -> i32 {
    -1
}

/// Restore a snapshot from the input buffer.
#[no_mangle]
pub extern "C" fn umpire_restore(len: u32) -> i32 {
    let _ = len;
    -1
}
