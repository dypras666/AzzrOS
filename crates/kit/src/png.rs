// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! Reads the PNG pictures that programs bring as their icons.
use crate::gfx::Canvas;

/// Pictures of 8 bits per channel that are not interlaced, up to 1024 pixels wide and high.
pub fn decode(d: &[u8]) -> Option<Canvas> {
    let mut rest = d.strip_prefix(b"\x89PNG\r\n\x1a\n")?;
    let (mut w, mut h, mut kind) = (0usize, 0usize, 0u8);
    let (mut data, mut palette, mut alpha): (Vec<u8>, &[u8], &[u8]) = (vec![], &[], &[]);
    while rest.len() >= 12 {
        let len = u32::from_be_bytes(rest[..4].try_into().ok()?) as usize;
        if len > rest.len() - 12 { return None }
        let (name, body) = (&rest[4..8], &rest[8..8 + len]);
        match name {
            b"IHDR" => {
                if len != 13 || body[8] != 8 || body[12] != 0 { return None }
                let n = |i: usize| u32::from_be_bytes([body[i], body[i + 1], body[i + 2], body[i + 3]]) as usize;
                (w, h, kind) = (n(0), n(4), body[9]);
            }
            b"PLTE" => palette = body,
            b"tRNS" => alpha = body,
            b"IDAT" => data.extend_from_slice(body),
            b"IEND" => break,
            _ => {}
        }
        rest = &rest[12 + len..];
    }
    let bpp = match kind { 0 | 3 => 1, 2 => 3, 4 => 2, 6 => 4, _ => return None };
    if !(1..=1024).contains(&w) || !(1..=1024).contains(&h) { return None }
    let stride = w * bpp;
    let mut raw = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(&data, (stride + 1) * h).ok()?;
    if raw.len() != (stride + 1) * h { return None }
    let mut c = Canvas::new(w as i32, h as i32);
    for y in 0..h {
        let (done, now) = raw.split_at_mut(y * (stride + 1));
        let up = if y > 0 { &done[(y - 1) * (stride + 1) + 1..] } else { &[] };
        let (filter, row) = now[..stride + 1].split_first_mut()?;
        for i in 0..stride {
            let a = if i >= bpp { row[i - bpp] } else { 0 } as i32;
            let b = up.get(i).copied().unwrap_or(0) as i32;
            let c = if i >= bpp { up.get(i - bpp).copied().unwrap_or(0) } else { 0 } as i32;
            let p = match filter {
                0 => 0, 1 => a, 2 => b, 3 => (a + b) / 2,
                4 => { let (pa, pb, pc) = ((b - c).abs(), (a - c).abs(), (a + b - 2 * c).abs()); if pa <= pb && pa <= pc { a } else if pb <= pc { b } else { c } }
                _ => return None,
            };
            row[i] = row[i].wrapping_add(p as u8);
        }
        for (x, s) in row.chunks_exact(bpp).enumerate() {
            let [r, g, b, a] = match kind {
                0 => [s[0], s[0], s[0], 255], 2 => [s[0], s[1], s[2], 255], 4 => [s[0], s[0], s[0], s[1]], 6 => [s[0], s[1], s[2], s[3]],
                _ => { let i = s[0] as usize; let p = palette.get(i * 3..i * 3 + 3)?; [p[0], p[1], p[2], alpha.get(i).copied().unwrap_or(255)] }
            }.map(|v| v as u32);
            let m = |v: u32| (v * a + 127) / 255;
            c.px[y * w + x] = a << 24 | m(r) << 16 | m(g) << 8 | m(b);
        }
    }
    Some(c)
}

/// Make a picture smaller (or larger), every new pixel being the average of what it covers.
pub fn scaled(c: &Canvas, size: i32) -> Canvas {
    let mut out = Canvas::new(size, size);
    let span = |i: i32, n: i32| ((i as i64 * n as i64 / size as i64) as i32, (((i + 1) as i64 * n as i64 + size as i64 - 1) / size as i64) as i32);
    for y in 0..size {
        let (y0, y1) = span(y, c.h);
        for x in 0..size {
            let (x0, x1) = span(x, c.w);
            let mut sum = [0u32; 4];
            for yy in y0..y1 { for p in &c.px[(yy * c.w + x0) as usize..(yy * c.w + x1) as usize] { for (i, s) in sum.iter_mut().enumerate() { *s += p >> (24 - 8 * i) & 255 } } }
            let n = ((y1 - y0) * (x1 - x0)).max(1) as u32;
            out.px[(y * size + x) as usize] = sum.iter().fold(0, |p, s| p << 8 | (s + n / 2) / n);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn pictures() {
        let make = |kind: png::ColorType, w: u32, h: u32, data: &[u8], palette: Option<&[u8]>| {
            let mut out = vec![];
            let mut e = png::Encoder::new(&mut out, w, h);
            e.set_color(kind);
            if let Some(p) = palette { e.set_palette(p) }
            e.write_header().unwrap().write_image_data(data).unwrap();
            out
        };
        let noise: Vec<u8> = (0..40 * 30 * 4u32).map(|i| (i.wrapping_mul(2654435761) >> 13) as u8 ^ (i / 160) as u8).collect();
        let c = decode(&make(png::ColorType::Rgba, 40, 30, &noise, None)).unwrap();
        for (p, s) in c.px.iter().zip(noise.chunks(4)) { assert_eq!((p >> 24) as u8, s[3]); assert_eq!((p >> 16 & 255), (s[0] as u32 * s[3] as u32 + 127) / 255) }
        let c = decode(&make(png::ColorType::Rgb, 4, 2, &noise[..24], None)).unwrap();
        assert_eq!(c.px[7], 0xff000000 | (noise[21] as u32) << 16 | (noise[22] as u32) << 8 | noise[23] as u32);
        assert_eq!(decode(&make(png::ColorType::Indexed, 2, 1, &[1, 0], Some(&[1, 2, 3, 4, 5, 6]))).unwrap().px, [0xff040506, 0xff010203]);
        assert!(decode(&make(png::ColorType::Indexed, 2, 1, &[9, 0], Some(&[1, 2, 3]))).is_none());
        // Damage gives no picture or another one, never a crash.
        let good = make(png::ColorType::Rgba, 40, 30, &noise, None);
        for i in 0..good.len().min(400) { let mut b = good.clone(); b[i] ^= 0x55; decode(&b); decode(&good[..i]); }
        let mut c = Canvas::new(4, 4);
        c.px.fill(0xff102030);
        assert!(scaled(&c, 3).px.iter().chain(&scaled(&c, 9).px).all(|p| *p == 0xff102030));
    }
}
