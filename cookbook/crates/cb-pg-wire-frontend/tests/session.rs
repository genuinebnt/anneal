mod common;
use common::*;
use pg_wire_frontend::session::*;

fn script(parts: &[Vec<u8>]) -> Vec<u8> {
    let mut v = startup("ann");
    for p in parts {
        v.extend(p);
    }
    v.extend(terminate());
    v
}

#[test]
fn the_startup_handshake_sends_auth_ok_parameters_a_key_and_ready() {
    let r = run_script(script(&[]), Options::default());
    assert_eq!(tags(&r), "RSSSSSSSKZ");
    assert_eq!(r.last().unwrap().body, b"I");
}

#[test]
fn ssl_is_refused_and_the_client_can_carry_on() {
    let mut s = vec![0, 0, 0, 8, 4, 210, 22, 47];
    s.extend(startup("ann"));
    s.extend(terminate());
    let mut engine = pg_wire_frontend::engine::SqlEngine::default();
    let mut io = Mem { input: std::io::Cursor::new(s), out: vec![] };
    Session::new(&mut io, &mut engine, Options::default()).run().unwrap();
    assert_eq!(io.out[0], b'N');
    assert_eq!(decode(&io.out[1..]).first().unwrap().tag, 'R');
}

#[test]
fn a_simple_query_answers_with_description_rows_tag_and_ready() {
    let r = run_script(
        script(&[query("create table t (id int, name text)"), query("insert into t values (1, 'a'), (2, NULL)"), query("select id, name from t order by id")]),
        Options::default(),
    );
    let after = &r[10..];
    assert_eq!(tags(after), "CZCZTDDCZ");
    assert_eq!(text(&after[0]), "CREATE TABLE|");
    assert_eq!(text(&after[2]), "INSERT 0 2|");
    assert_eq!(cells(&after[5]), vec![Some("1".into()), Some("a".into())]);
    assert_eq!(cells(&after[6]), vec![Some("2".into()), None], "NULL is a -1 length, not an empty string");
    assert_eq!(text(&after[7]), "SELECT 2|");
}

#[test]
fn one_query_message_can_hold_several_statements_and_stops_at_the_first_error() {
    let r = run_script(script(&[query("create table t (id int); insert into t values (1); select * from nope; insert into t values (2)")]), Options::default());
    // CREATE, INSERT, then the error; the fourth statement never runs; exactly one ReadyForQuery
    assert_eq!(tags(&r[10..]), "CCEZ");
    assert!(text(&r[12]).contains("42P01"), "{}", text(&r[12]));
}

#[test]
fn a_syntax_error_carries_sqlstate_42601() {
    let r = run_script(script(&[query("selec 1")]), Options::default());
    assert_eq!(tags(&r[10..]), "EZ");
    assert!(text(&r[10]).contains("C42601"));
}

#[test]
fn an_empty_query_gets_empty_query_response_not_an_error() {
    let r = run_script(script(&[query("  ;  ")]), Options::default());
    assert_eq!(tags(&r[10..]), "IZ");
}

#[test]
fn a_failed_transaction_refuses_everything_until_rollback() {
    let r = run_script(
        script(&[query("create table t (id int)"), query("begin"), query("select * from nope"), query("insert into t values (1)"), query("rollback"), query("insert into t values (1)")]),
        Options::default(),
    );
    let z: Vec<u8> = r.iter().filter(|m| m.tag == 'Z').map(|m| m.body[0]).collect();
    // after startup (I): create I, begin T, failing select E, refused insert E, rollback I, insert I
    assert_eq!(z, b"IITEEII");
    let refused = r.iter().filter(|m| m.tag == 'E').map(text).collect::<Vec<_>>();
    assert!(refused[1].contains("25P02"), "{refused:?}");
}

#[test]
fn the_extended_protocol_binds_parameters_as_values_not_text() {
    let r = run_script(
        script(&[
            query("create table t (id int, name text)"),
            query("insert into t values (1, 'x'), (2, 'it''s')"),
            parse("s1", "select id from t where name = $1"),
            bind("", "s1", &[Some("it's")]),
            describe(b'P', ""),
            execute(""),
            sync(),
            // an injection attempt: the whole value is one quoted string, so it matches nothing and changes nothing
            parse("s2", "select id from t where name = $1"),
            bind("", "s2", &[Some("x' or 1=1 --")]),
            execute(""),
            sync(),
        ]),
        Options::default(),
    );
    let after = &r[14..]; // startup 10, create CZ, insert CZ
    assert_eq!(tags(after), "12TDCZ12CZ");
    assert_eq!(cells(&after[3]), vec![Some("2".into())]);
    assert_eq!(text(&after[4]), "SELECT 1|");
    assert_eq!(text(&after[8]), "SELECT 0|");
}

#[test]
fn an_error_in_the_extended_protocol_skips_to_sync_then_recovers() {
    let r = run_script(
        script(&[
            query("create table t (id int)"),
            parse("s", "select * from nope"),
            bind("", "s", &[]),
            execute(""), // fails
            describe(b'P', ""), // skipped
            execute(""), // skipped
            sync(),
            query("select * from t"),
        ]),
        Options::default(),
    );
    let after = &r[12..];
    assert_eq!(tags(after), "12EZTCZ", "ParseComplete, BindComplete, the error, then ONE ReadyForQuery for the whole batch; the next query works");
}

#[test]
fn a_wrong_parameter_count_and_a_missing_statement_are_errors_not_panics() {
    let r = run_script(script(&[parse("s", "select $1, $2"), bind("", "s", &[Some("1")]), sync(), bind("", "ghost", &[]), sync()]), Options::default());
    let errs: Vec<String> = r.iter().filter(|m| m.tag == 'E').map(text).collect();
    assert!(errs[0].contains("08P01") && errs[0].contains("requires 2"), "{errs:?}");
    assert!(errs[1].contains("26000"), "{errs:?}");
}

#[test]
fn a_password_is_requested_and_checked() {
    let opts = Options { password: Some("s3cret".into()) };
    let ok = {
        let mut s = startup("ann");
        s.extend(pg_wire_frontend::msg::message(b'p', b"s3cret\0"));
        s.extend(terminate());
        run_script(s, opts.clone())
    };
    assert_eq!(ok[0].tag, 'R');
    assert_eq!(ok[0].body, 3i32.to_be_bytes(), "AuthenticationCleartextPassword");
    assert_eq!(ok[1].body, 0i32.to_be_bytes(), "AuthenticationOk");
    let bad = {
        let mut s = startup("ann");
        s.extend(pg_wire_frontend::msg::message(b'p', b"wrong\0"));
        run_script(s, opts)
    };
    assert_eq!(tags(&bad), "RE");
    assert!(text(&bad[1]).contains("28P01"));
}

#[test]
fn garbage_after_startup_gets_a_fatal_error_and_never_hangs() {
    let mut s = startup("ann");
    s.extend([b'?', 0, 0, 0, 4]);
    let r = run_script(s, Options::default());
    assert_eq!(r.last().unwrap().tag, 'E');
    assert!(text(r.last().unwrap()).contains("FATAL"));
}
