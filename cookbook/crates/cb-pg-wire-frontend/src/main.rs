use pg_wire_frontend::msg::message;
use pg_wire_frontend::server::Server;
use pg_wire_frontend::session::Options;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::process::Command;

fn name(tag: u8) -> &'static str {
    match tag {
        b'R' => "AuthenticationRequest",
        b'S' => "ParameterStatus",
        b'K' => "BackendKeyData",
        b'Z' => "ReadyForQuery",
        b'T' => "RowDescription",
        b'D' => "DataRow",
        b'C' => "CommandComplete",
        b'E' => "ErrorResponse",
        b'1' => "ParseComplete",
        b'2' => "BindComplete",
        b'I' => "EmptyQueryResponse",
        _ => "?",
    }
}

/// Send raw bytes and print each reply message until ReadyForQuery arrives.
fn exchange(sock: &mut TcpStream, what: &str, bytes: &[u8], rfq: usize) {
    sock.write_all(bytes).unwrap();
    println!("  client -> server: {what}");
    let mut seen = 0;
    while seen < rfq {
        let mut h = [0u8; 5];
        sock.read_exact(&mut h).unwrap();
        let len = i32::from_be_bytes(h[1..5].try_into().unwrap()) as usize - 4;
        let mut body = vec![0u8; len];
        sock.read_exact(&mut body).unwrap();
        let text = String::from_utf8_lossy(&body).replace('\0', " ").trim().to_string();
        let shown = if matches!(h[0], b'C' | b'S' | b'E' | b'Z') { format!(" {text:?}") } else { String::new() };
        println!("    server -> client: {} ({} bytes){shown}", name(h[0]), len + 5);
        if h[0] == b'Z' {
            seen += 1;
        }
    }
}

fn q(sql: &str) -> Vec<u8> {
    message(b'Q', format!("{sql}\0").as_bytes())
}

fn main() {
    let server = Server::start("127.0.0.1:0", Options::default()).unwrap();
    let port = server.addr.port();
    println!("== 1. a hand-written client, byte for byte (server on port {port})");
    let mut sock = TcpStream::connect(server.addr).unwrap();
    sock.write_all(&[0, 0, 0, 8, 4, 210, 22, 47]).unwrap();
    let mut one = [0u8; 1];
    sock.read_exact(&mut one).unwrap();
    println!("  client -> server: SSLRequest (8 bytes)\n    server -> client: {:?} (no TLS: carry on in the clear)", one[0] as char);
    let mut body = 196608i32.to_be_bytes().to_vec();
    body.extend_from_slice(b"user\0ann\0database\0demo\0\0");
    let mut start = (body.len() as i32 + 4).to_be_bytes().to_vec();
    start.extend(body);
    exchange(&mut sock, "StartupMessage (protocol 3.0, user=ann)", &start, 1);
    exchange(&mut sock, "Query \"create table t (id int, name text)\"", &q("create table t (id int, name text)"), 1);
    exchange(&mut sock, "Query \"insert into t values (1, 'a'), (2, NULL)\"", &q("insert into t values (1, 'a'), (2, NULL)"), 1);
    exchange(&mut sock, "Query \"select * from t order by id\"", &q("select * from t order by id"), 1);
    exchange(&mut sock, "Query \"select * from nope\" (an error)", &q("select * from nope"), 1);
    sock.write_all(&message(b'X', &[])).unwrap();

    println!("== 2. the real psql against the same server");
    match Command::new("psql").arg("--version").output() {
        Ok(v) if v.status.success() => {
            println!("  {}", String::from_utf8_lossy(&v.stdout).trim());
            let o = Command::new("psql")
                .args(["-X", "-h", "127.0.0.1", "-p", &port.to_string(), "-U", "ann", "-d", "demo", "-c", "select id, name from t order by id", "-c", "select count(*) from t"])
                .output()
                .unwrap();
            print!("{}", String::from_utf8_lossy(&o.stdout).lines().map(|l| format!("    {l}\n")).collect::<String>());
            assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        }
        _ => println!("  psql is not installed; skipped"),
    }
    server.stop();
    println!("all assertions passed");
}
