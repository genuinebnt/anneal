//! The binary: runs every check, in the order of the old single file, printing what each one found. A failed check
//! panics, so the binary exits with an error.

fn main() {
    linear_programming_simplex::checks::run();
    println!("all linear-programming checks passed");
}
