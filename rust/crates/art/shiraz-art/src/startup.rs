// SPDX-License-Identifier: GPL-3.0-only
//! Host-side milestones on the same monotonic clock as ActivityRunner and SDL.
//! Opt-in only. Do not include paths, package names or launch arguments.

use std::collections::BTreeMap;

fn timestamp_us() -> u64 {
    let t = rustix::time::clock_gettime(rustix::time::ClockId::Monotonic);
    t.tv_sec as u64 * 1_000_000 + t.tv_nsec as u64 / 1_000
}

/// Keep the original timestamp when a parent launcher already timed the request.
pub fn begin(env: &mut BTreeMap<String, String>) {
    if enabled(env) {
        env.entry("SHIRAZ_REQUEST_US".into())
            .or_insert_with(|| timestamp_us().to_string());
        mark(env, "request");
    }
}

fn enabled(env: &BTreeMap<String, String>) -> bool {
    env.get("SHIRAZ_ANIMATION_PROFILE")
        .is_some_and(|s| s == "1")
}

pub(crate) fn mark(env: &BTreeMap<String, String>, stage: &'static str) {
    if enabled(env) {
        eprintln!("SHIRAZ_MOTION event={stage} t_us={}", timestamp_us());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profiling_is_opt_in_and_preserves_a_parent_request() {
        let mut env = BTreeMap::new();
        begin(&mut env);
        assert!(env.is_empty());
        env.insert("SHIRAZ_ANIMATION_PROFILE".into(), "1".into());
        begin(&mut env);
        assert!(env["SHIRAZ_REQUEST_US"].parse::<u64>().unwrap() > 0);
        env.insert("SHIRAZ_REQUEST_US".into(), "123".into());
        begin(&mut env);
        assert_eq!(env["SHIRAZ_REQUEST_US"], "123");
    }
}
