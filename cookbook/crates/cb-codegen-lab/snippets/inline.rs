// A tiny function called once per element, with three inline hints. The loops are identical; only the hint differs.
// The helpers are private on purpose: a hint on an exported (`#[no_mangle]`) function is ignored, and a call to one goes
// through the symbol table, which the compiler may not assume is the function it can see.

#[inline(never)]
fn inl_add_never(a: u32, b: u32) -> u32 {
    a.wrapping_mul(31).wrapping_add(b)
}

#[inline(always)]
fn inl_add_always(a: u32, b: u32) -> u32 {
    a.wrapping_mul(31).wrapping_add(b)
}

fn inl_add_default(a: u32, b: u32) -> u32 {
    a.wrapping_mul(31).wrapping_add(b)
}

#[no_mangle]
pub fn inl_hash_never(v: &[u32]) -> u32 {
    let mut h = 7u32;
    for &x in v {
        h = inl_add_never(h, x);
    }
    h
}

#[no_mangle]
pub fn inl_hash_always(v: &[u32]) -> u32 {
    let mut h = 8u32; // different seeds keep LLVM from merging the identical functions into one symbol
    for &x in v {
        h = inl_add_always(h, x);
    }
    h
}

#[no_mangle]
pub fn inl_hash_default(v: &[u32]) -> u32 {
    let mut h = 9u32;
    for &x in v {
        h = inl_add_default(h, x);
    }
    h
}

// The error path. `inl_digit_inline` builds its message in the hot function; `inl_digit_cold` calls a function marked
// `#[cold]`, so the hot function stays small and the compiler moves the call off the fall-through path.

#[inline(never)]
#[cold]
fn inl_fail(b: u8) -> u32 {
    let msg = format!("not a digit: {b:#04x}");
    panic!("{msg}");
}

#[no_mangle]
pub fn inl_digit_inline(b: u8) -> u32 {
    if b.is_ascii_digit() {
        (b - b'0') as u32
    } else {
        let msg = format!("not a digit: {b:#04x}");
        panic!("{msg}");
    }
}

#[no_mangle]
pub fn inl_digit_cold(b: u8) -> u32 {
    if b.is_ascii_digit() { (b - b'0') as u32 } else { inl_fail(b) }
}
