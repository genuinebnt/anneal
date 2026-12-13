//! The scripted protocol session the binary prints, with every reply checked, and mangled lines that must not
//! panic.

use crate::checks::support::logical;
use crate::config::Config;
use crate::db::Db;
use crate::protocol::execute;
use crate::util::Rng;

// ============================================================ verification: protocol ============================================================
pub fn scripted_session() {
    let db = Db::new(Config::default());
    // (request, expected reply or reply prefix)
    let script: &[(&str, &str)] = &[
        (
            "CREATE songs dim=3 metric=l2 fields=genre:keyword,year:int,live:bool,title:text",
            "+OK",
        ),
        (
            "CREATE songs dim=3",
            "-ERR collection 'songs' already exists",
        ),
        (
            "INSERT songs 1 [1,0,0] genre=\"jazz\" year=1959 title=\"blue river\"",
            "+OK",
        ),
        (
            "INSERT songs 2 [0.9,0.1,0] genre=\"jazz\" year=1965 live=true title=\"green river\"",
            "+OK",
        ),
        (
            "INSERT songs 3 [0,1,0] genre=\"rock\" year=1971 title=\"red stone\"",
            "+OK",
        ),
        (
            "INSERT songs 4 [0,0,1] genre=\"folk\" year=1999 live=false title=\"blue cloud\"",
            "+OK",
        ),
        ("INSERT songs 4 [0,0,1]", "-ERR duplicate id 4"),
        (
            "INSERT songs 5 [1,2]",
            "-ERR schema violation: vector has 2 dimensions",
        ),
        (
            "SEARCH songs [1,0,0] TOP 3",
            "*3\n1 0.0000\n2 0.0200\n3 2.0000",
        ),
        (
            "SEARCH songs [1,0,0] TOP 3 WHERE genre = \"jazz\" and year in 1960..1969",
            "*1\n2 0.0200",
        ),
        (
            "SEARCH songs [1,0,0] WHERE not live = true THRESHOLD 1.5",
            "*1\n1 0.0000",
        ),
        ("SEARCH songs TEXT \"blue river\" TOP 3", "*3\n1 "),
        (
            "SEARCH songs [0,0,1] TEXT \"river\" TOP 2 WHERE year < 1970",
            "*2\n",
        ),
        (
            "SEARCH songs [1,0,0] WHERE colour = 1",
            "-ERR schema violation: unknown field 'colour'",
        ),
        (
            "SEARCH songs [1,0,0] WHERE year >",
            "-ERR filter syntax error",
        ),
        ("UPSERT songs 3 [1,0.05,0] genre=\"jazz\" year=1961", "+OK"),
        ("COUNT songs WHERE genre in [\"jazz\", \"folk\"]", ":4"),
        ("FLUSH songs", ":1"),
        ("DELETE songs 1", ":1"),
        ("DELETE songs 1", ":0"),
        ("GET songs 1", "_"),
        ("GET songs 3", "+[1,0.05,0] genre=\"jazz\" year=1961"),
        ("COMPACT songs", ":1"),
        ("CHECKPOINT", "+OK"),
        ("SEARCH songs [1,0,0] TOP 2 EXACT", "*2\n3 0.0025\n2 0.0200"),
        ("DROP songs", "-ERR bad query: unknown command"),
    ];
    println!("\n=== scripted session ===");
    for (request, expected) in script {
        let reply = execute(&db, request);
        println!("> {request}\n{reply}");
        assert!(
            reply.starts_with(expected),
            "{request:?}: expected {expected:?}, got {reply:?}"
        );
    }
    let before = logical(&db);
    let db = Db::open(db.into_disk(), Config::default()).unwrap();
    assert_eq!(logical(&db), before);
    println!(
        "> (restart)\n> COUNT songs\n{}",
        execute(&db, "COUNT songs")
    );
    assert_eq!(execute(&db, "COUNT songs"), ":3");
    assert!(execute(&db, "STATS").contains("\nqueries 0"));

    // mangled commands: delete, duplicate or swap characters of valid requests. Nothing may panic, and every reply is well formed.
    let mut rng = Rng::new(0x877F);
    for _ in 0..3000 {
        let mut chars: Vec<char> = script[rng.below(script.len())].0.chars().collect();
        for _ in 0..1 + rng.below(4) {
            let at = rng.below(chars.len());
            match rng.below(4) {
                0 => {
                    chars.remove(at);
                }
                1 => chars.insert(
                    at,
                    ['"', '[', ']', ' ', '=', '9', 'é', '\\', '-'][rng.below(9)],
                ),
                2 => chars.truncate(at + 1),
                _ => {
                    let other = rng.below(chars.len());
                    chars.swap(at, other);
                }
            }
            if chars.is_empty() {
                chars.push(' ');
            }
        }
        let reply = execute(&db, &chars.into_iter().collect::<String>());
        assert!(
            reply.starts_with(['+', '-', ':', '*', '_']),
            "malformed reply {reply:?}"
        );
    }
    for huge in [
        "CREATE x dim=99999999999",
        "CREATE y dim=0",
        "SEARCH songs [1,0,0] TOP 99999999999999999999",
        "SEARCH songs [NaN,0,0]",
        "INSERT songs 9 [inf,0,0]",
        "SEARCH songs [1,0,0] TOP 0",
    ] {
        assert!(execute(&db, huge).starts_with("-ERR"), "{huge}");
    }
}
