// SPDX-License-Identifier: GPL-3.0-only
//! Each reply uses a new endpoint in the same ART process. Wait for the
//! client's acknowledgment before closing our end so EOF cannot pass a test.

use std::os::fd::AsFd;
use std::os::unix::net::UnixStream;
use std::time::Duration;

use serde_json::{Value, json};
use shiraz_broker::ipc::{
    DEFAULT_MAX_FRAME, read_packet_sync, socketpair_cloexec, write_packet_sync, write_payload_sync,
};
use shiraz_wire::broker_1zhs::MAX_PAYLOAD_LIMIT;

use super::{Art, replies};

fn read(channel: &UnixStream) -> Value {
    read_packet_sync(channel, Some(Duration::from_secs(8)), 0)
        .unwrap()
        .0
}

fn reply(channel: &UnixStream, value: &Value) {
    write_packet_sync(channel, value, &[]).unwrap();
}

fn notice(channel: &UnixStream, invalid: &Value, extra_fd: bool) {
    let (reader, writer) = socketpair_cloexec().unwrap();
    let lease = "a".repeat(32);
    let revision = "b".repeat(64);
    write_packet_sync(
        channel,
        &json!({"ok":true,"lease":lease,"revision":revision}),
        &[reader.as_fd()],
    )
    .unwrap();
    if extra_fd {
        write_packet_sync(&writer, invalid, &[reader.as_fd()]).unwrap();
    } else {
        reply(&writer, invalid);
    }
    assert_eq!(
        read(channel),
        json!({"op":"unwatch_accounts","lease":lease})
    );
    reply(channel, &json!({"ok":true}));
    assert_eq!(
        read(channel),
        json!({"op":"account_operation","request":{"action":"snapshot"}})
    );
    reply(
        channel,
        &json!({"ok":true,"result":{"revision":revision,"accounts":[]}}),
    );
}

fn serve(control: &UnixStream, mode: &str, value: &Value) {
    let (host, guest) = socketpair_cloexec().unwrap();
    write_payload_sync(
        control,
        mode.as_bytes(),
        &[guest.as_fd()],
        DEFAULT_MAX_FRAME,
    )
    .unwrap();
    drop(guest);
    let request = read(&host);
    // Some client methods resolve the destination before opening a channel.
    let first = match mode {
        "activity-open" | "activity-open-nofd" => {
            Some(json!({"ok":true,"activity":replies::activity_target()}))
        }
        "authenticator-open" => Some(json!({"ok":true,"authenticator":replies::authenticator()})),
        "dynamic-open" => Some(json!({"ok":true,"receivers":[replies::dynamic()]})),
        _ => None,
    };
    if let Some(resolution) = first {
        reply(&host, &resolution);
        read(&host);
    }
    match mode {
        "frame" => {
            // Supply a complete message so a premature EOF cannot look
            // like successful enforcement of the control reply limit.
            let mut oversized = br#"{"ok":false,"error":"denied"}"#.to_vec();
            oversized.resize(DEFAULT_MAX_FRAME + 1, b' ');
            write_payload_sync(&host, &oversized, &[], MAX_PAYLOAD_LIMIT).unwrap();
        }
        "dynamic" => {
            assert_eq!(request["filter"]["mime"], json!(["text/*"]));
            assert_eq!(request["permission"], Value::Null);
            assert_eq!(request["receiver"], "a".repeat(32));
            reply(&host, value);
        }
        "account-notice" | "account-notice-fd" => {
            assert_eq!(request, json!({"op":"watch_accounts"}));
            notice(&host, value, mode.ends_with("-fd"));
        }
        "account-watch-fd" | "activity-open" => {
            let (endpoint, _peer) = socketpair_cloexec().unwrap();
            write_packet_sync(&host, value, &[endpoint.as_fd()]).unwrap();
        }
        _ => reply(&host, value),
    }
    assert_eq!(read(control), json!({"ok":true}), "{mode}");
}

pub fn exercise(art: &Art) {
    let (control, client) = socketpair_cloexec().unwrap();
    let mut cases = replies::cases();
    cases.push(("frame", Value::Null));
    let count = cases.len();
    std::thread::scope(|scope| {
        scope.spawn(move || {
            art.run(
                client,
                "shiraz.runtime.ServiceBrokerReplySmoke",
                &["0", &count.to_string()],
                &[&format!("ART_BROKER_REPLIES_OK {count}")],
            );
        });
        for (mode, reply) in cases {
            serve(&control, mode, &reply);
        }
    });
}
