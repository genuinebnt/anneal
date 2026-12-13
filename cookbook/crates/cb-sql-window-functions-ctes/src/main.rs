//! The demo: run every check in the order of the old single file and print what they return. A failed check panics,
//! so the binary exits with an error.

use sql_window_functions_ctes::checks::*;

fn main() {
    show(check_window_demo());
    show(check_window_random());
    show(check_window_speed());
    show(check_cte());
    show(check_recursive_cte());
    show(check_lateral());
    show(check_grouping_demo());
    show(check_grouping_random());
    println!("ok");
}

/// Prints a check's lines as soon as it returns, so a later failure still shows the tables before it.
fn show(lines: Vec<String>) {
    for line in lines {
        println!("{line}");
    }
}
