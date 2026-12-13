//! Layer 2's check: each attribute does what it says, and each failure says why.

use crate::attributes::{Cmd, Event, Id, Page, Query, Server};
use crate::impls::HumanDuration;

pub fn attributes_demo() {
    let json = r#"{"hostName":"a.example","timeout":"1h30m","secret":"00ff10","region":"  eu-west ","perms":["read","write"]}"#;
    let s: Server = serde_json::from_str(json).unwrap();
    assert_eq!(s.port, 8080, "default fn");
    assert_eq!(s.request_timeout, HumanDuration(5400), "alias");
    assert_eq!(s.secret, [0, 255, 16], "with = module");
    assert_eq!(s.region, "eu-west", "deserialize_with trims");
    let out = serde_json::to_string(&s).unwrap();
    assert!(
        out.contains(r#""requestTimeout":"1h30m""#) && out.contains(r#""region":"EU-WEST""#),
        "{out}"
    );
    assert!(!out.contains("tlsCert"), "skip_serializing_if drops None");
    let e = serde_json::from_str::<Server>(&json.replace("hostName", "hostname"))
        .unwrap_err()
        .to_string();
    assert!(
        e.contains("unknown field `hostname`, expected one of `hostName`"),
        "{e}"
    );
    let e = serde_json::from_str::<Server>(
        r#"{"hostName":"x","secret":"abc","requestTimeout":1,"region":""}"#,
    )
    .unwrap_err()
    .to_string();
    assert!(e.contains("odd length"), "{e}");
    // errors inside nested hand-written code still carry the JSON line/column
    assert!(e.contains("line 1 column"), "{e}");
    let e = serde_json::from_str::<Server>(
        r#"{"hostName":"x","secret":"+f","requestTimeout":1,"region":""}"#,
    )
    .unwrap_err()
    .to_string();
    assert!(
        e.contains("not a hex digit: '+'"),
        "a sign is not a hex digit: {e}"
    );

    let q: Query = serde_json::from_str(r#"{"q":"cats","per_page":10,"utm":"a","n":5}"#).unwrap();
    assert_eq!(
        q.page,
        Page {
            page: 1,
            per_page: 10
        }
    );
    assert_eq!(q.extra.len(), 2);
    assert_eq!(serde_json::to_value(&q).unwrap()["utm"], "a");

    assert_eq!(serde_json::from_str::<Id>("7").unwrap(), Id::Num(7));
    assert_eq!(
        serde_json::from_str::<Id>("\"x\"").unwrap(),
        Id::Text("x".into())
    );
    let e = serde_json::from_str::<Id>("[1]").unwrap_err().to_string();
    assert!(
        e.contains("data did not match any variant of untagged enum Id"),
        "{e}"
    ); // no hint WHICH variant or why
    let e = serde_json::from_str::<Id>("-1").unwrap_err().to_string();
    assert!(
        e.contains("did not match any variant"),
        "-1 is neither u64 nor String: {e}"
    );

    let ev: Event = serde_json::from_str(r#"{"t":"Click","c":{"x":1,"y":2}}"#).unwrap();
    assert_eq!(ev, Event::Click { x: 1, y: 2 });
    assert_eq!(
        serde_json::to_string(&Event::Key('q')).unwrap(),
        r#"{"t":"Key","c":"q"}"#
    );
    assert_eq!(
        serde_json::from_str::<Event>(r#"{"t":"Quit"}"#).unwrap(),
        Event::Quit
    );
    let e = serde_json::from_str::<Event>(r#"{"t":"Zoom","c":1}"#)
        .unwrap_err()
        .to_string();
    assert!(
        e.contains("unknown variant `Zoom`, expected one of `Click`, `Key`, `Quit`"),
        "{e}"
    );
    let e = serde_json::from_str::<Event>(r#"{"t":"Click"}"#)
        .unwrap_err()
        .to_string();
    assert!(e.contains("missing field `c`"), "{e}");

    assert_eq!(
        serde_json::from_str::<Cmd>(r#"{"kind":"run","prog":"ls"}"#).unwrap(),
        Cmd::Run { prog: "ls".into() }
    );
    assert!(
        serde_json::from_str::<Cmd>(r#"{"prog":"ls"}"#)
            .unwrap_err()
            .to_string()
            .contains("missing field `kind`")
    );
    // internal tagging reports the inner type error well, unlike untagged:
    let e = serde_json::from_str::<Cmd>(r#"{"kind":"run","prog":5}"#)
        .unwrap_err()
        .to_string();
    assert!(
        e.contains("invalid type: integer `5`, expected a string"),
        "{e}"
    );
    println!(
        "2. attributes: defaults, alias, with, flatten, tagged enums verified; untagged error: {:?}",
        "data did not match any variant of untagged enum Id"
    );
}
