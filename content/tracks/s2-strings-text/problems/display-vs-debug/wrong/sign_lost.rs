use std::fmt;

#[derive(Debug)]
pub struct Money {
    pub cents: i64,
    pub currency: &'static str,
}

impl fmt::Display for Money {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(&format!(
            "{}.{:02} {}",
            self.cents / 100,
            (self.cents % 100).abs(),
            self.currency
        ))
    }
}
