use dbtest_bug_catalog::catalog;

#[test]
fn every_check_passes_on_the_correct_version() {
    for e in catalog() {
        assert!((e.check)(false).is_ok(), "{}: correct version failed: {:?}", e.name, (e.check)(false));
    }
}

#[test]
fn every_check_catches_its_bug() {
    for e in catalog() {
        let r = (e.check)(true);
        assert!(r.is_err(), "{} ({}): the bug was not caught", e.name, e.technique);
        println!("{:28} {}", e.name, r.unwrap_err());
    }
}

#[test]
fn the_catalog_has_thirteen_distinct_entries_with_distinct_techniques_described() {
    let c = catalog();
    assert_eq!(c.len(), 13);
    let mut names: Vec<_> = c.iter().map(|e| e.name).collect();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), 13);
    assert!(c.iter().all(|e| !e.technique.is_empty() && !e.symptom.is_empty()));
}
