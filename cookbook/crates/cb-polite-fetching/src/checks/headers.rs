//! The two headers. `Retry-After`: the RFC's example date, a day count compared with a walk through the calendar,
//! text it must not read, and random bytes that must not panic. `User-Agent`: what a server on this machine really
//! receives, with and without one.

use crate::checks::random;
use crate::headers::{days_from_civil, http_date, retry_after_ms, user_agent};

pub fn retry_after_checks() {
    // the example date from RFC 9110
    assert_eq!(
        http_date("Sun, 06 Nov 1994 08:49:37 GMT"),
        Some(784_111_777)
    );
    assert_eq!(http_date("Thu, 01 Jan 1970 00:00:00 GMT"), Some(0));
    assert_eq!(
        http_date("Tue, 29 Feb 2000 12:00:00 GMT"),
        Some(951_825_600)
    );
    // compare the day count with a plain walk through the calendar
    let mut expected = 0;
    for year in 1970..2200 {
        let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
        for (month, length) in [
            31,
            if leap { 29 } else { 28 },
            31,
            30,
            31,
            30,
            31,
            31,
            30,
            31,
            30,
            31,
        ]
        .into_iter()
        .enumerate()
        {
            for day in 1..=length {
                assert_eq!(days_from_civil(year, month as i64 + 1, day), expected);
                expected += 1;
            }
        }
    }
    let now = 784_111_700;
    assert_eq!(retry_after_ms("120", now), Some(120_000));
    assert_eq!(retry_after_ms(" 0 ", now), Some(0));
    assert_eq!(
        retry_after_ms("99999999999999999999999", now),
        Some(u64::MAX)
    );
    assert_eq!(
        retry_after_ms("Sun, 06 Nov 1994 08:49:37 GMT", now),
        Some(77_000)
    );
    assert_eq!(
        retry_after_ms("Sun, 06 Nov 1994 08:49:37 GMT", now + 1000),
        Some(0)
    );
    for unreadable in [
        "",
        "-1",
        "+5",
        "1.5",
        "soon",
        "Sunday, 06-Nov-94 08:49:37 GMT",
        "Sun Nov  6 08:49:37 1994",
        "Sun, 06 Nov 1994 08:49:37 UTC",
        "Sun, é6 Nov 1994 08:49:37 GMT",
        "Sun, 06 Xyz 1994 08:49:37 GMT",
        "Sun, 06 Nov 1994 24:00:00 GMT",
    ] {
        assert_eq!(retry_after_ms(unreadable, now), None, "{unreadable:?}");
    }
    let mut seed = 11u64;
    for _ in 0..100_000 {
        let mut bytes = b"Sun, 06 Nov 1994 08:49:37 GMT".to_vec();
        for _ in 0..=random(&mut seed, 3) {
            let at = random(&mut seed, bytes.len());
            bytes[at] = random(&mut seed, 256) as u8;
        }
        bytes.truncate(random(&mut seed, bytes.len() + 4));
        let _ = retry_after_ms(&String::from_utf8_lossy(&bytes), now);
    }
    println!("Retry-After: ok");
}

/// What a server really receives, on a local socket.
pub async fn user_agent_check() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let mut seen = Vec::new();
        for _ in 0..2 {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = Vec::new();
            let mut buffer = [0u8; 1024];
            while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                let n = socket.read(&mut buffer).await.unwrap();
                assert!(n > 0);
                request.extend_from_slice(&buffer[..n]);
            }
            socket
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .await
                .unwrap();
            let text = String::from_utf8(request).unwrap().to_ascii_lowercase();
            seen.push(
                text.lines()
                    .find(|l| l.starts_with("user-agent:"))
                    .map(str::to_string),
            );
        }
        seen
    });
    let name = user_agent("docbot", "1.0", "https://example.org/bot").unwrap();
    for builder in [
        reqwest::Client::builder(),
        reqwest::Client::builder().user_agent(&name),
    ] {
        let client = builder
            .no_proxy()
            .timeout(std::time::Duration::from_secs(5))
            .build()
            .unwrap();
        client
            .get(format!("http://{address}/robots.txt"))
            .send()
            .await
            .unwrap();
    }
    let seen = tokio::time::timeout(std::time::Duration::from_secs(5), server)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        seen[0], None,
        "reqwest sends no user agent unless you set one"
    );
    assert_eq!(
        seen[1].as_deref(),
        Some("user-agent: docbot/1.0 (+https://example.org/bot)")
    );
    for (token, contact) in [
        ("doc bot", "https://example.org/bot"),
        ("docbot2", "https://example.org/bot"),
        ("", "x"),
        ("docbot", "a\r\nCookie: 1"),
    ] {
        assert_eq!(
            user_agent(token, "1.0", contact),
            None,
            "{token:?} {contact:?}"
        );
    }
    println!("user agent: ok");
}
