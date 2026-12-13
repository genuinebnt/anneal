//! Shape 6: build YOUR OWN crash test. The explorer of `cb-crash-consistency-fault-fs` takes a trace of system calls and a recovery
//! check. Here the trace is a protocol we invent: update a 24-byte value in place, protected by a journal. Three variants, one correct.
//! The skill is writing the CHECK: what must be true of every disk state recovery may meet?
use crash_consistency_fault_fs::{Config, Model, Verdict, explore, trace::Recorder};
use std::path::Path;

const OLD: &[u8; 24] = b"old value old value old!";
const NEW: &[u8; 24] = b"NEW VALUE NEW VALUE NEW!";

fn crc(data: &[u8]) -> u32 {
    data.iter().fold(!0u32, |mut c, &b| {
        c ^= b as u32;
        for _ in 0..8 {
            c = if c & 1 == 1 { (c >> 1) ^ 0xEDB8_8320 } else { c >> 1 };
        }
        c
    })
}

#[derive(Clone, Copy, PartialEq)]
enum Protocol {
    /// Overwrite the data in place with no journal. A crash can leave half old and half new.
    NoJournal,
    /// Journal first, but the journal is not fsynced before the in-place write: the journal may be lost while the data is half written.
    JournalNotSynced,
    /// Journal, fsync journal, write in place, fsync data, then clear the journal.
    Correct,
}

fn trace(p: Protocol) -> crash_consistency_fault_fs::Trace {
    let mut r = Recorder::new();
    let data = r.create("data");
    r.write_at(data, 0, OLD);
    r.fsync(data);
    r.fsync_dir(); // the initial state is durable
    r.start_here(); // crashes are explored from here on
    if p == Protocol::NoJournal {
        r.write_at(data, 0, NEW);
        r.fsync(data);
        r.marker("ACK");
        return r.trace;
    }
    let j = r.create("journal");
    let mut rec = (NEW.len() as u32).to_le_bytes().to_vec();
    rec.extend_from_slice(&crc(NEW).to_le_bytes());
    rec.extend_from_slice(NEW);
    r.write_at(j, 0, &rec);
    if p == Protocol::Correct {
        r.fsync(j);
        r.fsync_dir(); // the journal's NAME must be durable too
    }
    r.write_at(data, 0, NEW);
    r.fsync(data);
    r.marker("ACK"); // the caller is told the update is durable
    r.truncate(j, 0);
    r.fsync(j);
    r.trace
}

/// Recovery, and the check. Applies a valid journal, then demands the data be the old value or the new value, never a mixture,
/// and the new value if the update was acknowledged.
fn check(dir: &Path, acked: usize) -> Result<Verdict, String> {
    let mut data = std::fs::read(dir.join("data")).map_err(|e| format!("data file lost: {e}"))?;
    if let Ok(j) = std::fs::read(dir.join("journal")) {
        if j.len() >= 8 {
            let (len, sum) = (u32::from_le_bytes(j[0..4].try_into().unwrap()) as usize, u32::from_le_bytes(j[4..8].try_into().unwrap()));
            if j.len() >= 8 + len && crc(&j[8..8 + len]) == sum && len == NEW.len() {
                data = j[8..8 + len].to_vec(); // redo from the journal: idempotent, it just writes the whole new value
            }
        }
    }
    if data == NEW {
        Ok(Verdict::Fine)
    } else if data == OLD {
        if acked > 0 { Ok(Verdict::DurabilityLoss { acked, recovered: 0 }) } else { Ok(Verdict::Fine) }
    } else {
        Err(format!("torn value: {:?}", String::from_utf8_lossy(&data)))
    }
}

fn run(p: Protocol) -> crash_consistency_fault_fs::Report {
    explore(&trace(p), &Config { model: Model::Strict, sector: 8, ..Config::default() }, check)
}

#[test]
fn updating_in_place_without_a_journal_can_tear_the_value() {
    let r = run(Protocol::NoJournal);
    assert!(r.failure_count > 0, "{r:?}");
    assert!(r.failures[0].message.contains("torn value"), "{}", r.failures[0].message);
    println!("no journal: {} failing states; first: {}", r.failure_count, r.failures[0].message);
}

#[test]
fn a_journal_that_is_not_synced_first_does_not_protect_anything() {
    let r = run(Protocol::JournalNotSynced);
    assert!(r.failure_count > 0 || r.durability_losses > 0, "{r:?}");
    println!("journal not synced: {} failing states, {} durability losses; first: {:?}", r.failure_count, r.durability_losses, r.failures.first().map(|f| (&f.message, &f.lost)));
}

#[test]
fn the_correct_protocol_is_consistent_and_durable_in_every_reachable_state() {
    let r = run(Protocol::Correct);
    assert!(r.clean(), "{r:?}");
    assert!(r.states_checked > 20, "the explorer visited only {} states: is the trace what you meant?", r.states_checked);
    println!("correct protocol: {} crash points, {} states checked", r.crash_points, r.states_checked);
}
