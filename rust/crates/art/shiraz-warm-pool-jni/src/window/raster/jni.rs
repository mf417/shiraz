// SPDX-License-Identifier: GPL-3.0-only
//! Optional entry points for the Rust-managed window. Missing capabilities
//! or unsupported draws return false for the original Canvas implementation.
//! A pending JVM exception is propagated to the caller without drawing twice.

use super::{Blit, Pixels, Rect, Size, fill};
use crate::jni_abi::{
    ExceptionCheckFn, GetIntArrayRegionFn, JBoolean, JClass, JNI_FALSE, JNI_TRUE, JObject,
    JniEnvRaw, SetIntArrayRegionFn,
};

struct Array {
    env: *mut JniEnvRaw,
    object: JObject,
    read: GetIntArrayRegionFn,
    write: SetIntArrayRegionFn,
    pending: ExceptionCheckFn,
}

impl Array {
    /// # Safety
    /// The environment and int[] local reference must remain valid on this
    /// thread for the enclosing JNI call. Never move an Array out of that call.
    unsafe fn new(env: *mut JniEnvRaw, object: JObject, size: Size) -> Option<Self> {
        if object.is_null() {
            return None;
        }
        // SAFETY: the JVM supplies the JNI function table for this thread.
        let table = unsafe { env.as_ref()?.functions.as_ref()? };
        let length = table.get_array_length?;
        let pending = table.exception_check?;
        // SAFETY: object is a nonnull int[] argument from the typed DEX method.
        if unsafe { length(env, object) } as usize != size.w * size.h
            || unsafe { pending(env) } != JNI_FALSE
        {
            return None;
        }
        Some(Self {
            env,
            object,
            read: table.get_int_array_region?,
            write: table.set_int_array_region?,
            pending,
        })
    }
}

impl Pixels for Array {
    fn read(&self, offset: usize, row: &mut [u32]) -> bool {
        // SAFETY: checked bitmap dimensions bound offsets to 32M. The region
        // is exactly row.len() writable jint values, never a borrowed JVM slice.
        unsafe {
            (self.read)(
                self.env,
                self.object,
                offset as i32,
                row.len() as i32,
                row.as_mut_ptr().cast(),
            );
            (self.pending)(self.env) == JNI_FALSE
        }
    }

    fn write(&mut self, offset: usize, row: &[u32]) -> bool {
        // SAFETY: same bounds as read, with a live immutable source for JNI.
        unsafe {
            (self.write)(
                self.env,
                self.object,
                offset as i32,
                row.len() as i32,
                row.as_ptr().cast(),
            );
            (self.pending)(self.env) == JNI_FALSE
        }
    }
}

#[unsafe(no_mangle)]
extern "C" fn Java_shiraz_runtime_NativeBitmap_windowRasterV1(
    _: *mut JniEnvRaw,
    _: JClass,
) -> JBoolean {
    JNI_TRUE
}

/// # Safety
/// Called only via ART with the NativeBitmap.windowFill signature.
#[unsafe(no_mangle)]
unsafe extern "C" fn Java_shiraz_runtime_NativeBitmap_windowFill(
    env: *mut JniEnvRaw,
    _: JClass,
    dst: JObject,
    width: i32,
    height: i32,
    left: f64,
    top: f64,
    right: f64,
    bottom: f64,
    color: i32,
    aa: JBoolean,
    cl: i32,
    ct: i32,
    cr: i32,
    cb: i32,
) -> JBoolean {
    let Some(size) = Size::new(width, height) else {
        return JNI_FALSE;
    };
    let Some(clip) = Rect::within([cl, ct, cr, cb], size) else {
        return JNI_FALSE;
    };
    let bounds = [left, top, right, bottom];
    if !bounds
        .iter()
        .all(|n| n.is_finite() && (aa == JNI_FALSE || n.fract() == 0.))
    {
        return JNI_FALSE;
    }
    let Some(area) = clip.clip(bounds) else {
        return JNI_FALSE;
    };
    // Small fills and opaque clears are already inexpensive in Canvas.
    if color as u32 >> 24 == 255 || area.width() * area.height() < 4096 {
        return JNI_FALSE;
    }
    // SAFETY: the DEX signature supplies an int[] and we only use it here.
    let Some(mut out) = (unsafe { Array::new(env, dst, size) }) else {
        return JNI_FALSE;
    };
    fill(&mut out, size.w, area, color as u32);
    JNI_TRUE
}

/// # Safety
/// Called only via ART with the NativeBitmap.windowDraw signature.
#[unsafe(no_mangle)]
unsafe extern "C" fn Java_shiraz_runtime_NativeBitmap_windowDraw(
    env: *mut JniEnvRaw,
    _: JClass,
    dst: JObject,
    width: i32,
    height: i32,
    src: JObject,
    sw: i32,
    sh: i32,
    l: i32,
    t: i32,
    r: i32,
    b: i32,
    dl: f32,
    dt: f32,
    dr: f32,
    db: f32,
    filter: JBoolean,
    opacity: i32,
    cl: i32,
    ct: i32,
    cr: i32,
    cb: i32,
    _tint: i32,
    mode: i32,
    matrix: JObject,
) -> JBoolean {
    if filter != JNI_FALSE || mode != -1 || !matrix.is_null() || !(1..=255).contains(&opacity) {
        return JNI_FALSE;
    }
    let (Some(size), Some(input)) = (Size::new(width, height), Size::new(sw, sh)) else {
        return JNI_FALSE;
    };
    let (Some(source), Some(clip)) = (
        Rect::within([l, t, r, b], input),
        Rect::within([cl, ct, cr, cb], size),
    ) else {
        return JNI_FALSE;
    };
    let bounds = [dl, dt, dr, db].map(f64::from);
    if !bounds.iter().all(|n| n.is_finite()) || dl >= dr || dt >= db {
        return JNI_FALSE;
    }
    let Some(area) = clip.clip(bounds) else {
        return JNI_FALSE;
    };
    if area.width() * area.height() < 4096 {
        return JNI_FALSE;
    }
    // SAFETY: the JVM owns the environment and both local int[] references
    // until this synchronous call returns. Aliased draws need a snapshot.
    let (mut out, pixels) = unsafe {
        let Some(out) = Array::new(env, dst, size) else {
            return JNI_FALSE;
        };
        let Some(pixels) = Array::new(env, src, input) else {
            return JNI_FALSE;
        };
        let Some(same) = (*(*env).functions).is_same_object else {
            return JNI_FALSE;
        };
        if same(env, dst, src) != JNI_FALSE {
            return JNI_FALSE;
        }
        (out, pixels)
    };
    Blit {
        source,
        bounds,
        area,
        opacity: opacity as u32,
    }
    .draw(&mut out, size.w, &pixels, input.w);
    JNI_TRUE
}

/// # Safety
/// Called only via ART with three int[] buffers and two float[9] matrices.
#[unsafe(no_mangle)]
unsafe extern "C" fn Java_shiraz_runtime_NativeBitmap_windowPages(
    env: *mut JniEnvRaw,
    _: JClass,
    dst: JObject,
    back: JObject,
    front: JObject,
    width: i32,
    height: i32,
    background: JObject,
    foreground: JObject,
    fade: f32,
    opacity: f32,
) -> JBoolean {
    let Some(size) = Size::new(width, height) else {
        return JNI_FALSE;
    };
    // SAFETY: all references are local array arguments from this JNI call.
    let (mut output, lower, upper) = unsafe {
        let Some(output) = Array::new(env, dst, size) else {
            return JNI_FALSE;
        };
        let Some(lower) = Array::new(env, back, size) else {
            return JNI_FALSE;
        };
        let Some(upper) = Array::new(env, front, size) else {
            return JNI_FALSE;
        };
        let Some(same) = (*(*env).functions).is_same_object else {
            return JNI_FALSE;
        };
        if same(env, dst, back) != JNI_FALSE || same(env, dst, front) != JNI_FALSE {
            return JNI_FALSE;
        }
        (output, lower, upper)
    };
    let matrix = |array: JObject| -> Option<[f32; 9]> {
        // SAFETY: Array::new validated the JNI environment. Only read an
        // exact float[9] from the typed method, before starting any writes.
        unsafe {
            let table = &*(*env).functions;
            if array.is_null() || table.get_array_length?(env, array) != 9 {
                return None;
            }
            let mut values = [0.; 9];
            table.get_float_array_region?(env, array, 0, 9, values.as_mut_ptr());
            ((output.pending)(env) == JNI_FALSE).then_some(values)
        }
    };
    let Some(bg) = matrix(background) else {
        return JNI_FALSE;
    };
    let Some(fg) = matrix(foreground) else {
        return JNI_FALSE;
    };
    let Some(pages) = super::pages::Pages::new(size, bg, fg, fade, opacity) else {
        return JNI_FALSE;
    };
    pages.draw(&mut output, &lower, &upper);
    JNI_TRUE
}
