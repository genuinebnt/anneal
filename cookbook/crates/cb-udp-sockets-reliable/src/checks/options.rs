//! Part 1's socket options through libc: SO_REUSEPORT, SO_RCVBUF and SO_SNDBUF, TCP_NODELAY, SO_KEEPALIVE and the
//! listen backlog. On other platforms the tour is skipped.

#[cfg(unix)]
pub fn demo_socket_options() -> Vec<String> {
    use std::io::ErrorKind;
    use std::net::{Ipv4Addr, SocketAddrV4, TcpListener, TcpStream};
    use std::time::Duration;

    use crate::sys::*;
    use crate::udp::udp_local;

    let mut out = Vec::new();
    out.push("-- socket options (libc setsockopt/getsockopt)".to_string());
    // SO_REUSEPORT: several sockets bind the SAME port; the kernel load-balances datagrams across them.
    // This is how multi-threaded servers scale accept/recv without a shared lock.
    let first = udp_bind(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0), false, true).unwrap();
    let port = first.local_addr().unwrap().port();
    let addr = SocketAddrV4::new(Ipv4Addr::LOCALHOST, port);
    let plain = udp_bind(addr, false, false);
    assert_eq!(
        plain.unwrap_err().kind(),
        ErrorKind::AddrInUse,
        "no option: second bind must fail"
    );
    let second =
        udp_bind(addr, false, true).expect("SO_REUSEPORT on both sockets allows sharing the port");
    let addr_only = udp_bind(addr, true, false);
    out.push(format!(
        "   bind same port: plain -> EADDRINUSE; both SO_REUSEPORT -> ok; SO_REUSEADDR only -> {} (semantics differ per OS)",
        match &addr_only {
            Ok(_) => "ok".to_string(),
            Err(e) => format!("{:?}", e.kind()),
        }
    ));
    // Each datagram goes to one of the sharers; with many different senders both get some. (Distribution is
    // OS policy: macOS may favour one socket, Linux hashes the 4-tuple.) We only check nothing is lost.
    first
        .set_read_timeout(Some(Duration::from_millis(50)))
        .unwrap();
    second
        .set_read_timeout(Some(Duration::from_millis(50)))
        .unwrap();
    let mut seen = [0usize; 2];
    let mut senders = Vec::new();
    for i in 0..40u8 {
        let s = udp_local();
        s.send_to(&[i], addr).unwrap();
        senders.push(s);
    }
    let mut buf = [0u8; 8];
    for (i, sock) in [&first, &second].into_iter().enumerate() {
        while sock.recv_from(&mut buf).is_ok() {
            seen[i] += 1;
        }
    }
    out.push(format!(
        "   40 datagrams from 40 sources -> socket A got {}, socket B got {}",
        seen[0], seen[1]
    ));
    assert_eq!(seen[0] + seen[1], 40);

    // SO_RCVBUF: a tiny receive queue overflows and the kernel silently drops (UDP has no back-pressure).
    let flood = |rcvbuf: Option<i32>| -> (i32, usize) {
        let rx = udp_local();
        if let Some(b) = rcvbuf {
            set_int(fd_of(&rx), libc::SOL_SOCKET, libc::SO_RCVBUF, b).unwrap();
        }
        let actual = get_int(fd_of(&rx), libc::SOL_SOCKET, libc::SO_RCVBUF).unwrap();
        let tx = udp_local();
        for i in 0..200u32 {
            let mut d = [0u8; 100];
            d[..4].copy_from_slice(&i.to_be_bytes());
            tx.send_to(&d, rx.local_addr().unwrap()).unwrap();
        }
        rx.set_read_timeout(Some(Duration::from_millis(100)))
            .unwrap();
        let mut n = 0;
        let mut buf = [0u8; 128];
        while rx.recv_from(&mut buf).is_ok() {
            n += 1;
        }
        (actual, n)
    };
    let (def_sz, def_n) = flood(None);
    let (tiny_sz, tiny_n) = flood(Some(1024));
    out.push(format!(
        "   flood 200 x 100 B datagrams unread: default SO_RCVBUF={def_sz} -> received {def_n}; requested 1024 (kernel gave {tiny_sz}) -> received {tiny_n}"
    ));
    assert!(
        tiny_n < 200 && tiny_n < def_n.max(1) + 1,
        "a tiny receive buffer must lose datagrams"
    );
    let tx = udp_local();
    let snd = get_int(fd_of(&tx), libc::SOL_SOCKET, libc::SO_SNDBUF).unwrap();
    let big = tx.send_to(&vec![0u8; 20_000], "127.0.0.1:9");
    out.push(format!(
        "   SO_SNDBUF={snd}; sending one 20000-byte datagram -> {} (macOS caps UDP datagrams by net.inet.udp.maxdgram=9216; Linux allows up to 65507)",
        match big {
            Ok(n) => format!("ok, {n} bytes"),
            Err(e) => format!("error: {e}"),
        }
    ));

    // TCP options on a real connection.
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let c = TcpStream::connect(l.local_addr().unwrap()).unwrap();
    let (srv, _) = l.accept().unwrap();
    c.set_nodelay(true).unwrap();
    assert!(c.nodelay().unwrap());
    drop(srv);
    set_int(fd_of(&c), libc::SOL_SOCKET, libc::SO_KEEPALIVE, 1).unwrap();
    assert_ne!(
        get_int(fd_of(&c), libc::SOL_SOCKET, libc::SO_KEEPALIVE).unwrap(),
        0
    );
    out.push("   TCP_NODELAY on (Nagle off: small writes go out immediately); SO_KEEPALIVE on (idle probes detect dead peers)".to_string());

    // TCP backlog: listen(1) and never accept; extra connects beyond the queue stall (SYN dropped) or are refused.
    for backlog in [1, 128] {
        let l = tcp_listen(backlog).unwrap();
        let addr = l.local_addr().unwrap();
        let mut ok = 0;
        let mut conns = Vec::new();
        for _ in 0..12 {
            if let Ok(c) = TcpStream::connect_timeout(&addr, Duration::from_millis(100)) {
                ok += 1;
                conns.push(c);
            }
        }
        out.push(format!(
            "   listen backlog {backlog:3}: {ok}/12 connects completed without any accept() call (OSes round the backlog up; the rest are dropped SYNs)"
        ));
        assert!(ok >= 1);
    }
    out
}

#[cfg(not(unix))]
pub fn demo_socket_options() -> Vec<String> {
    vec!["-- socket options: libc demo skipped on this platform (std set_nodelay/set_broadcast still work)".to_string()]
}
