//! The binary: one seeded generator threaded through the three experiments, in the order of the old single file. Each
//! experiment prints its lines and tables as it goes, and a failed check panics, so the binary exits with an error.

use spann_disk_ivf_lite::Rng;
use spann_disk_ivf_lite::checks::{main_comparison, pruning_studies, replication_studies};

fn main() {
    let mut rng = Rng::new(0x874_874);
    replication_studies(&mut rng);
    pruning_studies(&mut rng);
    main_comparison(&mut rng);
    println!("\nall SPANN-lite checks passed");
}
