//! Image output: a minimal PNG writer (stored deflate blocks, filter 0, CRC-32 and Adler-32 by hand), the sRGB
//! transfer curve, an ASCII preview, and two measures the checks use on a whole image.

use std::path::PathBuf;

use crate::math::Vec3;

fn crc32(data: &[u8]) -> u32 {
    let mut c = 0xFFFF_FFFFu32;
    for &b in data {
        c ^= b as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 {
                0xEDB88320 ^ (c >> 1)
            } else {
                c >> 1
            };
        }
    }
    !c
}
fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &x in data {
        a = (a + x as u32) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}
fn png_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let mut body = kind.to_vec();
    body.extend_from_slice(data);
    out.extend_from_slice(&body);
    out.extend_from_slice(&crc32(&body).to_be_bytes());
}
pub(crate) fn encode_png(w: usize, h: usize, rgb: &[u8]) -> Vec<u8> {
    // PNG has no empty images, and the header must agree with the data.
    assert!(w > 0 && h > 0, "a PNG needs at least one pixel");
    assert!(
        w.checked_mul(h).and_then(|n| n.checked_mul(3)) == Some(rgb.len()),
        "rgb must hold width * height * 3 bytes"
    );
    let mut raw = Vec::with_capacity((w * 3 + 1) * h);
    for row in rgb.chunks(w * 3) {
        raw.push(0);
        raw.extend_from_slice(row);
    }
    let mut z = vec![0x78, 0x01];
    for (i, c) in raw.chunks(65535).enumerate() {
        z.push(if (i + 1) * 65535 >= raw.len() { 1 } else { 0 });
        z.extend_from_slice(&(c.len() as u16).to_le_bytes());
        z.extend_from_slice(&(!(c.len() as u16)).to_le_bytes());
        z.extend_from_slice(c);
    }
    z.extend_from_slice(&adler32(&raw).to_be_bytes());
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut ihdr = (w as u32).to_be_bytes().to_vec();
    ihdr.extend_from_slice(&(h as u32).to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    png_chunk(&mut out, b"IHDR", &ihdr);
    png_chunk(&mut out, b"IDAT", &z);
    png_chunk(&mut out, b"IEND", &[]);
    out
}
fn srgb8(c: f64) -> u8 {
    let c = if c.is_nan() { 0.0 } else { c.clamp(0.0, 1.0) };
    let e = if c <= 0.0031308 {
        12.92 * c
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    };
    (e * 255.0 + 0.5) as u8
}
fn to_rgb8(fb: &[Vec3]) -> Vec<u8> {
    fb.iter()
        .flat_map(|c| [srgb8(c.x), srgb8(c.y), srgb8(c.z)])
        .collect()
}
fn gallery_dir() -> PathBuf {
    let d = std::env::var_os("COOKBOOK_GALLERY")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("cookbook_gallery"));
    std::fs::create_dir_all(&d).expect("create gallery dir");
    d
}
pub(crate) fn save_png(name: &str, w: usize, h: usize, fb: &[Vec3]) {
    assert!(w <= 400 && h <= 300);
    let path = gallery_dir().join(name);
    std::fs::write(&path, encode_png(w, h, &to_rgb8(fb))).expect("write png");
    println!("wrote {}", path.display());
}
pub(crate) fn ascii_preview(fb: &[Vec3], w: usize, h: usize, cols: usize, rows: usize) -> String {
    const RAMP: &[u8] = b" .:-=+*#%@";
    let mut s = String::new();
    for ry in 0..rows {
        for rx in 0..cols {
            let (x0, y0) = (rx * w / cols, ry * h / rows);
            let (x1, y1) = (
                ((rx + 1) * w / cols).max(x0 + 1),
                ((ry + 1) * h / rows).max(y0 + 1),
            );
            let (mut sum, mut cnt) = (0.0, 0.0);
            for y in y0..y1 {
                for x in x0..x1 {
                    let c = fb[y * w + x];
                    sum += srgb8(c.lum()) as f64 / 255.0;
                    cnt += 1.0;
                }
            }
            s.push(RAMP[((sum / cnt) * (RAMP.len() - 1) as f64).round() as usize] as char);
        }
        s.push('\n');
    }
    s
}

pub(crate) fn all_finite(fb: &[Vec3]) -> bool {
    fb.iter()
        .all(|c| c.is_finite() && c.x >= 0.0 && c.y >= 0.0 && c.z >= 0.0)
}
pub(crate) fn rmse(a: &[Vec3], b: &[Vec3]) -> f64 {
    // plain linear radiance: clamping first would bias the estimate and hide the 1/sqrt(N) trend
    let s: f64 = a
        .iter()
        .zip(b)
        .map(|(x, y)| {
            let d = *x - *y;
            d.dot(d)
        })
        .sum();
    (s / (3.0 * a.len() as f64)).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_checksums_give_their_standard_values() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(adler32(b"Wikipedia"), 0x11E6_0398);
    }

    #[test]
    fn a_png_starts_with_its_signature_and_header() {
        let png = encode_png(2, 1, &[255, 0, 0, 0, 0, 255]);
        assert_eq!(&png[..8], &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
        assert_eq!(&png[12..16], b"IHDR");
        assert_eq!(&png[16..24], &[0, 0, 0, 2, 0, 0, 0, 1], "width 2, height 1");
        assert_eq!(&png[png.len() - 8..png.len() - 4], b"IEND");
    }

    #[test]
    fn srgb_clamps_and_maps_nan_to_black() {
        assert_eq!((srgb8(0.0), srgb8(1.0), srgb8(7.0)), (0, 255, 255));
        assert_eq!((srgb8(f64::NAN), srgb8(-1.0)), (0, 0));
        assert_eq!(srgb8(0.5), 188, "the curve lifts mid grey");
    }
}
