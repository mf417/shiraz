// SPDX-License-Identifier: GPL-3.0-only
//! A full-width horizontal slide in front of a scaled, dimmed page.
//! Fuse the clear, clamped backdrop and translated surface into a single
//! scanline write. Most rows need only the exposed part of the background.

use super::{Pixels, Size, opaque, over_opaque};
use std::ops::Range;

struct Axis {
    origin: f64,
    step: f64,
    len: usize,
}

impl Axis {
    fn new(len: usize, scale: f32, origin: f32) -> Option<Self> {
        // Canvas maps the two rectangle edges in float, then uses double
        // precision when choosing nearest-neighbor pixels.
        let end = (len as f32 * scale + origin) as f64;
        let origin = origin as f64;
        if !origin.is_finite() || !end.is_finite() || end <= origin {
            return None;
        }
        Some(Self {
            origin,
            step: len as f64 / (end - origin),
            len,
        })
    }

    fn sample(&self, x: usize) -> usize {
        (((x as f64 + 0.5 - self.origin) * self.step).floor() as usize).min(self.len - 1)
    }
}

pub(super) struct Pages {
    size: Size,
    front: Range<usize>,
    source_x: usize,
    columns: Vec<usize>,
    y: Axis,
    alpha: u32,
}

impl Pages {
    pub(super) fn new(
        size: Size,
        background: [f32; 9],
        foreground: [f32; 9],
        fade: f32,
        opacity: f32,
    ) -> Option<Self> {
        // Refuse rotations, skew, perspective, vertical movement, foreground
        // fades and extreme pivots. Other draws retain Canvas semantics.
        let [sx, 0., tx, 0., sy, ty, 0., 0., 1.] = background else {
            return None;
        };
        let [1., 0., shift, 0., 1., 0., 0., 0., 1.] = foreground else {
            return None;
        };
        if !(0.5..=2.).contains(&sx)
            || !(0.5..=2.).contains(&sy)
            || tx.abs() > (size.w as f32 * sx).min(size.w as f32 * (2. * sx - 1.))
            || ty.abs() > (size.h as f32 * sy).min(size.h as f32 * (2. * sy - 1.))
            || shift.abs() > size.w as f32
            || !(0.0..=1.0).contains(&fade)
            || opacity != 1.
        {
            return None;
        }
        let x = Axis::new(size.w, sx, tx)?;
        let y = Axis::new(size.h, sy, ty)?;
        let slide = Axis::new(size.w, 1., shift)?;
        let edge = |n: f32| ((n as f64 - 0.5).ceil() as usize).min(size.w);
        let front = edge(shift)..edge(shift + size.w as f32);
        let source_x = slide.sample(front.start);
        // Only a prefix or suffix can be covered. At a floating point
        // rounding boundary even a unit-scale blit may skip a texel.
        if (front.start > 0 && front.end != size.w)
            || (!front.is_empty() && slide.sample(front.end - 1) + 1 != source_x + front.len())
        {
            return None;
        }
        Some(Self {
            size,
            front,
            source_x,
            columns: (0..size.w).map(|i| x.sample(i)).collect(),
            y,
            alpha: (fade * 255.).round() as u32,
        })
    }

    pub(super) fn draw(&self, dst: &mut impl Pixels, back: &impl Pixels, front: &impl Pixels) {
        let w = self.size.w;
        let span = self.front.clone();
        let exposed = if span.start == 0 {
            span.end..w
        } else {
            0..span.start
        };
        let mut row = vec![0; w];
        let mut input = vec![0; w];
        let mut previous = None;
        for y in 0..self.size.h {
            let at = y * w;
            if !span.is_empty() && !front.read(at + self.source_x, &mut row[span.clone()]) {
                return;
            }
            // Per-row opacity matters for translucent activities and cutouts.
            let solid = opaque(&row[span.clone()]);
            let visible = if solid { exposed.clone() } else { 0..w };
            if !visible.is_empty() {
                let left = self.columns[visible.start];
                let right = self.columns[visible.end - 1] + 1;
                let source = self.y.sample(y) * w + left;
                if previous != Some((source, right)) {
                    if !back.read(source, &mut input[left..right]) {
                        return;
                    }
                    // Perform the blend on a contiguous span so the compiler
                    // can vectorize it, then sample. Clamped pixels all share
                    // the same shaded source, including repeated edge rows.
                    for pixel in &mut input[left..right] {
                        let alpha = ((*pixel >> 24) * self.alpha + 127) / 255;
                        *pixel = over_opaque(*pixel, 0xff000000, alpha);
                    }
                    previous = Some((source, right));
                }
                if solid {
                    for (dst, &col) in row[visible.clone()].iter_mut().zip(&self.columns[visible]) {
                        *dst = input[col];
                    }
                } else {
                    for (x, pixel) in row.iter_mut().enumerate() {
                        let bg = input[self.columns[x]];
                        *pixel = if span.contains(&x) {
                            over_opaque(*pixel, bg, *pixel >> 24)
                        } else {
                            bg
                        };
                    }
                }
            }
            if !dst.write(at, &row) {
                return;
            }
        }
    }
}
