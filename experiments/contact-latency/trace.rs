use std::{
    cell::Cell,
    sync::Mutex,
    time::{Duration, Instant},
};

pub const CAPTURE: usize = 0;
pub const SUGGEST: usize = 1;
pub const LUA: usize = 2;
pub const LOOKUP: usize = 3;
pub const UI: usize = 4;
pub const SCORE: usize = 5;
pub const ROWS: usize = 6;
pub const FACTS: usize = 7;
pub const ORDER: usize = 8;
pub const SIZE_CHECK: usize = 9;
pub const REFERENCE: usize = 10;
pub const MODULE: usize = 11;
pub const MARSHAL: usize = 12;
pub const EVALUATE: usize = 13;
pub const VALIDATE: usize = 14;
pub const DECODE: usize = 15;
pub const GC: usize = 16;
pub const RESULT_CHECK: usize = 17;
pub const SCORE_MAP: usize = 18;

pub const PHASE_NAMES: [&str; 19] = [
    "capture",
    "suggestions",
    "lua_keys",
    "worked_lookup",
    "ui_update",
    "rescore",
    "contact_rows",
    "score_facts",
    "score_order",
    "score_size_check",
    "score_reference",
    "score_module",
    "score_marshal",
    "score_lua",
    "score_validate_value",
    "score_decode",
    "score_gc",
    "score_result_check",
    "score_map",
];
pub const COUNT: usize = PHASE_NAMES.len();

thread_local! {
    static PHASES: Cell<[Duration; COUNT]> = const { Cell::new([Duration::ZERO; COUNT]) };
}

pub struct Span(usize, Instant);

pub fn span(phase: usize) -> Span {
    Span(phase, Instant::now())
}

impl Drop for Span {
    fn drop(&mut self) {
        let mut phases = PHASES.get();
        phases[self.0] += self.1.elapsed();
        PHASES.set(phases);
    }
}

#[derive(Default)]
pub struct WorkerTrace {
    pub contact_start: Option<Instant>,
    pub contact: Option<Instant>,
    pub serial_start: Option<Instant>,
    pub serial_commit: Option<Instant>,
    pub ledger_lookup: Duration,
    pub historical_lookup: Duration,
    pub serial_sync: Duration,
    pub checkpoint_lock: Duration,
    pub checkpoint_work: Duration,
    pub checkpoint_commit: Duration,
    pub write_lock: Duration,
    pub write_commit: Duration,
    pub score_phases: Option<[Duration; COUNT]>,
}

static WORKER: Mutex<Option<WorkerTrace>> = Mutex::new(None);

pub fn contact_start() {
    if let Some(trace) = WORKER.lock().unwrap().as_mut() {
        trace.contact_start = Some(Instant::now());
    }
}

pub fn contact_commit() {
    if let Some(trace) = WORKER.lock().unwrap().as_mut() {
        trace.contact = Some(Instant::now());
    }
}

pub fn serial_start() {
    if let Some(trace) = WORKER.lock().unwrap().as_mut() {
        trace.serial_start = Some(Instant::now());
    }
}

pub fn serial_commit() {
    if let Some(trace) = WORKER.lock().unwrap().as_mut() {
        trace.serial_commit = Some(Instant::now());
    }
}

pub fn serial_phase(phase: &str, started: Instant) {
    if let Some(trace) = WORKER.lock().unwrap().as_mut() {
        let elapsed = started.elapsed();
        match phase {
            "ledger" => trace.ledger_lookup = elapsed,
            "history" => trace.historical_lookup = elapsed,
            "sync" => trace.serial_sync = elapsed,
            _ => unreachable!("unknown serial phase"),
        }
    }
}

pub fn sqlite_phase(phase: &str, started: Instant) {
    if let Some(trace) = WORKER.lock().unwrap().as_mut() {
        let elapsed = started.elapsed();
        match phase {
            "checkpoint_lock" => trace.checkpoint_lock = elapsed,
            "checkpoint_work" => trace.checkpoint_work = elapsed,
            "checkpoint_commit" => trace.checkpoint_commit = elapsed,
            "write_lock" => trace.write_lock = elapsed,
            "write_commit" => trace.write_commit = elapsed,
            _ => unreachable!("unknown SQLite phase"),
        }
    }
}

thread_local! {
    pub static ATOMIC_SERIAL: Cell<bool> = const { Cell::new(false) };
}

pub fn score_job<T>(work: impl FnOnce() -> T) -> T {
    PHASES.set([Duration::ZERO; COUNT]);
    let scoring = span(SCORE);
    let output = work();
    drop(scoring);
    if let Some(trace) = WORKER.lock().unwrap().as_mut() {
        trace.score_phases = Some(PHASES.get());
    }
    output
}

pub fn begin() {
    PHASES.set([Duration::ZERO; COUNT]);
    *WORKER.lock().unwrap() = Some(WorkerTrace::default());
}

pub fn finish() -> ([Duration; COUNT], WorkerTrace) {
    let worker = WORKER.lock().unwrap().take().unwrap();
    let mut phases = PHASES.get();
    if let Some(scoring) = worker.score_phases {
        phases[SCORE] = scoring[SCORE];
        phases[FACTS..].copy_from_slice(&scoring[FACTS..]);
    }
    (phases, worker)
}
