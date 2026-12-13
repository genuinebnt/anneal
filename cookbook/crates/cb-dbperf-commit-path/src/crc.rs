//! CRC-32 (IEEE, reflected): a byte-at-a-time table and slicing-by-8.

const fn make_tables() -> [[u32; 256]; 8] {
    let mut t = [[0u32; 256]; 8];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 == 1 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            k += 1;
        }
        t[0][i] = c;
        i += 1;
    }
    let mut i = 0;
    while i < 256 {
        let mut s = 1;
        while s < 8 {
            let p = t[s - 1][i];
            t[s][i] = (p >> 8) ^ t[0][(p & 255) as usize];
            s += 1;
        }
        i += 1;
    }
    t
}

static T: [[u32; 256]; 8] = make_tables();

pub fn bytewise(seed: u32, data: &[u8]) -> u32 {
    let mut c = !seed;
    for &b in data {
        c = T[0][((c ^ b as u32) & 255) as usize] ^ (c >> 8);
    }
    !c
}

pub fn slice8(seed: u32, data: &[u8]) -> u32 {
    let mut c = !seed;
    let mut chunks = data.chunks_exact(8);
    for ch in &mut chunks {
        let lo = u32::from_le_bytes([ch[0], ch[1], ch[2], ch[3]]) ^ c;
        let hi = u32::from_le_bytes([ch[4], ch[5], ch[6], ch[7]]);
        c = T[7][(lo & 255) as usize]
            ^ T[6][((lo >> 8) & 255) as usize]
            ^ T[5][((lo >> 16) & 255) as usize]
            ^ T[4][(lo >> 24) as usize]
            ^ T[3][(hi & 255) as usize]
            ^ T[2][((hi >> 8) & 255) as usize]
            ^ T[1][((hi >> 16) & 255) as usize]
            ^ T[0][(hi >> 24) as usize];
    }
    for &b in chunks.remainder() {
        c = T[0][((c ^ b as u32) & 255) as usize] ^ (c >> 8);
    }
    !c
}
