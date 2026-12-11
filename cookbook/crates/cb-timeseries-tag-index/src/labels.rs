//! A series is identified by its label set. The metric name is just the label `__name__`.
use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Labels(Vec<(String, String)>);

impl Labels {
    /// Build from pairs in any order. A repeated name keeps its last value; an empty value means "no such label" and is dropped,
    /// which is how Prometheus treats it.
    pub fn new<S: AsRef<str>>(pairs: &[(S, S)]) -> Labels {
        let mut v: Vec<(String, String)> = Vec::new();
        for (k, val) in pairs {
            let (k, val) = (k.as_ref().to_string(), val.as_ref().to_string());
            v.retain(|(x, _)| *x != k);
            if !val.is_empty() {
                v.push((k, val));
            }
        }
        v.sort();
        Labels(v)
    }

    pub fn get(&self, name: &str) -> &str {
        self.0.binary_search_by(|(k, _)| k.as_str().cmp(name)).map_or("", |i| self.0[i].1.as_str())
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.0.iter().map(|(k, v)| (k.as_str(), v.as_str()))
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The identity of the series: two label sets are the same series exactly when this string is equal.
    pub fn key(&self) -> String {
        self.to_string()
    }
}

impl fmt::Display for Labels {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{{")?;
        for (i, (k, v)) in self.0.iter().enumerate() {
            if i > 0 {
                write!(f, ",")?;
            }
            write!(f, "{k}=\"{v}\"")?;
        }
        write!(f, "}}")
    }
}
