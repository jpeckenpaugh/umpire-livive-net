//! UMPIRE RPS-0 native host. Adapter only: it submits intents and renders
//! events; it never owns rules.

use std::io::{Read, Write};
use std::process;

use umpire_core::{
    contract_fingerprint, help, manifest, manual, parse_intent, write_event_json, Event, Intent,
    Move, ParseError, RejectReason, State,
};

/// A command-line usage or input-file error. Always exits with status 2.
fn usage_error(message: &str) -> ! {
    eprintln!("umpire-cli: {message}");
    process::exit(2);
}

/// Wire-level parse errors surface at the adapter boundary. The ABI fixes the
/// mapping: bad move -> invalid_move, bad rounds -> bad_rounds, everything
/// else -> invalid_move.
fn reject_reason_for(error: ParseError) -> &'static str {
    match error {
        ParseError::BadMove => "invalid_move",
        ParseError::BadRounds => "bad_rounds",
        _ => "invalid_move",
    }
}

struct Options {
    seed: Option<u64>,
    rounds: u8,
    moves: Option<Vec<String>>,
    scenario: Option<String>,
    intent: bool,
    json: bool,
    doc: Option<Doc>,
}

enum Doc {
    Manifest,
    Help,
    Manual,
    Fingerprint,
}

impl Options {
    fn new() -> Self {
        Self {
            seed: None,
            rounds: 5,
            moves: None,
            scenario: None,
            intent: false,
            json: false,
            doc: None,
        }
    }
}

fn parse_args(args: &[String]) -> Options {
    let mut options = Options::new();
    let mut index = 0usize;

    while index < args.len() {
        let arg = args[index].as_str();
        match arg {
            "--seed" => {
                index += 1;
                let value = args
                    .get(index)
                    .unwrap_or_else(|| usage_error("--seed needs a value"));
                options.seed = Some(
                    value
                        .parse::<u64>()
                        .unwrap_or_else(|_| usage_error("--seed must be a u64")),
                );
            }
            "--rounds" => {
                index += 1;
                let value = args
                    .get(index)
                    .unwrap_or_else(|| usage_error("--rounds needs a value"));
                options.rounds = value
                    .parse::<u8>()
                    .unwrap_or_else(|_| usage_error("--rounds must be a u8"));
            }
            "--moves" => {
                index += 1;
                let value = args
                    .get(index)
                    .unwrap_or_else(|| usage_error("--moves needs a value"));
                options.moves = Some(value.split(',').map(str::to_string).collect());
            }
            "--scenario" => {
                index += 1;
                let value = args
                    .get(index)
                    .unwrap_or_else(|| usage_error("--scenario needs a path"));
                options.scenario = Some(value.clone());
            }
            "--intent" => options.intent = true,
            "--json" => options.json = true,
            "--manifest" => options.doc = Some(Doc::Manifest),
            "--help" => options.doc = Some(Doc::Help),
            "--manual" => options.doc = Some(Doc::Manual),
            "--fingerprint" => options.doc = Some(Doc::Fingerprint),
            other => usage_error(&format!("unknown argument `{other}`")),
        }
        index += 1;
    }

    options
}

struct Runner {
    state: State,
    json: bool,
    rejected: bool,
    completed: bool,
    last_player: Option<Move>,
    last_ai: Option<Move>,
}

impl Runner {
    fn new(json: bool) -> Self {
        Self {
            state: State::new(),
            json,
            rejected: false,
            completed: false,
            last_player: None,
            last_ai: None,
        }
    }

    fn emit_event(&mut self, event: Event) {
        if self.json {
            let mut buf = [0u8; 256];
            let len = write_event_json(&mut buf, event)
                .unwrap_or_else(|| usage_error("event did not fit in 256 bytes"));
            let stdout = std::io::stdout();
            let mut out = stdout.lock();
            out.write_all(&buf[..len]).expect("write stdout");
            out.write_all(b"\n").expect("write stdout");
        } else {
            self.render_human(event);
        }
    }

    fn render_human(&self, event: Event) {
        let mut line = String::new();
        match event {
            Event::MatchStarted { seed, rounds } => {
                line = format!(
                    "RPS_BEGIN {} {} 0x{:016x}",
                    seed,
                    rounds,
                    contract_fingerprint()
                );
            }
            Event::RoundResolved {
                round,
                outcome,
                wins,
                losses,
                draws,
            } => {
                let you = self.last_player.map(Move::as_char).unwrap_or('?');
                let ai = self.last_ai.map(Move::as_char).unwrap_or('?');
                line = format!(
                    "ROUND {} YOU {} AI {} RESULT {} SCORE {}-{}-{}",
                    round,
                    you,
                    ai,
                    outcome.as_str(),
                    wins,
                    losses,
                    draws
                );
            }
            Event::MatchOver {
                wins,
                losses,
                draws,
                hash,
            } => {
                line = format!(
                    "RPS_END W {} L {} D {} HASH 0x{:016x}",
                    wins, losses, draws, hash
                );
            }
            Event::Rejected { reason } => {
                line = format!("REJECT {}", reason.as_str());
            }
            // MoveAccepted/AiMoved carry no canonical human line of their own.
            Event::MoveAccepted { .. } | Event::AiMoved { .. } => {}
        }

        if !line.is_empty() {
            let stdout = std::io::stdout();
            let mut out = stdout.lock();
            out.write_all(line.as_bytes()).expect("write stdout");
            out.write_all(b"\n").expect("write stdout");
        }
    }

    fn track(&mut self, event: Event) {
        match event {
            Event::MoveAccepted { mv, .. } => self.last_player = Some(mv),
            Event::AiMoved { mv, .. } => self.last_ai = Some(mv),
            Event::MatchOver { .. } => self.completed = true,
            Event::Rejected { .. } => self.rejected = true,
            Event::MatchStarted { .. } | Event::RoundResolved { .. } => {}
        }
    }

    fn apply(&mut self, intent: Intent) {
        let events: Vec<Event> = self.state.apply(intent).iter().collect();
        for event in events {
            self.track(event);
            self.emit_event(event);
        }
    }

    fn reject(&mut self, reason: &str) {
        self.rejected = true;
        let event = Event::Rejected {
            reason: match reason {
                "invalid_move" => RejectReason::InvalidMove,
                "out_of_turn" => RejectReason::OutOfTurn,
                "match_over" => RejectReason::MatchOver,
                "bad_rounds" => RejectReason::BadRounds,
                _ => RejectReason::NoMatch,
            },
        };
        self.emit_event(event);
    }

    fn process_line(&mut self, line: &[u8]) {
        match parse_intent(line) {
            Ok(intent) => self.apply(intent),
            Err(error) => self.reject(reject_reason_for(error)),
        }
    }
}

fn process_transcript(runner: &mut Runner, text: &str) {
    for line in text.lines() {
        if line.trim().is_empty() {
            continue;
        }
        runner.process_line(line.as_bytes());
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let options = parse_args(&args);

    if let Some(doc) = options.doc {
        match doc {
            Doc::Manifest => print!("{}", manifest()),
            Doc::Help => print!("{}", help()),
            Doc::Manual => print!("{}", manual()),
            Doc::Fingerprint => println!("0x{:016x}", contract_fingerprint()),
        }
        return;
    }

    if options.scenario.is_some() && options.intent {
        usage_error("--scenario and --intent are mutually exclusive");
    }

    let has_source = options.scenario.is_some() || options.intent;
    if !has_source && options.seed.is_none() {
        usage_error("--seed is required unless --scenario or --intent is used");
    }
    if options.moves.is_some() && options.seed.is_none() {
        usage_error("--moves requires --seed");
    }

    let mut runner = Runner::new(options.json);

    if let Some(path) = options.scenario {
        let text = std::fs::read_to_string(&path)
            .unwrap_or_else(|error| usage_error(&format!("cannot read {path}: {error}")));
        process_transcript(&mut runner, &text);
    } else if options.intent {
        let mut text = String::new();
        std::io::stdin()
            .read_to_string(&mut text)
            .unwrap_or_else(|error| usage_error(&format!("cannot read stdin: {error}")));
        process_transcript(&mut runner, &text);
    } else if let Some(seed) = options.seed {
        runner.apply(Intent::NewMatch {
            seed,
            rounds: options.rounds,
        });
        if let Some(moves) = options.moves {
            for token in moves {
                let trimmed = token.trim();
                let mut chars = trimmed.chars();
                match chars.next().and_then(Move::parse) {
                    Some(mv) if chars.next().is_none() => {
                        runner.apply(Intent::PlayMove { mv });
                    }
                    _ => runner.reject("invalid_move"),
                }
            }
        }
    }

    if runner.rejected {
        process::exit(3);
    }
    process::exit(0);
}
