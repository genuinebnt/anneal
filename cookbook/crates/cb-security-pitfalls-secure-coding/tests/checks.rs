//! Every vulnerable/fixed pair, one test each. A check panics on its first failed assert, and the message names the
//! attack. The binary runs the same functions in the same order.

use security_pitfalls_secure_coding::checks;

#[test]
fn every_pair_is_in_the_report_once() {
    let names: Vec<&str> = checks::PAIRS.iter().map(|(name, _)| *name).collect();
    assert_eq!(names.len(), 16);
    let mut unique = names.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), names.len());
}

macro_rules! pair {
    ($($name:ident),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                checks::$name();
            }
        )*
    };
}

pair!(
    sql_injection,
    path_traversal,
    toctou,
    command_injection,
    xss,
    ssrf,
    open_redirect,
    redos,
    sizes_and_limits,
    input_limits,
    stale_buffer,
    timing,
    predictable_tokens,
    log_injection,
    mass_assignment,
    csrf,
);
