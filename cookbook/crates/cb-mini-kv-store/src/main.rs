//! The demo: run every check in the order of the old single file, each in its own folder under one temporary
//! directory, and print the demo line and the model test's totals. A failed check exits with an error.

use mini_kv_store::checks::{self, TempDir};

fn main() -> anyhow::Result<()> {
    let tmp = TempDir::new("c01_mini_kv")?;
    let dir = tmp.path();
    println!("{}", checks::demo(&dir.join("demo"))?);
    checks::check_zero_filled_tail(&dir.join("zero_tail"))?;
    checks::check_failed_delete(&dir.join("failed_delete"))?;
    checks::check_partial_append(&dir.join("partial_append"))?;
    checks::check_reversed_scan(&dir.join("reversed_scan"))?;
    checks::check_directory_syncs(&dir.join("dir_sync"))?;
    checks::check_bad_index_offsets(&dir.join("bad_index"))?;
    checks::check_failed_auto_flush(&dir.join("auto_flush"))?;
    checks::check_merge();
    checks::check_corrupt_table(&dir.join("corrupt"))?;
    for line in checks::check_models(dir)? {
        println!("{line}");
    }
    println!("ALL OK");
    Ok(())
}
