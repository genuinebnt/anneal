//! The plan cache: fingerprint -> the plan made for the FIRST literals seen (parameter sniffing). An entry remembers
//! the schema and statistics versions of the tables its query reads, and is invalid exactly when one of them moved.

use std::collections::HashMap;

use crate::catalog::{Db, T, U};
use crate::optimizer::{Plan, optimise};
use crate::query::{Query, fingerprint, sql};

#[derive(Default)]
pub(crate) struct CacheStats {
    pub(crate) hits: usize,
    pub(crate) misses: usize,
    pub(crate) invalidated: usize,
}

pub(crate) struct Entry {
    pub(crate) plan: Plan,
    versions: ([u64; 2], [u64; 2]), // (schema, stats) of both tables at planning time; compared only for the tables the query reads
    tables: Vec<usize>,
}

#[derive(Default)]
pub(crate) struct Cache {
    pub(crate) map: HashMap<String, Entry>,
    pub(crate) st: CacheStats,
}

impl Cache {
    fn valid(db: &Db, e: &Entry) -> bool {
        e.tables
            .iter()
            .all(|&t| e.versions.0[t] == db.schema_ver[t] && e.versions.1[t] == db.stats_ver[t])
    }
    /// Returns (plan, was_hit).
    pub(crate) fn get_plan(&mut self, db: &Db, q: &Query) -> (Plan, bool) {
        let fp = fingerprint(&sql(q));
        if let Some(e) = self.map.get(&fp) {
            if Self::valid(db, e) {
                self.st.hits += 1;
                return (e.plan, true);
            }
            self.st.invalidated += 1;
        }
        self.st.misses += 1;
        let plan = optimise(db, q).0;
        self.map.insert(
            fp,
            Entry {
                plan,
                versions: (db.schema_ver, db.stats_ver),
                tables: if q.join { vec![T, U] } else { vec![T] },
            },
        );
        (plan, false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{Sample, gen_db};
    use crate::query::Pred;

    #[test]
    fn literals_share_an_entry_and_only_a_change_to_a_read_table_invalidates_it() {
        let mut db = gen_db(2);
        let mut cache = Cache::default();
        let q = |lo| Query {
            preds: vec![Pred { c: 1, lo, hi: lo }],
            join: false,
            hints: vec![],
        };
        assert!(!cache.get_plan(&db, &q(5)).1);
        assert!(
            cache.get_plan(&db, &q(600)).1,
            "a different literal is the same statement"
        );
        db.analyze(U, Sample::Good);
        assert!(cache.get_plan(&db, &q(7)).1, "the query does not read u");
        db.analyze(T, Sample::Good);
        assert!(!cache.get_plan(&db, &q(7)).1);
        assert_eq!(
            (cache.st.hits, cache.st.misses, cache.st.invalidated),
            (2, 2, 1)
        );
    }
}
