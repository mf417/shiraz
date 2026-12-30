// SPDX-License-Identifier: GPL-3.0-only
//! Common software window operations on straight ARGB pixels. Process one
//! scanline at a time, never pin the Java heap or retain an app's buffers.
//! Keep transformed, filtered, aliased and fractional-AA draws on the
//! framework path. Reject unsupported inputs before touching the destination.

mod jni;
mod pages;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Size {
    w: usize,
    h: usize,
}

impl Size {
    fn new(w: i32, h: i32) -> Option<Self> {
        if !(1..=8192).contains(&w) || !(1..=8192).contains(&h) || w * h > 32 * 1024 * 1024 {
            return None;
        }
        Some(Self {
            w: w as usize,
            h: h as usize,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Rect {
    left: usize,
    top: usize,
    right: usize,
    bottom: usize,
}

impl Rect {
    fn within([l, t, r, b]: [i32; 4], size: Size) -> Option<Self> {
        if l < 0 || t < 0 || r <= l || b <= t || r as usize > size.w || b as usize > size.h {
            return None;
        }
        Some(Self {
            left: l as usize,
            top: t as usize,
            right: r as usize,
            bottom: b as usize,
        })
    }

    fn width(self) -> usize {
        self.right - self.left
    }

    fn height(self) -> usize {
        self.bottom - self.top
    }

    fn clip(self, [l, t, r, b]: [f64; 4]) -> Option<Self> {
        // Match Canvas coverage at pixel centers, including negative origins.
        let edge = |v: f64| (v - 0.5).ceil() as usize;
        let clipped = Self {
            left: self.left.max(edge(l)),
            top: self.top.max(edge(t)),
            right: self.right.min(edge(r)),
            bottom: self.bottom.min(edge(b)),
        };
        (clipped.left < clipped.right && clipped.top < clipped.bottom).then_some(clipped)
    }
}

/// A false result means JNI raised an exception. Never retry a partial write.
trait Pixels {
    fn read(&self, offset: usize, row: &mut [u32]) -> bool;
    fn write(&mut self, offset: usize, row: &[u32]) -> bool;
}

// For straight colors a fully opaque destination makes the denominator
// constant. This is the common case for the map scrim and page backdrops.
// Evaluate red and blue in independent 16-bit lanes. For 0 <= n <= 65025,
// round(n / 255) == (t + (t >> 8)) >> 8 with t = n + 128.
#[inline]
fn over_opaque(src: u32, dst: u32, alpha: u32) -> u32 {
    const RB: u32 = 0x00ff00ff;
    let inverse = 255 - alpha;
    let rb = (src & RB) * alpha + (dst & RB) * inverse + 0x00800080;
    let g = ((src >> 8) & 255) * alpha + ((dst >> 8) & 255) * inverse;
    0xff000000 | (((rb + ((rb >> 8) & RB)) >> 8) & RB) | (((g + 127) / 255) << 8)
}

#[inline]
fn over(src: u32, dst: u32, opacity: u32) -> u32 {
    let a = ((src >> 24) * opacity + 127) / 255;
    let d = dst >> 24;
    if a == 0 {
        return if d == 0 { 0 } else { dst };
    }
    if a == 255 {
        return src;
    }
    if d == 255 {
        return over_opaque(src, dst, a);
    }
    let rest = (d * (255 - a) + 127) / 255;
    let total = a + rest;
    let mut output = total << 24;
    for shift in [0, 8, 16] {
        let n = ((src >> shift) & 255) * a + ((dst >> shift) & 255) * rest;
        output |= ((n + total / 2) / total) << shift;
    }
    output
}

#[inline]
fn opaque(row: &[u32]) -> bool {
    row.iter().fold(u32::MAX, |a, b| a & b) >> 24 == 255
}

fn fill(dst: &mut impl Pixels, stride: usize, area: Rect, color: u32) {
    let alpha = color >> 24;
    let mut row = vec![color; area.width()];
    for y in area.top..area.bottom {
        let offset = y * stride + area.left;
        if alpha != 255 {
            if !dst.read(offset, &mut row) {
                return;
            }
            if opaque(&row) {
                for pixel in &mut row {
                    *pixel = over_opaque(color, *pixel, alpha);
                }
            } else {
                for pixel in &mut row {
                    *pixel = over(color, *pixel, 255);
                }
            }
        }
        if !dst.write(offset, &row) {
            return;
        }
    }
}

struct Blit {
    source: Rect,
    bounds: [f64; 4],
    area: Rect,
    opacity: u32,
}

impl Blit {
    fn draw(&self, dst: &mut impl Pixels, width: usize, src: &impl Pixels, stride: usize) {
        let Self {
            source,
            area,
            bounds: [left, top, right, bottom],
            opacity,
        } = *self;
        let dx = source.width() as f64 / (right - left);
        let dy = source.height() as f64 / (bottom - top);
        let sample = |i: usize, base: usize, len: usize, origin: f64, step: f64| {
            ((base as f64 + (i as f64 + 0.5 - origin) * step).floor() as usize)
                .clamp(base, base + len - 1)
        };
        // Positive scales preserve order, so only fetch the visible portion.
        let x = |i| sample(i, source.left, source.width(), left, dx);
        let first = x(area.left);
        let last = x(area.right - 1);
        let mut input = vec![0; last - first + 1];
        let mut output = vec![0; area.width()];
        let columns: Vec<_> = (area.left..area.right).map(|i| x(i) - first).collect();
        let contiguous = columns.iter().copied().eq(0..area.width());
        let mut previous = None;
        let mut solid = false;
        for y in area.top..area.bottom {
            let from = sample(y, source.top, source.height(), top, dy);
            let to = y * width + area.left;
            if previous != Some(from) {
                if !src.read(from * stride + first, &mut input) {
                    return;
                }
                previous = Some(from);
                solid = opaque(&input);
            }
            if solid && opacity == 255 {
                if contiguous {
                    if !dst.write(to, &input) {
                        return;
                    }
                    continue;
                }
                for (out, &i) in output.iter_mut().zip(&columns) {
                    *out = input[i];
                }
            } else {
                if !dst.read(to, &mut output) {
                    return;
                }
                if solid && opaque(&output) {
                    for (out, &i) in output.iter_mut().zip(&columns) {
                        *out = over_opaque(input[i], *out, opacity);
                    }
                } else {
                    for (out, &i) in output.iter_mut().zip(&columns) {
                        *out = over(input[i], *out, opacity);
                    }
                }
            }
            if !dst.write(to, &output) {
                return;
            }
        }
    }
}
