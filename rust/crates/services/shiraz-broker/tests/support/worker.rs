// SPDX-License-Identifier: GPL-3.0-only
//! Thread-backed service workers for broker tests.
use shiraz_broker::services::{WorkerHandle, WorkerSpawnSpec, WorkerSpawner};
use std::os::fd::AsFd;
use std::os::unix::net::UnixStream as StdUnixStream;
use std::sync::{Arc, Mutex};
use std::time::Duration;

type WorkerHandler = Arc<dyn Fn(WorkerSpawnSpec, Arc<Mutex<Option<i32>>>) + Send + Sync>;

pub struct ThreadWorkerHandle {
    pub exit_code: Arc<Mutex<Option<i32>>>,
    pub join: Option<std::thread::JoinHandle<()>>,
    pub control_shutdown: Option<StdUnixStream>,
    pub session_shutdown: Option<StdUnixStream>,
}

impl WorkerHandle for ThreadWorkerHandle {
    fn pid(&self) -> Option<u32> {
        Some(std::process::id())
    }

    fn try_wait(&mut self) -> shiraz_broker::Result<Option<i32>> {
        Ok(*self.exit_code.lock().unwrap())
    }

    fn wait_timeout(&mut self, timeout: Duration) -> shiraz_broker::Result<Option<i32>> {
        let deadline = std::time::Instant::now() + timeout;
        loop {
            // The worker needs the exit-code lock to finish. Release it before joining.
            if let Some(code) = self.try_wait()? {
                if let Some(j) = self.join.take() {
                    let _ = j.join();
                }
                return Ok(Some(code));
            }
            let now = std::time::Instant::now();
            if now >= deadline {
                return Ok(None);
            }
            std::thread::sleep(Duration::from_millis(5).min(deadline - now));
        }
    }

    fn kill_group(&mut self) -> shiraz_broker::Result<()> {
        if let Some(ref s) = self.control_shutdown {
            shiraz_broker::ipc::shutdown_fd(s.as_fd());
        }
        if let Some(ref s) = self.session_shutdown {
            shiraz_broker::ipc::shutdown_fd(s.as_fd());
        }
        let mut g = self.exit_code.lock().unwrap();
        if g.is_none() {
            *g = Some(-9);
        }
        Ok(())
    }
}

pub struct FnWorkerSpawner {
    pub handler: WorkerHandler,
}

impl WorkerSpawner for FnWorkerSpawner {
    fn spawn(&self, spec: WorkerSpawnSpec) -> shiraz_broker::Result<Box<dyn WorkerHandle>> {
        let exit_code = Arc::new(Mutex::new(None));
        let ec_clone = Arc::clone(&exit_code);
        let h = Arc::clone(&self.handler);
        let ctrl_dup = StdUnixStream::from(shiraz_broker::ipc::dup_cloexec(&spec.control_fd)?);
        let sess_dup = StdUnixStream::from(shiraz_broker::ipc::dup_cloexec(&spec.session_fd)?);
        let join = std::thread::spawn(move || {
            h(spec, ec_clone.clone());
            let mut g = ec_clone.lock().unwrap();
            if g.is_none() {
                *g = Some(0);
            }
        });
        Ok(Box::new(ThreadWorkerHandle {
            exit_code,
            join: Some(join),
            control_shutdown: Some(ctrl_dup),
            session_shutdown: Some(sess_dup),
        }))
    }
}
