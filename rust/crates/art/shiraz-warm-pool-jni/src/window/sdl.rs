// SPDX-License-Identifier: GPL-3.0-only
//! The JNI presenter loads SDL2 locally at runtime. Resolve its existing
//! instance without linking the warm pool or the CLI against SDL.

use std::ffi::{c_char, c_int, c_void};
use std::sync::OnceLock;

pub(super) type Handle = *mut c_void;

pub(super) const HIDDEN: u32 = 0x08;
pub(super) const MINIMIZED: u32 = 0x40;

// SDL2's public 56-byte SDL_Event union for 32/64-bit Linux. The only
// active members we construct are SDL_WindowEvent and SDL_QuitEvent.
#[repr(C, align(8))]
pub(super) struct Event {
    kind: u32,
    timestamp: u32,
    window_id: u32,
    event: u8,
    padding: [u8; 43],
}

impl Event {
    pub(super) fn expose(window_id: u32) -> Self {
        Self::window(window_id, 3)
    }

    pub(super) fn hidden(window_id: u32) -> Self {
        Self::window(window_id, 2)
    }

    fn window(window_id: u32, event: u8) -> Self {
        Self {
            kind: 0x200,
            timestamp: 0,
            window_id,
            event,
            padding: [0; 43],
        }
    }

    pub(super) fn quit() -> Self {
        Self {
            kind: 0x100,
            timestamp: 0,
            window_id: 0,
            event: 0,
            padding: [0; 43],
        }
    }
}

macro_rules! api {
    ($($name:ident: $signature:ty),+ $(,)?) => {
        #[allow(non_snake_case)]
        pub(super) struct Api {
            $(pub(super) $name: $signature,)+
        }

        fn resolve() -> Option<Api> {
            // SAFETY: RTLD_NOLOAD only references the library that the
            // presenter already loaded. Keep the handle for the process
            // lifetime, matching the lifetime of the function pointers.
            let library = unsafe {
                libc::dlopen(c"libSDL2-2.0.so.0".as_ptr(), libc::RTLD_NOLOAD | libc::RTLD_LAZY)
            };
            if library.is_null() {
                return None;
            }
            Some(Api {
                $($name: {
                    // SAFETY: these names and C signatures are from the
                    // stable SDL2 video, event and renderer interfaces.
                    let symbol = unsafe {
                        libc::dlsym(library, concat!(stringify!($name), "\0").as_ptr().cast())
                    };
                    if symbol.is_null() {
                        return None;
                    }
                    unsafe { std::mem::transmute::<Handle, $signature>(symbol) }
                },)+
            })
        }
    };
}

api! {
    SDL_CreateWindow: unsafe extern "C" fn(*const c_char, c_int, c_int, c_int, c_int, u32) -> Handle,
    SDL_GetWindowID: unsafe extern "C" fn(Handle) -> u32,
    SDL_GetWindowFromID: unsafe extern "C" fn(u32) -> Handle,
    SDL_GetWindowFlags: unsafe extern "C" fn(Handle) -> u32,
    SDL_ShowWindow: unsafe extern "C" fn(Handle),
    SDL_RaiseWindow: unsafe extern "C" fn(Handle),
    SDL_RestoreWindow: unsafe extern "C" fn(Handle),
    SDL_HideWindow: unsafe extern "C" fn(Handle),
    SDL_GetRenderer: unsafe extern "C" fn(Handle) -> Handle,
    SDL_RenderPresent: unsafe extern "C" fn(Handle),
    SDL_PollEvent: unsafe extern "C" fn(Handle) -> c_int,
    SDL_PushEvent: unsafe extern "C" fn(*mut Event) -> c_int,
}

pub(super) fn api() -> Option<&'static Api> {
    static API: OnceLock<Option<Api>> = OnceLock::new();
    API.get_or_init(resolve).as_ref()
}
