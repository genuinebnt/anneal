//! Part 1 on real sockets: a TCP stream has no message boundaries, UDP does; truncation; `connect` on UDP; broadcast
//! and multicast.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddrV4, TcpListener, TcpStream, UdpSocket};
use std::time::Duration;

use crate::udp::{TMO, is_timeout, udp_local};

pub fn tcp_contrast() -> Vec<String> {
    let mut out = Vec::new();

    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut c = TcpStream::connect(l.local_addr().unwrap()).unwrap();
    let (mut s, _) = l.accept().unwrap();
    s.set_read_timeout(Some(TMO)).unwrap();
    c.write_all(b"ab").unwrap();
    c.write_all(b"cd").unwrap();
    std::thread::sleep(Duration::from_millis(20));
    let mut buf = [0u8; 16];
    let n = s.read(&mut buf).unwrap();
    out.push(format!(
        "-- contrast: two TCP writes of 2 bytes arrived as one read of {n} bytes (stream, no boundaries)"
    ));
    assert!(n >= 2 && &buf[..2] == b"ab");
    out
}

pub fn demo_datagram_boundaries() -> Vec<String> {
    let mut out = Vec::new();
    out.push("-- datagram boundaries".to_string());
    let rx = udp_local();
    let tx = udp_local();
    let dst = rx.local_addr().unwrap();
    let msgs: [&[u8]; 4] = [b"a", b"bb", b"", b"dddd"];
    for m in msgs {
        tx.send_to(m, dst).unwrap();
    }
    let mut buf = [0u8; 64];
    for m in msgs {
        let (n, from) = rx.recv_from(&mut buf).unwrap();
        assert_eq!(
            &buf[..n],
            m,
            "one send = one recv, even for an EMPTY datagram"
        );
        assert_eq!(from, tx.local_addr().unwrap());
    }
    out.push("   4 sends (1, 2, 0, 4 bytes) -> 4 recvs with the same sizes; a TCP stream would give no such guarantee".to_string());
    out
}

pub fn demo_truncation() -> Vec<String> {
    let mut out = Vec::new();
    out.push("-- truncation".to_string());
    let rx = udp_local();
    let tx = udp_local();
    let dst = rx.local_addr().unwrap();
    tx.send_to(b"0123456789", dst).unwrap();
    tx.send_to(b"second", dst).unwrap();
    let mut small = [0u8; 4];
    match rx.recv_from(&mut small) {
        Ok((n, _)) => {
            assert_eq!((n, &small[..n]), (4, &b"0123"[..]));
            out.push(format!(
                "   10-byte datagram read into a 4-byte buffer -> got {n} bytes; the other 6 are GONE"
            ));
        }
        // Windows reports WSAEMSGSIZE as an error (the buffer is still filled); Unix truncates silently.
        Err(e) => out.push(format!("   platform reports truncation as an error: {e}")),
    }
    let mut big = [0u8; 64];
    let (n, _) = rx.recv_from(&mut big).unwrap();
    assert_eq!(
        &big[..n],
        b"second",
        "the NEXT recv starts at the next datagram, not at byte 4"
    );
    out
}

pub fn demo_connect() -> Vec<String> {
    let mut out = Vec::new();
    out.push("-- connect() on UDP".to_string());
    let a = udp_local();
    let b = udp_local();
    let stranger = udp_local();
    a.connect(b.local_addr().unwrap()).unwrap();
    b.connect(a.local_addr().unwrap()).unwrap();
    a.send(b"ping").unwrap(); // `send` works now: the default peer is set. No handshake happened.
    let mut buf = [0u8; 16];
    let n = b.recv(&mut buf).unwrap();
    assert_eq!(&buf[..n], b"ping");
    // A third party sends to the connected socket: the kernel filters it out (source != connected peer).
    stranger.send_to(b"spoof", a.local_addr().unwrap()).unwrap();
    b.send(b"pong").unwrap();
    let n = a.recv(&mut buf).unwrap();
    assert_eq!(&buf[..n], b"pong", "the stranger's datagram never shows up");
    a.set_read_timeout(Some(Duration::from_millis(100)))
        .unwrap();
    assert!(
        is_timeout(&a.recv(&mut buf).unwrap_err()),
        "nothing else is queued"
    );
    out.push(
        "   connected socket ignored a datagram from another source; send/recv need no address"
            .to_string(),
    );
    out
}

pub fn demo_broadcast_multicast() -> Vec<String> {
    let mut out = Vec::new();
    out.push("-- broadcast / multicast".to_string());
    let s = udp_local();
    out.push(format!(
        "   SO_BROADCAST default = {}",
        s.broadcast().unwrap()
    ));
    s.set_broadcast(true).unwrap();
    assert!(s.broadcast().unwrap());
    out.push("   (broadcast = send to 255.255.255.255 or a subnet's .255; needs SO_BROADCAST; not sent here, it would leave the host)".to_string());
    // Multicast: join a group on the any-interface, TTL 0 so packets never leave this machine, loopback on.
    let group = Ipv4Addr::new(239, 255, 42, 99);
    let rx = UdpSocket::bind("0.0.0.0:0").unwrap();
    rx.set_read_timeout(Some(Duration::from_millis(300)))
        .unwrap();
    let port = rx.local_addr().unwrap().port();
    let joined = rx.join_multicast_v4(&group, &Ipv4Addr::UNSPECIFIED);
    let tx = UdpSocket::bind("0.0.0.0:0").unwrap();
    tx.set_multicast_loop_v4(true).unwrap();
    tx.set_multicast_ttl_v4(0).unwrap();
    let sent = tx.send_to(b"hello group", SocketAddrV4::new(group, port));
    let mut buf = [0u8; 32];
    match (joined, sent, rx.recv_from(&mut buf)) {
        (Ok(()), Ok(_), Ok((n, _))) => {
            out.push(format!("   multicast join + loopback delivered {n} bytes to group {group}"))
        }
        (j, s, r) => out.push(format!(
            "   multicast not delivered here (join={:?}, send={:?}, recv={:?}); it needs a multicast-capable interface route",
            j.map_err(|e| e.kind()),
            s.map_err(|e| e.kind()),
            r.map(|x| x.0).map_err(|e| e.kind())
        )),
    }
    out.push("   (receivers JOIN a group with IGMP/MLD; the sender just sends to 224.0.0.0/4 with a TTL controlling scope)".to_string());
    out
}
