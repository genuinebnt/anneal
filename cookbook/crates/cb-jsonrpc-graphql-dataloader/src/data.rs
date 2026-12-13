//! The data all three API styles serve: five authors and ten books, in memory. The `Backend` stands for a database
//! session, one per request: every lookup counts as a round trip and is logged as the SQL it would be, so the checks
//! can count the N+1 problem.

use std::collections::HashMap;
use std::sync::atomic::AtomicU32;
use std::sync::atomic::Ordering::SeqCst;
use std::sync::{Arc, Mutex};
#[derive(Clone, Debug)]
pub(crate) struct Author {
    pub(crate) id: u64,
    pub(crate) name: String,
    pub(crate) born: u32,
    pub(crate) bio: String,
}
#[derive(Clone, Debug)]
pub(crate) struct Book {
    pub(crate) id: u64,
    pub(crate) title: String,
    pub(crate) year: u32,
    pub(crate) author_id: u64,
    pub(crate) pages: u32,
    pub(crate) summary: String,
}
pub(crate) struct Data {
    pub(crate) authors: Vec<Author>,
    pub(crate) books: Vec<Book>,
}
pub(crate) fn make_data() -> Data {
    let names = [
        "Ada Lovelace",
        "Alan Turing",
        "Grace Hopper",
        "Edsger Dijkstra",
        "Barbara Liskov",
    ];
    let authors = names
        .iter()
        .enumerate()
        .map(|(i, n)| Author {
            id: i as u64 + 1,
            name: n.to_string(),
            born: 1815 + i as u32 * 30,
            bio: format!(
                "{n} was a pioneer of computing. {}",
                "Lorem ipsum dolor sit amet. ".repeat(6)
            ),
        })
        .collect();
    let books = (0..10u64)
        .map(|i| Book {
            id: i + 1,
            title: format!("Book {}", i + 1),
            year: 1930 + i as u32 * 5,
            author_id: i % 5 + 1,
            pages: 100 + i as u32 * 10,
            summary: format!(
                "A long summary of book {}. {}",
                i + 1,
                "More words here. ".repeat(8)
            ),
        })
        .collect();
    Data { authors, books }
}

/// One per request, like a DB session: counts the round trips the resolvers cause.
pub(crate) struct Backend {
    d: Arc<Data>,
    pub(crate) calls: AtomicU32,
    pub(crate) log: Mutex<Vec<String>>,
}
impl Backend {
    /// A fresh session over the data, with no calls counted yet.
    pub(crate) fn new(d: Arc<Data>) -> Backend {
        Backend {
            d,
            calls: AtomicU32::new(0),
            log: Mutex::new(vec![]),
        }
    }
    fn hit(&self, sql: String) {
        self.calls.fetch_add(1, SeqCst);
        self.log.lock().unwrap().push(sql);
    }
    pub(crate) fn all_authors(&self) -> Vec<Author> {
        self.hit("SELECT * FROM authors".into());
        self.d.authors.clone()
    }
    pub(crate) fn author(&self, id: u64) -> Option<Author> {
        self.hit(format!("SELECT * FROM authors WHERE id = {id}"));
        self.d.authors.iter().find(|a| a.id == id).cloned()
    }
    pub(crate) fn books_for(&self, aid: u64) -> Vec<Book> {
        self.hit(format!("SELECT * FROM books WHERE author_id = {aid}"));
        self.d
            .books
            .iter()
            .filter(|b| b.author_id == aid)
            .cloned()
            .collect()
    }
    pub(crate) fn books_for_many(&self, ids: &[u64]) -> HashMap<u64, Vec<Book>> {
        self.hit(format!("SELECT * FROM books WHERE author_id IN {ids:?}"));
        ids.iter()
            .map(|i| {
                (
                    *i,
                    self.d
                        .books
                        .iter()
                        .filter(|b| b.author_id == *i)
                        .cloned()
                        .collect(),
                )
            })
            .collect()
    }
    pub(crate) fn authors_many(&self, ids: &[u64]) -> HashMap<u64, Option<Author>> {
        self.hit(format!("SELECT * FROM authors WHERE id IN {ids:?}"));
        ids.iter()
            .map(|i| (*i, self.d.authors.iter().find(|a| a.id == *i).cloned()))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_lookup_is_one_counted_call() {
        let be = Backend::new(Arc::new(make_data()));
        assert_eq!(be.all_authors().len(), 5);
        assert_eq!(be.books_for(1).len(), 2);
        assert!(be.author(42).is_none());
        let many = be.books_for_many(&[1, 2]);
        assert_eq!(many.values().map(Vec::len).sum::<usize>(), 4);
        assert_eq!(be.calls.load(SeqCst), 4);
        assert_eq!(
            be.log.lock().unwrap()[3],
            "SELECT * FROM books WHERE author_id IN [1, 2]"
        );
    }
}
