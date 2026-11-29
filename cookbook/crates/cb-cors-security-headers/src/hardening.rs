//! Hardening that is not CORS: security headers on every response (even a 404 or a 413), a request body limit, 408
//! against 504 timeouts, and `Retry-After` on 429 and 503, read back by a client in both of its forms. The HTTP dates
//! are formatted and parsed by hand.

use std::{
    sync::{Arc, atomic::Ordering},
    time::Duration,
};

use axum::{
    Router,
    extract::State,
    http::{HeaderName, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use tower_http::{
    limit::RequestBodyLimitLayer, set_header::SetResponseHeaderLayer, timeout::TimeoutLayer,
};

use crate::app::{App, St};

pub(crate) async fn ok() -> &'static str {
    "ok"
}
async fn echo(body: String) -> String {
    format!("got {} bytes", body.len())
}
async fn slow() -> &'static str {
    tokio::time::sleep(Duration::from_secs(30)).await;
    "too late"
}

/// Fixed window: 3 requests per 10s; the 4th gets 429 + Retry-After (delta-seconds until the window resets).
async fn limited(State(app): St) -> Response {
    let now = app.now.load(Ordering::SeqCst);
    let mut w = app.window.lock().unwrap();
    if now - w.0 >= 10 {
        *w = (now, 0);
    }
    w.1 += 1;
    if w.1 > 3 {
        let wait = 10 - (now - w.0);
        return (
            StatusCode::TOO_MANY_REQUESTS,
            [(header::RETRY_AFTER, wait.to_string())],
            "rate limit exceeded",
        )
            .into_response();
    }
    "ok".into_response()
}

/// Maintenance window: 503 with an absolute HTTP-date.
async fn maintenance(State(app): St) -> Response {
    let back = app.now.load(Ordering::SeqCst) + 120;
    (
        StatusCode::SERVICE_UNAVAILABLE,
        [(header::RETRY_AFTER, fmt_http_date(back as i64))],
        "down for maintenance",
    )
        .into_response()
}

pub(crate) fn hardened(app: Arc<App>) -> Router {
    let set = |name: &'static str, value: &'static str| {
        SetResponseHeaderLayer::overriding(
            HeaderName::from_static(name),
            HeaderValue::from_static(value),
        )
    };
    Router::new()
        .route("/ok", get(ok))
        .route("/echo", post(echo))
        .route("/limited", get(limited))
        .route("/maintenance", get(maintenance))
        .route(
            "/slow-408",
            get(slow).layer(TimeoutLayer::with_status_code(
                StatusCode::REQUEST_TIMEOUT,
                Duration::from_millis(100),
            )),
        )
        .route(
            "/slow-504",
            get(slow).layer(TimeoutLayer::with_status_code(
                StatusCode::GATEWAY_TIMEOUT,
                Duration::from_millis(100),
            )),
        )
        .with_state(app)
        .layer(RequestBodyLimitLayer::new(1024))
        // outermost: applied to every response, including 404/413/408 produced by inner layers
        .layer(set(
            "strict-transport-security",
            "max-age=63072000; includeSubDomains",
        ))
        .layer(set("x-content-type-options", "nosniff"))
        .layer(set(
            "content-security-policy",
            "default-src 'self'; frame-ancestors 'none'",
        ))
        .layer(set("referrer-policy", "strict-origin-when-cross-origin"))
        .layer(set("x-frame-options", "DENY"))
}

/// Retry-After is either delta-seconds or an HTTP-date (RFC 9110 10.2.3).
pub(crate) fn parse_retry_after(v: &str, now: u64) -> Option<u64> {
    if let Ok(secs) = v.trim().parse::<u64>() {
        return Some(secs);
    }
    parse_http_date(v).map(|t| (t as u64).saturating_sub(now))
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (
        yoe + era * 400 + (m <= 2) as i64,
        m,
        doy - (153 * mp + 2) / 5 + 1,
    )
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

pub(crate) fn fmt_http_date(t: i64) -> String {
    let (days, secs) = (t.div_euclid(86400), t.rem_euclid(86400));
    let (y, m, d) = civil_from_days(days);
    let wd = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"][(days + 4).rem_euclid(7) as usize];
    format!(
        "{wd}, {d:02} {} {y} {:02}:{:02}:{:02} GMT",
        MONTHS[m as usize - 1],
        secs / 3600,
        secs % 3600 / 60,
        secs % 60
    )
}

fn parse_http_date(s: &str) -> Option<i64> {
    let p: Vec<&str> = s.split_whitespace().collect();
    let mon = MONTHS.iter().position(|m| p.get(2) == Some(m))? as i64 + 1;
    let hms: Vec<i64> = p
        .get(4)?
        .split(':')
        .filter_map(|x| x.parse().ok())
        .collect();
    Some(
        days_from_civil(p.get(3)?.parse().ok()?, mon, p.get(1)?.parse().ok()?) * 86400
            + hms[0] * 3600
            + hms[1] * 60
            + hms[2],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_survive_a_round_trip() {
        for t in [0, 951_782_400, 1_700_000_000, 4_102_444_800] {
            assert_eq!(parse_http_date(&fmt_http_date(t)), Some(t), "{t}");
        }
        assert_eq!(fmt_http_date(0), "Thu, 01 Jan 1970 00:00:00 GMT");
    }

    #[test]
    fn a_retry_date_in_the_past_means_no_wait() {
        assert_eq!(parse_retry_after(&fmt_http_date(100), 1_000), Some(0));
        assert_eq!(parse_retry_after(" 30 ", 0), Some(30));
    }
}
