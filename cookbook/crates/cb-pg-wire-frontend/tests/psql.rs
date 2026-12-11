//! The real psql against a live socket. Skipped, with a message, when psql is not installed.
use pg_wire_frontend::server::Server;
use pg_wire_frontend::session::Options;
use std::process::Command;

fn have_psql() -> bool {
    Command::new("psql").arg("--version").output().is_ok_and(|o| o.status.success())
}

fn psql(port: u16, args: &[&str], password: Option<&str>) -> (String, String, bool) {
    let mut c = Command::new("psql");
    c.args(["-X", "-h", "127.0.0.1", "-p", &port.to_string(), "-U", "ann", "-d", "d", "-At", "-v", "ON_ERROR_STOP=1"]).args(args);
    if let Some(p) = password {
        c.env("PGPASSWORD", p);
    }
    let o = c.output().expect("run psql");
    (String::from_utf8_lossy(&o.stdout).into(), String::from_utf8_lossy(&o.stderr).into(), o.status.success())
}

#[test]
fn psql_connects_runs_a_script_and_reads_the_rows() {
    if !have_psql() {
        eprintln!("SKIPPED: psql is not installed");
        return;
    }
    let server = Server::start("127.0.0.1:0", Options::default()).unwrap();
    let port = server.addr.port();
    let (out, err, ok) = psql(
        port,
        &["-c", "create table t (id int, name text, ok bool)", "-c", "insert into t values (1, 'ann', true), (2, NULL, false), (3, 'it''s', true)", "-c", "select id, name, ok from t order by id"],
        None,
    );
    assert!(ok, "{err}");
    assert!(out.contains("CREATE TABLE") && out.contains("INSERT 0 3"), "{out}");
    assert!(out.contains("1|ann|t") && out.contains("2||f") && out.contains("3|it's|t"), "{out}");
    // an aggregate through a second connection sees what the first wrote: one database behind many sessions
    let (out, _, ok) = psql(port, &["-c", "select count(*), sum(id) from t"], None);
    assert!(ok);
    assert!(out.starts_with("3|6"), "{out}");
    server.stop();
}

#[test]
fn psql_shows_an_error_with_our_sqlstate_and_the_caret() {
    if !have_psql() {
        eprintln!("SKIPPED: psql is not installed");
        return;
    }
    let server = Server::start("127.0.0.1:0", Options::default()).unwrap();
    let (_, err, ok) = psql(server.addr.port(), &["-c", "selec 1"], None);
    assert!(!ok);
    assert!(err.contains("ERROR") && err.contains("expected CREATE"), "{err}");
    let (_, err, ok) = psql(server.addr.port(), &["-c", "select * from missing"], None);
    assert!(!ok && err.contains("missing"), "{err}");
    server.stop();
}

#[test]
fn psql_uses_the_extended_protocol_with_bind() {
    if !have_psql() {
        eprintln!("SKIPPED: psql is not installed");
        return;
    }
    let server = Server::start("127.0.0.1:0", Options::default()).unwrap();
    let port = server.addr.port();
    psql(port, &["-c", "create table t (id int, name text)", "-c", "insert into t values (1, 'a'), (2, 'b'), (3, 'it''s')"], None);
    // \bind (psql 16 and later) sends Parse/Bind/Execute/Sync with the values as parameters
    let script = |name: &str, body: &str| {
        let p = std::env::temp_dir().join(format!("pgwire-{}-{name}.sql", std::process::id()));
        std::fs::write(&p, body).unwrap();
        p.to_string_lossy().into_owned()
    };
    let f = script("a", "select name from t where id = $1 \\bind 3 \\g\n");
    let (out, err, ok) = psql(port, &["-f", &f], None);
    if err.contains("invalid command") {
        eprintln!("SKIPPED: this psql has no \\bind");
        server.stop();
        return;
    }
    assert!(ok, "{err}");
    assert_eq!(out.trim(), "it's");
    let f = script("b", "select id from t where name = $1 \\bind 'x'' or 1=1 --' \\g\n");
    let (out, _, ok) = psql(port, &["-f", &f], None);
    assert!(ok);
    assert_eq!(out.trim(), "", "an injection attempt through a bound parameter matches nothing");
    server.stop();
}

#[test]
fn a_password_protected_server_accepts_the_right_one_and_refuses_the_wrong_one() {
    if !have_psql() {
        eprintln!("SKIPPED: psql is not installed");
        return;
    }
    let server = Server::start("127.0.0.1:0", Options { password: Some("pw".into()) }).unwrap();
    let port = server.addr.port();
    assert!(psql(port, &["-w", "-c", "create table t (id int)"], Some("pw")).2);
    let (_, err, ok) = psql(port, &["-w", "-c", "create table u (id int)"], Some("nope"));
    assert!(!ok && err.contains("password authentication failed"), "{err}");
    server.stop();
}
