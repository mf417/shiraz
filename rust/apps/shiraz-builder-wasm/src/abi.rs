// SPDX-License-Identifier: GPL-3.0-only
//! A browser instance serves one synchronous request at a time. Rust owns
//! the buffers and never dereferences an address supplied by JavaScript.
//! The client obtains fresh views after every call that may grow memory.

use std::cell::RefCell;

const LIMITS: [usize; 3] = [4096, shiraz_pkg::MAX_BASE_BYTES, shiraz_pkg::MAX_APK_BYTES];

#[derive(Default)]
struct Buffers {
    inputs: [Vec<u8>; 3],
    reply: Vec<u8>,
    output: Vec<u8>,
}

thread_local! {
    static BUFFERS: RefCell<Buffers> = RefCell::default();
}

// SAFETY: All ABI exports have a distinct shiraz_ prefix and use only
// WebAssembly integer parameters and offsets into this module's own memory.
#[unsafe(no_mangle)]
pub extern "C" fn shiraz_reserve(slot: usize, len: usize) -> usize {
    if !matches!(LIMITS.get(slot), Some(limit) if len <= *limit) {
        return 0;
    }
    BUFFERS.with_borrow_mut(|buffers| {
        let input = &mut buffers.inputs[slot];
        input.clear();
        if input.try_reserve_exact(len).is_err() {
            return 0;
        }
        input.resize(len, 0);
        input.as_mut_ptr() as usize
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn shiraz_build() {
    BUFFERS.with_borrow_mut(|buffers| {
        let [request, base, apk] = std::mem::take(&mut buffers.inputs);
        let (reply, output) = super::assemble(&request, &base, &apk)
            .unwrap_or_else(|err| (serde_json::json!({"error": err.to_string()}), Vec::new()));
        buffers.reply = reply.to_string().into_bytes();
        buffers.output = output;
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn shiraz_result(binary: bool) -> usize {
    BUFFERS.with_borrow(|b| {
        let bytes = if binary { &b.output } else { &b.reply };
        bytes.as_ptr() as usize
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn shiraz_size(binary: bool) -> usize {
    BUFFERS.with_borrow(|b| {
        if binary {
            b.output.len()
        } else {
            b.reply.len()
        }
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn shiraz_reset() {
    BUFFERS.set(Buffers::default());
}
