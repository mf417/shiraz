// SPDX-License-Identifier: GPL-3.0-only
//! Exercise Android's Java ServiceBrokerClient against the Rust broker.
//! Run with make rust-broker-check after preparing standalone ART on Linux.
#![cfg(target_os = "linux")]

mod capture;
mod protocol;
mod replies;
mod runtime;
#[path = "../support/mod.rs"]
mod support;
mod transport;

use std::os::fd::AsFd;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use runtime::Art;
use serde_json::json;
use shiraz_broker::ipc::{read_packet_sync, socketpair_cloexec, write_packet_sync};
use shiraz_broker::server::ServiceBroker;
use shiraz_registry::PackageRegistry;
use support::{SIGNER_A, SIGNER_B, enroll_apk, setup_registry};

fn client(
    art: &Art,
    broker: &ServiceBroker,
    package: &str,
    hash: &str,
    args: &[&str],
    markers: &[&str],
) {
    let (channel, closed) = broker
        .open_application_session(package, hash, package)
        .unwrap();
    let mut request = vec!["0"];
    request.extend_from_slice(args);
    art.run(channel, "ServiceBrokerClientSmoke", &request, markers);
    closed
        .recv_timeout(Duration::from_secs(5))
        .expect("broker did not release client");
}

fn accounts(reg: &PackageRegistry, dir: &Path, custom: bool) -> String {
    let (_, hash) = enroll_apk(
        reg,
        dir,
        "test.caller",
        SIGNER_A,
        r#"<uses-permission android:name="test.PRIVATE"/><application/>"#,
        &[],
    );
    let auth = format!(
        r#"<account-authenticator xmlns:android="http://schemas.android.com/apk/res/android" android:accountType="test.accounts" android:customTokens="{custom}"/>"#
    );
    enroll_apk(
        reg,
        dir,
        "test.auth",
        SIGNER_A,
        r#"<application>
        <service android:name=".Service">
          <intent-filter><action android:name="android.accounts.AccountAuthenticator"/></intent-filter>
          <meta-data android:name="android.accounts.AccountAuthenticator" android:resource="@xml/auth"/>
        </service>
        <activity android:name=".Login" android:exported="true" android:process=":login" android:launchMode="singleTop"/>
        <activity android:name=".Private" android:exported="false"/>
        <activity-alias android:name=".Alias" android:targetActivity=".Login" android:exported="true"/>
        </application>"#,
        &[("res/xml/auth.xml", auth.as_bytes())],
    );
    hash
}

fn resolution(art: &Art, rt: &tokio::runtime::Runtime) {
    let (dir, registry) = setup_registry();
    let dir = dir.path();
    let hash = accounts(&registry, dir, false);
    let (uid, target) = enroll_apk(
        &registry,
        dir,
        "test.target",
        SIGNER_A,
        r#"
        <permission android:name="test.PRIVATE" android:protectionLevel="signature"/>
        <application><service android:name=".Worker" android:exported="true" android:permission="test.PRIVATE"/></application>"#,
        &[],
    );
    enroll_apk(
        &registry,
        dir,
        "test.other",
        SIGNER_B,
        r#"<uses-permission android:name="test.PRIVATE"/><application/>"#,
        &[],
    );
    enroll_apk(
        &registry,
        dir,
        "test.provider",
        SIGNER_A,
        r#"<application>
        <provider android:name=".Data" android:authorities="test.data" android:process=":data"
          android:exported="true" android:writePermission="test.UNKNOWN"/></application>"#,
        &[],
    );
    for (name, signer) in [("test.sync", SIGNER_A), ("test.synccompetitor", SIGNER_B)] {
        enroll_apk(&registry,dir,name,signer,r#"<application>
          <service android:name="test.sync.Adapter" android:process=":sync">
            <intent-filter><action android:name="android.content.SyncAdapter"/></intent-filter>
            <meta-data android:name="android.content.SyncAdapter" android:resource="@xml/sync"/>
          </service></application>"#, &[("res/xml/sync.xml",br#"<sync-adapter xmlns:android="http://schemas.android.com/apk/res/android"
            android:contentAuthority="test.data" android:accountType="test.accounts" android:userVisible="false" android:supportsUploading="true"/>"#)]);
    }
    let broker = ServiceBroker::new(registry, rt.handle().clone());
    let events = broker
        .open_session("test.target", &target, None, Some("test.target:events"))
        .unwrap();
    write_packet_sync(&events,&json!({
        "op":"register_dynamic_receiver", "receiver":"a".repeat(32), "permission":"test.PRIVATE", "flags":2,
        "filter":{"action":["test.EVENT"],"category":[],"mime":[],"scheme":[],"priority":5}
    }),&[]).unwrap();
    let (reply, _) = read_packet_sync(&events, Some(Duration::from_secs(5)), 0).unwrap();
    assert_eq!(reply["ok"], true, "{reply}");
    client(
        art,
        &broker,
        "test.caller",
        &hash,
        &[
            "test.target",
            "test.target.Worker",
            &target,
            &uid.to_string(),
        ],
        &[
            "ART_PROVIDER_RESOLUTION_OK",
            "ART_PENDING_INTENT_AUTHORITY_OK",
            "ART_SERVICE_BROKER_RESOLUTION_OK",
            "AUTHENTICATOR_ACTIVITY_LIFECYCLE_OK",
        ],
    );
    drop(events);
    rt.block_on(broker.close()).unwrap();
}

fn listeners(art: &Art, rt: &tokio::runtime::Runtime) {
    let (dir, registry) = setup_registry();
    let hash = accounts(&registry, dir.path(), true);
    let broker = ServiceBroker::new(registry, rt.handle().clone());
    client(
        art,
        &broker,
        "test.caller",
        &hash,
        &["custom-token"],
        &[
            "ART_ACCOUNT_WATCH_OK",
            "ART_ACCOUNT_SNAPSHOT_OK",
            "ART_CUSTOM_TOKEN_CACHE_OK",
            "ART_ACCOUNT_LISTENERS_OK",
            "ART_ACCOUNT_LISTENER_BACKPRESSURE_REVOCATION_OK",
            "ART_ACCOUNT_LISTENER_RUNTIME_SHUTDOWN_OK",
            "ART_HANDLER_SHUTDOWN_TIMEOUT_OK",
            "ART_HANDLER_SHUTDOWN_OK",
        ],
    );
    rt.block_on(broker.close()).unwrap();
}

fn jobs(art: &Art, rt: &tokio::runtime::Runtime) {
    let (dir, registry) = setup_registry();
    let (_, hash) = enroll_apk(
        &registry,
        dir.path(),
        "test.jobs",
        SIGNER_A,
        r#"
        <uses-permission android:name="android.permission.RECEIVE_BOOT_COMPLETED"/>
        <application><service android:name=".JobBrokerSmoke$Worker" android:exported="false"
          android:permission="android.permission.BIND_JOB_SERVICE"/></application>"#,
        &[],
    );
    let broker = ServiceBroker::new(registry, rt.handle().clone());
    client(
        art,
        &broker,
        "test.jobs",
        &hash,
        &["job"],
        &[
            "ART_JOB_BROKER_ADMISSION_OK",
            "ART_JOB_BROKER_PERSISTED_CLIENT_OK",
            "ART_PUBLIC_DURABLE_JOB_LIFECYCLE_OK",
        ],
    );
    client(
        art,
        &broker,
        "test.jobs",
        &hash,
        &["job-recover"],
        &["ART_PUBLIC_DURABLE_JOB_PROCESS_RECOVERY_OK"],
    );
    rt.block_on(broker.close()).unwrap();
}

fn descriptors(art: &Art) {
    use std::io::{Read, Write};
    let (local, child) = socketpair_cloexec().unwrap();
    let (endpoint, mut peer) = UnixStream::pair().unwrap();
    write_packet_sync(&local, &json!({"ok":true}), &[endpoint.as_fd()]).unwrap();
    drop(endpoint);
    art.run(
        child,
        "ServiceBrokerDescriptorSmoke",
        &["0"],
        &["ART_BROKER_DESCRIPTOR_ROUNDTRIP_OK"],
    );
    let (reply, mut fds) = read_packet_sync(&local, Some(Duration::from_secs(5)), 1).unwrap();
    assert_eq!(reply, json!({"ok":true}));
    let mut returned = UnixStream::from(fds.pop().unwrap());
    peer.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    returned.write_all(b"ping").unwrap();
    let mut bytes = [0; 4];
    peer.read_exact(&mut bytes).unwrap();
    assert_eq!(&bytes, b"ping");
}

#[test]
#[ignore = "requires Linux standalone ART, framework, native bridges and the JDK"]
fn java_client_with_rust_broker() {
    let art = Arc::new(Art::build());
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    capture::exercise(&art, &rt);
    descriptors(&art);
    protocol::exercise(&art);
    resolution(&art, &rt);
    listeners(&art, &rt);
    jobs(&art, &rt);
    transport::exercise(&art, &rt);
}
