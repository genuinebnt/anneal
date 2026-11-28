//! Stored events and schema versioning. A `Stored` record is the envelope around an event: its place in the global
//! log, its stream and version, the command id that made it, and the JSON payload with its schema number.
//!
//! Events live forever, so old shapes are kept as stored and UPCAST on read (v1 -> v2). The bytes are never
//! rewritten.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::domain::{Account, CmdId, Event, evolve};

pub(crate) const SCHEMA: u32 = 2;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Stored {
    pub(crate) pos: u64, // position in the global log, gapless from 0
    pub(crate) stream: String,
    pub(crate) version: u64, // position in the stream, gapless from 1
    pub(crate) cmd: CmdId,
    pub(crate) print: u64, // fingerprint of the command, 0 when unknown (history written before fingerprints)
    pub(crate) ts: u64, // seconds; supplied by the writer's clock, never read inside decide/evolve
    pub(crate) schema: u32,
    pub(crate) payload: Value,
}

pub(crate) struct NewEvent {
    pub(crate) cmd: CmdId,
    pub(crate) print: u64,
    pub(crate) ts: u64,
    pub(crate) schema: u32,
    pub(crate) payload: Value,
}

impl NewEvent {
    pub(crate) fn current(cmd: impl Into<CmdId>, ts: u64, e: &Event) -> NewEvent {
        NewEvent {
            cmd: cmd.into(),
            print: 0,
            ts,
            schema: SCHEMA,
            payload: serde_json::to_value(e).expect("event serialises"),
        }
    }
}

/// One upcasting step: schema n -> n+1 for one event type. v1 used different field names and had no `reason`.
fn upcast_step(kind: &str, data: &mut Value) {
    let Some(obj) = data.as_object_mut() else {
        return;
    };
    match kind {
        "Deposited" => {
            if let Some(c) = obj.remove("cents") {
                obj.insert("amount".into(), c);
            }
        }
        "Withdrawn" => {
            if let Some(c) = obj.remove("amt") {
                obj.insert("amount".into(), c);
            }
            obj.entry("reason").or_insert(json!("legacy"));
        }
        _ => {}
    }
}

/// Old events are upcast IN MEMORY on read; the bytes on disk are never rewritten (history is immutable).
pub(crate) fn upcast(schema: u32, mut payload: Value) -> Value {
    for _ in schema..SCHEMA {
        let kind = payload["type"].as_str().unwrap_or_default().to_owned();
        if let Some(data) = payload.get_mut("data") {
            upcast_step(&kind, data);
        }
    }
    payload
}

/// An error for a schema this code does not know, or a payload that is not an event. A store checks every record with
/// this when it opens, so nothing it hands out can fail to decode later.
pub(crate) fn try_decode(s: &Stored) -> Result<Event, String> {
    if s.schema == 0 || s.schema > SCHEMA {
        return Err(format!("schema {} is not known here", s.schema));
    }
    serde_json::from_value(upcast(s.schema, s.payload.clone())).map_err(|e| e.to_string())
}

pub(crate) fn decode(s: &Stored) -> Event {
    try_decode(s).expect("every stored event was checked when it entered the store")
}

pub(crate) fn fold(acc: Account, s: &Stored) -> Account {
    debug_assert_eq!(acc.version + 1, s.version, "versions must be gapless");
    let mut next = evolve(acc, &decode(s));
    next.cmds.insert(s.cmd, s.print); // the envelope, not the event, carries the command id
    next
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stored(schema: u32, payload: Value) -> Stored {
        Stored {
            pos: 0,
            stream: "s".into(),
            version: 1,
            cmd: CmdId::Client(1),
            print: 0,
            ts: 0,
            schema,
            payload,
        }
    }

    #[test]
    fn a_v1_deposit_is_upcast_on_read() {
        let old = stored(1, json!({"type": "Deposited", "data": {"cents": 12}}));
        assert_eq!(decode(&old), Event::Deposited { amount: 12 });
        assert_eq!(
            old.payload["data"]["cents"], 12,
            "the record itself is unchanged"
        );
    }

    #[test]
    fn unknown_schemas_and_shapes_are_refused() {
        assert!(try_decode(&stored(0, json!({"type": "Opened"}))).is_err());
        assert!(try_decode(&stored(SCHEMA + 1, json!({"type": "Opened"}))).is_err());
        assert!(try_decode(&stored(SCHEMA, json!({"type": "Nonsense"}))).is_err());
        assert_eq!(
            try_decode(&stored(SCHEMA, json!({"type": "Opened"}))),
            Ok(Event::Opened)
        );
    }
}
