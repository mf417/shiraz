// SPDX-License-Identifier: GPL-3.0-only
//! Exercise endpoints passed between independent ART processes by the host.
use std::os::unix::net::UnixStream;
use std::sync::{Arc, mpsc};
use std::time::Duration;

use serde_json::json;
use shiraz_broker::ipc::socketpair_cloexec;
use shiraz_broker::server::ServiceBroker;
use shiraz_broker::services::ServiceProcess;
use tokio::runtime::Runtime;

use super::{Art, accounts, setup_registry, support::worker::FnWorkerSpawner};

pub fn exercise(art: &Arc<Art>, rt: &Runtime) {
    for (class, marker) in [
        (
            "AuthenticatorResponseTransportSmoke",
            "AUTHENTICATOR_REMOTE",
        ),
        (
            "AuthenticatorRequestTransportSmoke",
            "AUTHENTICATOR_REQUEST",
        ),
        ("ActivityLaunchTransportSmoke", "ACTIVITY_LAUNCH"),
    ] {
        let (sender, receiver) = socketpair_cloexec().unwrap();
        std::thread::scope(|scope| {
            scope.spawn(move || {
                art.run(
                    receiver,
                    class,
                    &["receive", "0"],
                    &[&format!("{marker}_RECEIVER_OK")],
                );
            });
            art.run(
                sender,
                class,
                &["send", "0"],
                &[&format!("{marker}_SENDER_OK")],
            );
        });
    }
    admission(art, rt, false);
    admission(art, rt, true);
}

fn admission(art: &Arc<Art>, rt: &Runtime, add: bool) {
    const CLASS: &str = "shiraz.runtime.AuthenticatorAdmissionSmoke";
    let (dir, registry) = setup_registry();
    accounts(&registry, dir.path(), false);
    let broker = ServiceBroker::new(registry.clone(), rt.handle().clone());
    let owner = registry.identity("test.auth").unwrap();
    let service = json!({
        "package":"test.auth", "apk_sha256":owner.sha256, "component":"test.auth.Service", "process":"test.auth"
    });
    let inner = Arc::clone(&broker.inner);
    let open = move |name: &str, hash: &str, id: Option<u64>, process: Option<&str>| {
        let worker = id.map(|id| (id, name, hash));
        inner
            .open_session_internal(name, hash, worker, process)
            .map(|(_, channel)| channel)
    };
    let (done, completion) = mpsc::channel();
    let worker = Arc::clone(art);
    let spawner = FnWorkerSpawner {
        handler: Arc::new(move |spec, _| {
            let mode = if add { "receive-add" } else { "receive" };
            worker.run(
                UnixStream::from(spec.control_fd),
                CLASS,
                &[mode, "0"],
                &["AUTHENTICATOR_ADMISSION_RECEIVER_OK"],
            );
            done.send(()).unwrap();
        }),
    };
    let process = ServiceProcess::spawn_service(&registry, &spawner, &open, service).unwrap();
    let endpoint = rt
        .block_on(async {
            if add {
                process
                    .open_add_account_endpoint(10000, "test.caller", "test.accounts")
                    .await
            } else {
                process.open_authenticator_endpoint(10000).await
            }
        })
        .unwrap();
    let mode = if add { "send-add" } else { "send" };
    art.run(
        endpoint,
        CLASS,
        &[mode, "0"],
        &["AUTHENTICATOR_ADMISSION_SENDER_OK"],
    );
    process.close_blocking().unwrap();
    completion.recv_timeout(Duration::from_secs(5)).unwrap();
    rt.block_on(broker.close()).unwrap();
}
