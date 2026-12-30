// SPDX-License-Identifier: GPL-3.0-only
//! App-resident presentation for interactive Linux launches. All SDL
//! calls run on the window's original video thread.

mod raster;
mod sdl;

use sdl::{Api, Event, HIDDEN, Handle, MINIMIZED, api};
use shiraz_types::window::{Action, REPLY, REQUEST, Request};
use std::cell::RefCell;
use std::ffi::{c_char, c_int};
use std::fs::{File, OpenOptions};
use std::os::unix::fs::OpenOptionsExt;
use std::ptr;
use std::time::{Duration, Instant};

// Let the initial activity attach its content offscreen before sending
// onPause/onStop. Bound the wait for animations that never become idle.
#[derive(Default)]
struct Preparation {
    first: Option<Instant>,
    last: Option<Instant>,
}

impl Preparation {
    fn frame(&mut self, now: Instant) {
        self.first.get_or_insert(now);
        self.last = Some(now);
    }

    fn finished(&self, now: Instant) -> bool {
        let (Some(first), Some(last)) = (self.first, self.last) else {
            return false;
        };
        let duration = now.duration_since(first);
        duration >= Duration::from_secs(4)
            || (duration >= Duration::from_secs(1)
                && now.duration_since(last) >= Duration::from_millis(300))
    }
}

struct Window {
    id: u32,
    request: File,
    reply: File,
    current: Request,
    pending: bool,
    dispatching: bool,
    preparing: Option<Preparation>,
}

thread_local! {
    static WINDOW: RefCell<Option<Window>> = const { RefCell::new(None) };
}

impl Window {
    fn connect() -> Option<Self> {
        let open = |name: &str, write: bool| {
            OpenOptions::new()
                .read(!write)
                .write(write)
                .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
                .open(std::env::var_os(name)?)
                .ok()
        };
        let request = open(REQUEST, false)?;
        let reply = open(REPLY, true)?;
        let current = Request::read(&request).ok()?;
        Some(Self {
            id: 0,
            request,
            reply,
            // Handle a command that arrived during ART startup on the first
            // pump, including a stop requested before window creation.
            current: Request::first(if current.action == Action::Show {
                Action::Show
            } else {
                Action::Prepare
            }),
            pending: true,
            dispatching: false,
            preparing: (current.action == Action::Prepare).then(Preparation::default),
        })
    }

    fn acknowledge(&mut self) {
        if self.pending && self.current.write(&self.reply).is_ok() {
            self.pending = false;
        }
    }

    fn idle(&mut self, sdl: &Api) {
        self.dispatching = false;
        if self.pending
            && (self.current.action == Action::Hide
                || self.current.action == Action::Prepare && self.preparing.is_none())
        {
            self.acknowledge();
        }
        let Ok(next) = Request::read(&self.request) else {
            return;
        };
        if self.current == next {
            if self
                .preparing
                .as_ref()
                .is_some_and(|p| p.finished(Instant::now()))
            {
                self.pause(sdl);
            }
            return;
        }
        // SAFETY: resolve the ID on each use. Never retain a window pointer
        // after SDL may have destroyed or replaced it.
        unsafe {
            let window = (sdl.SDL_GetWindowFromID)(self.id);
            if window.is_null() {
                return;
            }
            match next.action {
                Action::Show => {
                    if (sdl.SDL_GetWindowFlags)(window) & MINIMIZED != 0 {
                        (sdl.SDL_RestoreWindow)(window);
                    }
                    (sdl.SDL_ShowWindow)(window);
                    (sdl.SDL_RaiseWindow)(window);
                    // A second open of an already visible window also needs
                    // a real presentation before the caller can return.
                    (sdl.SDL_PushEvent)(&mut Event::expose(self.id));
                }
                Action::Hide if self.preparing.is_some() => {
                    if !self.pause(sdl) {
                        return;
                    }
                }
                Action::Hide => (sdl.SDL_HideWindow)(window),
                Action::Stop => {
                    if (sdl.SDL_PushEvent)(&mut Event::quit()) != 1 {
                        return;
                    }
                }
                Action::Prepare => return,
            }
        }
        self.current = next;
        self.preparing = None;
        self.pending = true;
        self.dispatching = true;
        if next.action == Action::Stop {
            self.acknowledge();
        }
    }

    fn pause(&mut self, sdl: &Api) -> bool {
        // SAFETY: SDL copies the event into its queue before returning.
        if unsafe { (sdl.SDL_PushEvent)(&mut Event::hidden(self.id)) } != 1 {
            return false;
        }
        self.preparing = None;
        self.dispatching = true;
        true
    }

    fn presented(&mut self, sdl: &Api, renderer: Handle) {
        if !self.pending || self.dispatching {
            return;
        }
        // SAFETY: the presenter owns both handles on this thread. Ignore
        // callbacks for another renderer or after the window has closed.
        unsafe {
            let window = (sdl.SDL_GetWindowFromID)(self.id);
            if window.is_null() || (sdl.SDL_GetRenderer)(window) != renderer {
                return;
            }
            let hidden = (sdl.SDL_GetWindowFlags)(window) & (HIDDEN | MINIMIZED) != 0;
            if self.current.action == Action::Show && !hidden {
                self.acknowledge();
            } else if hidden && let Some(p) = &mut self.preparing {
                p.frame(Instant::now());
            }
        }
    }
}

// SDL may enter a resize callback during an operation. The outer event
// loop owns that operation and acknowledges it after the callback returns.
fn with_window(f: impl FnOnce(&mut Window)) {
    WINDOW.with(|slot| {
        if let Ok(mut state) = slot.try_borrow_mut()
            && let Some(window) = state.as_mut()
        {
            f(window);
        }
    });
}

#[unsafe(no_mangle)]
unsafe extern "C" fn SDL_CreateWindow(
    title: *const c_char,
    x: c_int,
    y: c_int,
    w: c_int,
    h: c_int,
    mut flags: u32,
) -> Handle {
    let Some(sdl) = api() else {
        return ptr::null_mut();
    };
    let mut state = Window::connect();
    if let Some(window) = &state
        && window.current.action != Action::Show
    {
        flags |= HIDDEN;
    }
    // SAFETY: forward the original presenter's arguments to SDL2.
    let pointer = unsafe { (sdl.SDL_CreateWindow)(title, x, y, w, h, flags) };
    if !pointer.is_null()
        && let Some(window) = &mut state
    {
        // SAFETY: successful SDL_CreateWindow returned a live window.
        window.id = unsafe { (sdl.SDL_GetWindowID)(pointer) };
        WINDOW.with(|slot| slot.replace(state));
    }
    pointer
}

// During initial offscreen rendering, defer the presenter's hidden
// notification. Keep the actual SDL window unmapped and never grant focus.
#[unsafe(no_mangle)]
unsafe extern "C" fn SDL_GetWindowFlags(pointer: Handle) -> u32 {
    let Some(sdl) = api() else { return HIDDEN };
    // SAFETY: use the presenter's live window only for this call.
    let mut flags = unsafe { (sdl.SDL_GetWindowFlags)(pointer) };
    if flags & HIDDEN != 0 {
        with_window(|window| {
            if window.preparing.is_some()
                && unsafe { (sdl.SDL_GetWindowFromID)(window.id) } == pointer
            {
                flags &= !HIDDEN;
            }
        });
    }
    flags
}

#[unsafe(no_mangle)]
unsafe extern "C" fn SDL_PollEvent(event: Handle) -> c_int {
    let Some(sdl) = api() else { return 0 };
    // SAFETY: pass the event buffer through unchanged, including NULL.
    let result = unsafe { (sdl.SDL_PollEvent)(event) };
    if result == 0 && !event.is_null() {
        // SDL ends each batch with a sentinel. Enqueuing a show before
        // consuming that sentinel can present the previous, hidden frame
        // before ActivityRunner has received onWindowVisibility(true).
        let mut pump = false;
        with_window(|window| {
            window.idle(sdl);
            pump = window.dispatching;
        });
        if pump {
            // SAFETY: same writable buffer, now for the new batch.
            return unsafe { (sdl.SDL_PollEvent)(event) };
        }
    }
    result
}

#[unsafe(no_mangle)]
unsafe extern "C" fn SDL_RenderPresent(renderer: Handle) {
    if let Some(sdl) = api() {
        // SAFETY: pass the live renderer through to SDL before reporting.
        unsafe { (sdl.SDL_RenderPresent)(renderer) };
        with_window(|window| window.presented(sdl, renderer));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preparation_requires_a_frame_and_waits_for_content_but_bounds_animations() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut p = Preparation::default();
        assert!(!p.finished(at(5000)));
        p.frame(start);
        assert!(!p.finished(at(999)));
        p.frame(at(950));
        assert!(!p.finished(at(1000)));
        assert!(p.finished(at(1250)));
        p.frame(at(3999));
        assert!(p.finished(at(4000)));
    }
}
