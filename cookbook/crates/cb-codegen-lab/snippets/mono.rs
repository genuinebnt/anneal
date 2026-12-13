// A generic function with a big body, called with six types. `read_bloated` is compiled once per type. `read_inner`
// does the generic part (one conversion) and passes a concrete `&[u8]` to a nested function that is not generic.
// `read_never` is the same with `#[inline(never)]` on the nested function. LLVM, which sees one small caller per type,
// may inline the nested function back into each wrapper; the attribute is what makes the sharing certain.

#[inline(never)]
pub fn read_bloated<T: AsRef<[u8]>>(data: T) -> u64 {
    let b = data.as_ref();
    let mut h = 1469598103934665603u64;
    for (i, &x) in b.iter().enumerate() {
        h ^= x as u64;
        h = h.wrapping_mul(1099511628211);
        if i % 7 == 0 {
            h = h.rotate_left(13) ^ (b.len() as u64);
        }
        if x == b'\n' {
            h = h.wrapping_add(i as u64 * 31);
        }
    }
    for w in b.windows(3) {
        h = h.wrapping_add((w[0] as u64) << 16 | (w[1] as u64) << 8 | w[2] as u64);
    }
    h
}

#[inline(never)]
pub fn read_inner<T: AsRef<[u8]>>(data: T) -> u64 {
    fn inner(b: &[u8]) -> u64 {
        let mut h = 1469598103934665603u64;
        for (i, &x) in b.iter().enumerate() {
            h ^= x as u64;
            h = h.wrapping_mul(1099511628211);
            if i % 7 == 0 {
                h = h.rotate_left(13) ^ (b.len() as u64);
            }
            if x == b'\n' {
                h = h.wrapping_add(i as u64 * 31);
            }
        }
        for w in b.windows(3) {
            h = h.wrapping_add((w[0] as u64) << 16 | (w[1] as u64) << 8 | w[2] as u64);
        }
        h
    }
    inner(data.as_ref())
}

#[inline(never)]
pub fn read_never<T: AsRef<[u8]>>(data: T) -> u64 {
    #[inline(never)]
    fn inner(b: &[u8]) -> u64 {
        let mut h = 1469598103934665603u64;
        for (i, &x) in b.iter().enumerate() {
            h ^= x as u64;
            h = h.wrapping_mul(1099511628211);
            if i % 7 == 0 {
                h = h.rotate_left(13) ^ (b.len() as u64);
            }
            if x == b'\n' {
                h = h.wrapping_add(i as u64 * 31);
            }
        }
        for w in b.windows(3) {
            h = h.wrapping_add((w[0] as u64) << 16 | (w[1] as u64) << 8 | w[2] as u64);
        }
        h
    }
    inner(data.as_ref())
}

#[no_mangle]
pub fn all_bloated() -> u64 {
    read_bloated("a") ^ read_bloated(String::from("b")) ^ read_bloated(vec![1u8]) ^ read_bloated([1u8, 2]) ^ read_bloated(&[3u8][..]) ^ read_bloated(Box::<[u8]>::from(&[4u8][..]))
}

#[no_mangle]
pub fn all_inner() -> u64 {
    read_inner("a") ^ read_inner(String::from("b")) ^ read_inner(vec![1u8]) ^ read_inner([1u8, 2]) ^ read_inner(&[3u8][..]) ^ read_inner(Box::<[u8]>::from(&[4u8][..]))
}

#[no_mangle]
pub fn all_never() -> u64 {
    read_never("a") ^ read_never(String::from("b")) ^ read_never(vec![1u8]) ^ read_never([1u8, 2]) ^ read_never(&[3u8][..]) ^ read_never(Box::<[u8]>::from(&[4u8][..]))
}
