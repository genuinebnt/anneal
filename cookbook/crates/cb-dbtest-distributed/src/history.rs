/// What a client did. Values written are unique per run, so a read names the write it saw.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Write(u64),
    /// The value the read returned (0 is the initial value).
    Read(u64),
}

/// One completed operation: invoked at `start`, returned at `end` (ticks). Operations that failed with a definite error
/// are not recorded: they had no effect. (Jepsen's `:info` operations, "maybe happened", are the hard case this
/// recipe does not model; the README says how Elle and Knossos treat them.)
#[derive(Clone, Copy, Debug)]
pub struct Rec {
    pub start: u64,
    pub end: u64,
    pub kind: Kind,
}
