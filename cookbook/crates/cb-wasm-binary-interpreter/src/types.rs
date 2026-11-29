//! The small types every stage shares. A decode failure is an [`Error`] with the byte offset where it happened. Value
//! types are i32 and i64 only. A [`Trap`] is how execution ends when the program does something it may not do, and a
//! [`Value`] is the typed number a caller passes in and gets back. Inside the engine every value is a plain `u64`.

#[derive(Debug, Clone, PartialEq)]
pub struct Error {
    pub(crate) offset: usize,
    pub(crate) msg: String,
}
impl Error {
    /// The byte offset in the input where decoding failed.
    pub fn offset(&self) -> usize {
        self.offset
    }
    /// What was wrong there.
    pub fn message(&self) -> &str {
        &self.msg
    }
}

pub(crate) type Res<T> = Result<T, Error>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ValType {
    I32,
    I64,
}
impl ValType {
    pub(crate) fn from_byte(b: u8) -> Option<ValType> {
        match b {
            0x7F => Some(ValType::I32),
            0x7E => Some(ValType::I64),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FuncType {
    pub(crate) params: Vec<ValType>,
    pub(crate) results: Vec<ValType>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trap {
    Unreachable,
    DivByZero,
    IntOverflow,
    OutOfBoundsMemory,
    UndefinedElement,
    UninitializedElement,
    IndirectCallTypeMismatch,
    CallStackExhausted,
    OutOfFuel,
    NoSuchExport,
    BadArguments,
    Instantiate(&'static str),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Value {
    I32(i32),
    I64(i64),
}
impl Value {
    pub(crate) fn raw(self) -> u64 {
        match self {
            Value::I32(v) => v as u32 as u64,
            Value::I64(v) => v as u64,
        }
    }
    pub(crate) fn ty(self) -> ValType {
        match self {
            Value::I32(_) => ValType::I32,
            Value::I64(_) => ValType::I64,
        }
    }
    pub(crate) fn from_raw(t: ValType, r: u64) -> Value {
        match t {
            ValType::I32 => Value::I32(r as u32 as i32),
            ValType::I64 => Value::I64(r as i64),
        }
    }
}
