// SPDX-License-Identifier: GPL-3.0-only
//! Standalone ART uses implicit exceptions in compiled methods. Keep ART's
//! signal chain ahead of native handlers, including the ARM64 translator.

use libc::{c_int, c_void};

// Only the x86-64 host runs the Digitalis translator. Native ARM64
// launches need the local memory probe but have no extra signal owner.
#[cfg(all(target_arch = "x86_64", not(test)))]
mod signals {
    use super::*;
    use std::sync::atomic::{AtomicPtr, Ordering};

    type Action =
        unsafe extern "C" fn(c_int, *const libc::sigaction, *mut libc::sigaction) -> c_int;
    static CHAIN: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
    static HANDLER: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());

    unsafe extern "C" {
        fn __sigaction(sig: c_int, act: *const libc::sigaction, old: *mut libc::sigaction)
        -> c_int;
    }

    // Resolve only the host's preloaded chain, before the VM loads any
    // APK code. Never enter the dynamic linker from a signal handler.
    #[used]
    #[unsafe(link_section = ".init_array")]
    static INIT: extern "C" fn() = {
        extern "C" fn initialize() {
            // SAFETY: dalvikvm exports these two symbols for its lifetime.
            let symbol = unsafe { libc::dlsym(libc::RTLD_DEFAULT, c"sigchain_sigaction".as_ptr()) };
            let handler = unsafe {
                libc::dlsym(
                    libc::RTLD_DEFAULT,
                    c"_ZN3art11SignalChain7HandlerEiP9siginfo_tPv".as_ptr(),
                )
            };
            HANDLER.store(handler, Ordering::Release);
            CHAIN.store(symbol, Ordering::Release);
        }
        initialize
    };

    #[unsafe(no_mangle)]
    unsafe extern "C" fn sigaction(
        sig: c_int,
        act: *const libc::sigaction,
        old: *mut libc::sigaction,
    ) -> c_int {
        let chain = CHAIN.load(Ordering::Acquire);
        let handler = HANDLER.load(Ordering::Acquire);
        // ART's own register and EnsureFrontOfChain operations must see
        // the kernel handler. Only chain changes after ART has claimed it.
        // libc may initialize only the kernel-sized portion of the mask.
        // The caller supplies a readable action whenever act is non-null.
        let mut current = std::mem::MaybeUninit::zeroed();
        if sig == libc::SIGSEGV
            && !act.is_null()
            && !chain.is_null()
            && !handler.is_null()
            && unsafe { (*act).sa_sigaction } != handler as usize
            && unsafe { __sigaction(sig, std::ptr::null(), current.as_mut_ptr()) } == 0
            && unsafe { current.assume_init() }.sa_sigaction == handler as usize
        {
            // SAFETY: ART's sigchain_sigaction uses the libc sigaction ABI.
            let install = unsafe { std::mem::transmute::<*mut c_void, Action>(chain) };
            return unsafe { install(sig, act, old) };
        }
        // SAFETY: glibc's public __sigaction alias does not reenter this shim.
        unsafe { __sigaction(sig, act, old) }
    }
}

/// ART probes a potentially invalid local class pointer when handling an
/// implicit Java null check. Its usual process_vm_readv is forbidden in
/// the private root. A nonblocking pipe lets the kernel validate both local
/// pointers, without another process, an open /proc, or a nested fault.
#[unsafe(export_name = "_ZN3art8SafeCopyEPvPKvm")]
unsafe extern "C" fn safe_copy(dst: *mut c_void, src: *const c_void, len: usize) -> isize {
    if len == 0 || len > 64 * 4096 || dst.is_null() || src.is_null() {
        return 0;
    }
    // SAFETY: only async-signal-safe syscalls. No untrusted address is
    // dereferenced in user space. Both descriptors are local to this call.
    unsafe {
        let errno = libc::__errno_location();
        let saved = *errno;
        let mut fds: [c_int; 2] = [-1; 2];
        let mut done = 0;
        if libc::pipe2(fds.as_mut_ptr(), libc::O_NONBLOCK | libc::O_CLOEXEC) == 0 {
            while done < len {
                let source = src.wrapping_byte_add(done);
                let chunk = (len - done).min(4096 - (source as usize & 4095));
                let n = libc::write(fds[1], source, chunk);
                if n <= 0 {
                    break;
                }
                let got = libc::read(fds[0], dst.wrapping_byte_add(done), n as usize);
                if got <= 0 {
                    break;
                }
                done += got as usize;
                if got != n {
                    break;
                }
            }
            libc::close(fds[0]);
            libc::close(fds[1]);
        }
        *errno = saved;
        done as isize
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_probe_respects_page_faults_and_preserves_errno() {
        // SAFETY: this test owns both pages, protects the second from all
        // access, then passes addresses to the kernel-copy helper only.
        unsafe {
            let page = libc::sysconf(libc::_SC_PAGESIZE) as usize;
            let source = libc::mmap(
                std::ptr::null_mut(),
                2 * page,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
                -1,
                0,
            );
            assert_ne!(source, libc::MAP_FAILED);
            let guard = source.byte_add(page);
            assert_eq!(libc::mprotect(guard, page, libc::PROT_NONE), 0);
            source.cast::<u8>().write_bytes(0x5a, page);
            let mut out = [0u8; 8];
            let dst = out.as_mut_ptr().cast();
            let errno = libc::__errno_location();
            *errno = libc::ENOENT;
            assert_eq!(safe_copy(dst, guard.byte_sub(4), 8), 4);
            assert_eq!(out, [0x5a, 0x5a, 0x5a, 0x5a, 0, 0, 0, 0]);
            assert_eq!(safe_copy(dst, guard, 4), 0);
            assert_eq!(safe_copy(guard, source, 4), 0);
            assert_eq!(safe_copy(dst, std::ptr::null(), 4), 0);
            assert_eq!(*errno, libc::ENOENT);
            assert_eq!(libc::munmap(source, 2 * page), 0);
        }
    }

    #[test]
    fn simultaneous_probes_do_not_share_a_pipe() {
        std::thread::scope(|scope| {
            for id in 1..=4u8 {
                scope.spawn(move || {
                    let bytes = [id; 8193];
                    let mut out = [0u8; 8193];
                    for _ in 0..16 {
                        // SAFETY: the source and destination cover the
                        // entire requested range for this call.
                        let n = unsafe {
                            safe_copy(out.as_mut_ptr().cast(), bytes.as_ptr().cast(), bytes.len())
                        };
                        assert_eq!(n as usize, bytes.len());
                        assert_eq!(out, bytes);
                    }
                });
            }
        });
    }
}
