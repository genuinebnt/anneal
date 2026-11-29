//! The demo: run every check in the order of the old single file, all drawing from one seeded generator, and print
//! the tables they return. A failed check panics, so the binary exits with an error.

use timeseries_sketches_downsampling_anomaly::checks::*;

fn main() {
    let mut rng = Rng::new(SEED);
    show(check_lttb_properties(&mut rng));
    show(check_downsampling(&mut rng));
    show(check_ddsketch(&mut rng));
    show(check_tdigest(&mut rng));
    show(check_ewma(&mut rng));
    show(check_decomposition(&mut rng));
    show(check_anomaly(&mut rng));
    show(check_changepoints(&mut rng));
    show(check_forecasting(&mut rng));
    println!("\nall timeseries_sketches_downsampling_anomaly checks passed");
}

/// Prints a check's lines as soon as it returns, so a later failure still shows the tables before it.
fn show(lines: Vec<String>) {
    for line in lines {
        println!("{line}");
    }
}
