//! The routing and deadline checks: the trie router against a linear-scan oracle on 3000 random paths, and the
//! forwarded budget on 2000 random call chains.

use crate::Rng;
use crate::routing::{
    DEADLINE_HEADER, Headers, Route, RouteError, Router, forward_budget, route_naive,
};

pub fn routing_test() {
    let table = [
        Route {
            method: None,
            prefix: "/api",
            service: "web",
        },
        Route {
            method: Some("GET"),
            prefix: "/api/users",
            service: "users-read",
        },
        Route {
            method: Some("POST"),
            prefix: "/api/users",
            service: "users-write",
        },
        Route {
            method: None,
            prefix: "/api/users/admin",
            service: "admin",
        },
        Route {
            method: Some("GET"),
            prefix: "/health",
            service: "gateway",
        },
    ];
    let mut router = Router::default();
    table.iter().cloned().for_each(|r| router.add(r));
    assert_eq!(
        router
            .find("GET", "/api/users/42?x=/health")
            .unwrap()
            .service,
        "users-read"
    );
    assert_eq!(
        router.find("GET", "/api/users-admin").unwrap().service,
        "web",
        "prefixes match whole segments only"
    );
    assert_eq!(
        router.find("DELETE", "/api/users/7"),
        Err(RouteError::MethodNotAllowed)
    );
    assert_eq!(router.find("GET", "/nope"), Err(RouteError::NotFound));
    let words = ["api", "users", "admin", "health", "users-admin", "7", ""];
    let mut r = Rng(1);
    for _ in 0..3000 {
        let path: String = (0..r.below(5))
            .map(|_| format!("/{}", words[r.below(words.len() as u64) as usize]))
            .collect();
        let method = ["GET", "POST", "PUT"][r.below(3) as usize];
        assert_eq!(
            router.find(method, &path),
            route_naive(&table, method, &path),
            "{method} {path}"
        );
    }
    println!("  3000 random paths: trie router == linear-scan oracle");
}

pub fn deadline_test() {
    let mut r = Rng(2);
    for _ in 0..2000 {
        let client = 1 + r.below(500);
        let mut headers = Headers::from([(DEADLINE_HEADER, client.to_string())]);
        let (mut elapsed, mut hops) = (0, 0);
        while hops < 10 {
            let spent = r.below(60);
            let Some(next) = forward_budget(&headers, 1000, spent, 5) else {
                break;
            };
            elapsed += spent;
            let left: u64 = next[DEADLINE_HEADER].parse().unwrap();
            assert!(
                elapsed + left + 5 * (hops + 1) <= client,
                "a hop may never be promised more time than the client has"
            );
            headers = next;
            hops += 1;
        }
    }
    assert!(
        forward_budget(
            &Headers::from([(DEADLINE_HEADER, "soon".into())]),
            100,
            0,
            0
        )
        .is_none()
    );
    assert!(
        forward_budget(&Headers::new(), 100, 100, 0).is_none(),
        "an empty budget starts nothing"
    );
    assert_eq!(
        forward_budget(
            &Headers::from([(DEADLINE_HEADER, "999999".into())]),
            100,
            10,
            0
        )
        .unwrap()[DEADLINE_HEADER],
        "90"
    );
    println!("  2000 call chains: the forwarded budget never exceeded what the client had left");
}
