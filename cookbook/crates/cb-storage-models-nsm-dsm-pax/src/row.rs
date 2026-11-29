//! The table: `id u64, qty u32, price i64, cat` (a short low-cardinality string) and `name` (a variable string). A
//! value, a row, and the byte images the layouts store.

/// One value: unsigned (id, qty), signed (price) or text (cat, name).
#[derive(Clone, PartialEq, Debug)]
pub enum Val {
    U(u64),
    I(i64),
    S(String),
}

impl Val {
    pub(crate) fn num(&self) -> i64 {
        match self {
            Val::U(x) => *x as i64,
            Val::I(x) => *x,
            Val::S(_) => panic!("not numeric"),
        }
    }
}

/// One row of the table. Column c of the layouts is field c here, in this order.
#[derive(Clone)]
pub struct Row {
    pub id: u64,
    pub qty: u32,
    pub price: i64,
    pub cat: String,
    pub name: String,
}

impl Row {
    pub(crate) fn val(&self, c: usize) -> Val {
        match c {
            0 => Val::U(self.id),
            1 => Val::U(self.qty as u64),
            2 => Val::I(self.price),
            3 => Val::S(self.cat.clone()),
            _ => Val::S(self.name.clone()),
        }
    }
    pub(crate) fn fixed(&self, c: usize) -> Vec<u8> {
        match c {
            0 => self.id.to_le_bytes().to_vec(),
            1 => self.qty.to_le_bytes().to_vec(),
            _ => self.price.to_le_bytes().to_vec(),
        }
    }
    /// NSM row image: id, qty, price, cat (u8 len + bytes), name (u16 len + bytes).
    pub(crate) fn encode(&self) -> Vec<u8> {
        let mut v = Vec::new();
        (0..3).for_each(|c| v.extend(self.fixed(c)));
        v.push(self.cat.len() as u8);
        v.extend(self.cat.as_bytes());
        v.extend((self.name.len() as u16).to_le_bytes());
        v.extend(self.name.as_bytes());
        v
    }
}
pub(crate) fn decode_fixed(c: usize, b: &[u8]) -> Val {
    match c {
        0 => Val::U(u64::from_le_bytes(b.try_into().unwrap())),
        1 => Val::U(u32::from_le_bytes(b.try_into().unwrap()) as u64),
        _ => Val::I(i64::from_le_bytes(b.try_into().unwrap())),
    }
}
pub(crate) fn text(b: &[u8]) -> Val {
    Val::S(String::from_utf8(b.to_vec()).unwrap())
}
