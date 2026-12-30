// SPDX-License-Identifier: GPL-3.0-only
use super::*;

impl Pixels for Vec<u32> {
    fn read(&self, offset: usize, row: &mut [u32]) -> bool {
        row.copy_from_slice(&self[offset..offset + row.len()]);
        true
    }
    fn write(&mut self, offset: usize, row: &[u32]) -> bool {
        self[offset..offset + row.len()].copy_from_slice(row);
        true
    }
}

// Straight-alpha reference, with independent channels and variable divisor.
fn reference(src: u32, dst: u32, opacity: u32) -> u32 {
    let a = ((src >> 24) * opacity + 127) / 255;
    let d = ((dst >> 24) * (255 - a) + 127) / 255;
    let sum = a + d;
    if sum == 0 {
        return 0;
    }
    [0, 8, 16].into_iter().fold(sum << 24, |bits, k| {
        let c = ((src >> k) & 255) * a + ((dst >> k) & 255) * d;
        bits | (((c + sum / 2) / sum) << k)
    })
}

#[test]
fn channel_rounding_and_partial_coverage() {
    for alpha in 0..=255 {
        for c in 0..=255 {
            let color = 0xff000000 | (c << 16) | ((255 - c) << 8) | (c ^ 193);
            for dst in [0xff000000, 0xffffffff, 0xff1987ca] {
                assert_eq!(over_opaque(color, dst, alpha), reference(color, dst, alpha));
            }
        }
        for color in [0, 0xdeadbe, 0x40102030, 0xfefeff00, 0xffffffff] {
            for dst in [0x00ffffff, 0x01000000, 0x7f142336, 0xfeaa88ff, 0xffffed07] {
                assert_eq!(over(color, dst, alpha), reference(color, dst, alpha));
            }
        }
    }
}

#[test]
fn clipped_menu_scrim_preserves_content_outside_the_rectangle() {
    let size = Size::new(31, 13).unwrap();
    let clip = Rect::within([3, 5, 21, 13], size).unwrap();
    let rect = clip.clip([-0.5, -1., 18.5, 12.51]).unwrap();
    for background in [0xff7f3c1b, 0x804040ff, 0x00172234] {
        let mut pixels = vec![background; 31 * 13];
        fill(&mut pixels, 31, rect, 0x913a5200);
        for (i, pixel) in pixels.into_iter().enumerate() {
            let covered = (3..18).contains(&(i % 31)) && i / 31 >= 5;
            assert_eq!(
                pixel,
                if covered {
                    reference(0x913a5200, background, 255)
                } else {
                    background
                }
            );
        }
    }
}

#[test]
fn page_scaling_translation_and_clipped_edges_match_center_sampling() {
    for bounds in [
        [-2., 1., 7., 6.],
        [3.25, -0.5, 16.75, 4.5],
        [1., 2., 6., 5.],
        [0.2, 0.3, 1.8, 1.4],
    ] {
        for opacity in [255, 173] {
            for mask in [0xff000000, 0] {
                let src: Vec<u32> = (0u32..70)
                    .map(|i| i.wrapping_mul(0x8531f99d) | mask)
                    .collect();
                let mut dst = vec![0xffa4cd32; 120];
                dst[6] = 0x0111f2c0;
                let original = dst.clone();
                let source = Rect::within([2, 2, 7, 5], Size::new(10, 7).unwrap()).unwrap();
                let clip = Rect::within([1, 0, 10, 9], Size::new(12, 10).unwrap()).unwrap();
                let area = clip.clip(bounds).unwrap();
                Blit {
                    source,
                    bounds,
                    area,
                    opacity,
                }
                .draw(&mut dst, 12, &src, 10);
                let [l, t, r, b] = bounds;
                for (i, pixel) in dst.into_iter().enumerate() {
                    let x = (i % 12) as f64 + 0.5;
                    let y = (i / 12) as f64 + 0.5;
                    let mut expect = original[i];
                    if (1.0..10.0).contains(&x)
                        && y < 9.0
                        && (l..r).contains(&x)
                        && (t..b).contains(&y)
                    {
                        let sx = ((x - l) * 5.0 / (r - l)) as usize + 2;
                        let sy = ((y - t) * 3.0 / (b - t)) as usize + 2;
                        expect = reference(src[sy * 10 + sx], expect, opacity);
                    }
                    assert_eq!(pixel, expect, "bounds={bounds:?} at {i}");
                }
            }
        }
    }
}

#[test]
fn invalid_or_empty_geometry_never_produces_a_region() {
    for size in [(0, 1), (8192, 8192), (i32::MAX, 1), (-1, 15)] {
        assert!(Size::new(size.0, size.1).is_none());
    }
    let size = Size::new(8192, 4096).unwrap();
    for a in [
        [0, 0, 0, 1],
        [0, 2, 3, 1],
        [-1, 0, 1, 1],
        [0, 0, 8193, 1],
        [0, 0, 1, 4097],
    ] {
        assert!(Rect::within(a, size).is_none());
    }
    let clip = Rect::within([0, 2, 4819, 4096], size).unwrap();
    assert!(clip.clip([0., 0., 1., 2.]).is_none());
    assert!(clip.clip([4819., 0., 5000., 4096.]).is_none());
}

fn matrix(sx: f32, sy: f32, x: f32, y: f32) -> [f32; 9] {
    [sx, 0., x, 0., sy, y, 0., 0., 1.]
}

#[test]
fn one_pass_slide_matches_two_layers_with_clamped_edges_and_transparent_rows() {
    // Include a half-pixel origin, both directions, odd dimensions and
    // transitions between solid and translucent spans on repeated rows.
    let size = Size::new(37, 23).unwrap();
    let w = size.w;
    let h = size.h;
    let src: Vec<_> = (0..w * h)
        .map(|i| (i as u32).wrapping_mul(0x9ab958c3))
        .collect();
    let front: Vec<_> = src
        .iter()
        .enumerate()
        .map(|(i, c)| {
            if (i / w).is_multiple_of(2) {
                c | 0xff000000
            } else {
                *c
            }
        })
        .collect();
    for shift in [-37., -31.5, -11.25, 0., 12.5, 35., 37.] {
        for fade in [0., 0.6, 1.] {
            let pages = pages::Pages::new(
                size,
                matrix(0.75, 0.875, 4.625, 1.4375),
                matrix(1., 1., shift, 0.),
                fade,
                1.,
            )
            .unwrap();
            let mut out = vec![0x778899aa; w * h];
            pages.draw(&mut out, &src, &front);
            for (i, pixel) in out.into_iter().enumerate() {
                let x = (i % w) as f64 + 0.5;
                let y = (i / w) as f64 + 0.5;
                let sx = (((x - 4.625) / 0.75).floor() as usize).min(w - 1);
                let sy = (((y - 1.4375) / 0.875).floor() as usize).min(h - 1);
                let bg = reference(src[sy * w + sx], 0xff000000, (fade * 255.).round() as u32);
                let tx = x - shift as f64;
                let expected = if (0.0..w as f64).contains(&tx) {
                    reference(front[i / w * w + tx as usize], bg, 255)
                } else {
                    bg
                };
                assert_eq!(pixel, expected, "shift={shift}, fade={fade}, index={i}");
            }
        }
    }
}

#[test]
fn complex_or_invalid_pages_stay_on_canvas() {
    let size = Size::new(200, 100).unwrap();
    let identity = matrix(1., 1., 0., 0.);
    let valid = |a, b, fade, opacity| pages::Pages::new(size, a, b, fade, opacity).is_some();
    for v in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1., 3.] {
        assert!(!valid(matrix(v, 1., 0., 0.), identity, 1., 1.));
        assert!(!valid(identity, identity, v, 1.));
    }
    for i in [1, 3, 6, 7, 8] {
        let mut matrix = identity;
        matrix[i] = 0.1;
        assert!(!valid(matrix, identity, 1., 1.));
        assert!(!valid(identity, matrix, 1., 1.));
    }
    assert!(!valid(identity, identity, 0.8, 0.8));
    assert!(!valid(identity, matrix(1., 1., 0., 1.), 1., 1.));
    assert!(!valid(identity, matrix(1., 1., 201., 0.), 1., 1.));
}

#[test]
fn array_function_slots_match_the_jni_abi() {
    use crate::jni_abi::JniNativeInterface;
    use std::mem::{offset_of, size_of};
    let slot = size_of::<*const std::ffi::c_void>();
    assert_eq!(offset_of!(JniNativeInterface, is_same_object), 24 * slot);
    assert_eq!(offset_of!(JniNativeInterface, get_array_length), 171 * slot);
    assert_eq!(
        offset_of!(JniNativeInterface, get_int_array_region),
        203 * slot
    );
    assert_eq!(
        offset_of!(JniNativeInterface, get_float_array_region),
        205 * slot
    );
    assert_eq!(
        offset_of!(JniNativeInterface, set_int_array_region),
        211 * slot
    );
    assert_eq!(offset_of!(JniNativeInterface, exception_check), 228 * slot);
}
