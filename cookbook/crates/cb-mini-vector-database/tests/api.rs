//! The public API, used the way a reader would use it: open a database and talk to it in the line protocol.

use mini_vector_database::{Config, Db, execute};

fn songs() -> Db {
    let db = Db::new(Config::default());
    for line in [
        "CREATE songs dim=2 metric=l2 fields=genre:keyword,year:int,title:text",
        "INSERT songs 1 [1,0] genre=\"jazz\" year=1959 title=\"blue river\"",
        "INSERT songs 2 [0,1] genre=\"rock\" year=1971 title=\"red stone\"",
        "INSERT songs 3 [0.9,0.1] genre=\"jazz\" year=1965 title=\"green river\"",
    ] {
        assert_eq!(execute(&db, line), "+OK", "{line}");
    }
    db
}

#[test]
fn a_vector_search_returns_the_nearest_ids_first() {
    let db = songs();
    let reply = execute(&db, "SEARCH songs [1,0] TOP 2");
    assert_eq!(
        reply.lines().collect::<Vec<_>>(),
        ["*2", "1 0.0000", "3 0.0200"]
    );
}

#[test]
fn filters_and_text_narrow_the_search() {
    let db = songs();
    assert_eq!(
        execute(
            &db,
            "SEARCH songs [0,1] TOP 3 WHERE genre = \"jazz\" and year < 1960"
        ),
        "*1\n1 2.0000",
        "only song 1 matches; its squared distance from [0,1] is 2"
    );
    assert!(execute(&db, "SEARCH songs TEXT \"river\" TOP 5").starts_with("*2"));
    assert_eq!(execute(&db, "COUNT songs WHERE genre = \"jazz\""), ":2");
}

#[test]
fn writes_survive_a_flush_and_a_compaction() {
    let db = songs();
    assert_eq!(execute(&db, "FLUSH songs"), ":1");
    assert_eq!(execute(&db, "DELETE songs 2"), ":1");
    // one row in three is dead now, past max_dead_ratio: automatic compaction may already have rewritten the
    // segment, and then a forced one has nothing left to do
    let compacted = execute(&db, "COMPACT songs");
    assert!(compacted == ":0" || compacted == ":1", "{compacted}");
    assert_eq!(execute(&db, "COUNT songs"), ":2");
    assert_eq!(execute(&db, "GET songs 2"), "_");
}

#[test]
fn bad_input_is_an_error_reply_never_a_panic() {
    let db = songs();
    for line in [
        "",
        "SEARCH",
        "SEARCH nope [1,0]",
        "INSERT songs 1 [1,0]",
        "SEARCH songs [1] TOP 1",
        "DROP songs",
    ] {
        assert!(execute(&db, line).starts_with("-ERR"), "{line:?}");
    }
}
