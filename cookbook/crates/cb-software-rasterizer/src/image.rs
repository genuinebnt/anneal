//! The gallery output: a PPM and a PNG written by hand (stored deflate blocks, CRC-32 and Adler-32), and a preview in
//! the terminal.

fn gallery_dir() -> std::path::PathBuf {
    let d = match std::env::var_os("COOKBOOK_GALLERY") {
        Some(p) => std::path::PathBuf::from(p),
        None => std::env::temp_dir().join("cookbook_gallery"),
    };
    std::fs::create_dir_all(&d).expect("create gallery dir");
    d
}

/// Binary PPM (P6): the simplest image format there is: a text header then raw RGB bytes.
fn write_ppm(path: &std::path::Path, w: usize, h: usize, rgb: &[u8]) {
    let mut out = format!("P6\n{w} {h}\n255\n").into_bytes();
    out.extend_from_slice(rgb);
    std::fs::write(path, out).expect("write ppm");
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &x in data {
        a = (a + x as u32) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

/// Minimal PNG: signature, IHDR, one IDAT holding a zlib stream of STORED (uncompressed) deflate blocks, IEND.
fn write_png(path: &std::path::Path, w: usize, h: usize, rgb: &[u8]) {
    assert_eq!(rgb.len(), w * h * 3);
    let mut raw = Vec::with_capacity((w * 3 + 1) * h);
    for y in 0..h {
        raw.push(0); // filter type 0 = none
        raw.extend_from_slice(&rgb[y * w * 3..(y + 1) * w * 3]);
    }
    let mut z = vec![0x78, 0x01]; // zlib header, no compression
    let mut chunks = raw.chunks(65535).peekable();
    while let Some(c) = chunks.next() {
        z.push(if chunks.peek().is_none() { 1 } else { 0 }); // BFINAL, BTYPE=00 (stored)
        z.extend_from_slice(&(c.len() as u16).to_le_bytes());
        z.extend_from_slice(&(!(c.len() as u16)).to_le_bytes());
        z.extend_from_slice(c);
    }
    z.extend_from_slice(&adler32(&raw).to_be_bytes());
    let mut png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut chunk = |kind: &[u8; 4], data: &[u8]| {
        png.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let mut body = kind.to_vec();
        body.extend_from_slice(data);
        png.extend_from_slice(&body);
        png.extend_from_slice(&crc32(&body).to_be_bytes());
    };
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&(w as u32).to_be_bytes());
    ihdr.extend_from_slice(&(h as u32).to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]); // 8-bit, truecolour RGB
    chunk(b"IHDR", &ihdr);
    chunk(b"IDAT", &z);
    chunk(b"IEND", &[]);
    std::fs::write(path, png).expect("write png");
}

/// Save both PPM and PNG next to each other; prints the PNG path.
pub(crate) fn save_image(name: &str, w: usize, h: usize, rgb: &[u8]) {
    assert!(
        w <= 400 && h <= 300,
        "gallery images are limited to 400x300"
    );
    let dir = gallery_dir();
    write_ppm(&dir.join(format!("{name}.ppm")), w, h, rgb);
    let p = dir.join(format!("{name}.png"));
    write_png(&p, w, h, rgb);
    println!("wrote {} ({w}x{h})", p.display());
}

/// Terminal preview: average each cell's luminance and map it through a character ramp.
pub(crate) fn ascii_preview(w: usize, h: usize, rgb: &[u8], cols: usize) {
    let ramp = b" .:-=+*#%@";
    let cw = (w as f32 / cols as f32).max(1.0);
    let ch = cw * 2.0; // terminal cells are about twice as tall as wide
    let rows = (h as f32 / ch).floor() as usize;
    for r in 0..rows {
        let mut line = String::new();
        for c in 0..cols {
            let (x0, x1) = (
                (c as f32 * cw) as usize,
                (((c + 1) as f32 * cw) as usize).min(w),
            );
            let (y0, y1) = (
                (r as f32 * ch) as usize,
                (((r + 1) as f32 * ch) as usize).min(h),
            );
            let (mut s, mut n) = (0.0f32, 0.0f32);
            for y in y0..y1 {
                for x in x0..x1 {
                    let i = (y * w + x) * 3;
                    s += 0.2126 * rgb[i] as f32
                        + 0.7152 * rgb[i + 1] as f32
                        + 0.0722 * rgb[i + 2] as f32;
                    n += 1.0;
                }
            }
            let l = if n > 0.0 { s / n / 255.0 } else { 0.0 };
            line.push(ramp[((l * 9.0).round() as usize).min(9)] as char);
        }
        println!("{line}");
    }
}
