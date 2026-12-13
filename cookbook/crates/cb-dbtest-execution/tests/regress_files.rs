//! Shape 3: golden files. The `.out` file is reviewed by a human once; afterwards any behaviour change is a diff.
use dbtest_execution::regress::{first_difference, transcript};

#[test]
fn every_script_matches_its_expected_output() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/regress");
    let mut n = 0;
    for ent in std::fs::read_dir(&dir).unwrap() {
        let path = ent.unwrap().path();
        if path.extension().is_none_or(|e| e != "sql") {
            continue;
        }
        let actual = transcript(&std::fs::read_to_string(&path).unwrap());
        let out = path.with_extension("out");
        if std::env::var("UPDATE_EXPECTED").is_ok() {
            std::fs::write(&out, &actual).unwrap(); // then READ the diff in version control before committing it
            continue;
        }
        let expected = std::fs::read_to_string(&out).unwrap_or_else(|_| panic!("{} has no expected file: run with UPDATE_EXPECTED=1 and review", path.display()));
        if let Some(d) = first_difference(&expected, &actual) {
            panic!("{} differs from {}: {d}", path.display(), out.display());
        }
        n += 1;
    }
    assert!(n >= 2 || std::env::var("UPDATE_EXPECTED").is_ok());
}
