// SPDX-License-Identifier: GPL-3.0-only
//! The synthetic broker responses used by the framework client contract tests.
//! Each variation changes one part of an otherwise valid reply.
use serde_json::{Value, json};

fn with(base: &Value, changes: Value) -> Value {
    let mut result = base.clone();
    for (name, value) in changes.as_object().unwrap() {
        result[name] = value.clone();
    }
    result
}

pub fn authenticator() -> Value {
    json!({
        "type": "test.accounts",
        "package": "test.target",
        "component": "test.target.Auth",
        "process": ":accounts",
        "apk_sha256": ("a".repeat(64)),
        "uid": 10001,
        "custom_tokens": false,
        "label": 0,
        "icon": 0,
        "smallIcon": 0,
        "accountPreferences": 0
    })
}

pub fn activity_target() -> Value {
    json!({
        "package": "test.auth",
        "requested_component": "test.auth.Login",
        "component": "test.auth.Login",
        "process": ":login",
        "uid": 10002,
        "apk_sha256": ("a".repeat(64)),
        "launch_mode": 1
    })
}

pub fn dynamic() -> Value {
    json!({
        "package": "test.target",
        "uid": 10001,
        "apk_sha256": ("a".repeat(64)),
        "process": "test.target:events",
        "receiver": ("a".repeat(32)),
        "registration": ("b".repeat(32)),
        "priority": 5
    })
}

pub fn cases() -> Vec<(&'static str, Value)> {
    let receiver = json!({
        "package": "test.target",
        "uid": 10001,
        "apk_sha256": ("a".repeat(64)),
        "component": "test.target.Receiver",
        "process": "test.target"
    });
    let authenticator = authenticator();
    let preparation = json!({
        "owner_uid": 10001,
        "owner_sha256": ("a".repeat(64)),
        "revision": ("b".repeat(32)),
        "custom_tokens": false,
        "token": null
    });
    let activity_target = activity_target();
    let custom_preparation = with(
        &preparation,
        json!({"custom_tokens": true, "token": "synthetic-custom", "expires_ms": 2000}),
    );
    let auth_service = json!({
        "package": "test.target",
        "component": "test.target.Auth",
        "process": ":accounts",
        "apk_sha256": ("a".repeat(64)),
        "uid": 10001
    });
    let dynamic = dynamic();
    let job = json!({
        "package": "test.jobs",
        "component": "test.jobs.JobBrokerSmoke$Worker",
        "process": "test.jobs",
        "uid": 10000,
        "apk_sha256": ("a".repeat(64))
    });
    let sync_reply = json!({
        "component": "test.sync.Adapter",
        "authority": "test.data",
        "account_type": "test.accounts",
        "user_visible": false,
        "supports_uploading": true,
        "always_syncable": false,
        "allow_parallel_syncs": false,
        "settings_activity": null,
        "package": "test.sync",
        "uid": 10000,
        "apk_sha256": ("a".repeat(64)),
        "process": ":sync"
    });
    let provider_reply = json!({
        "package": "test.provider",
        "component": "test.provider.Data",
        "process": ":data",
        "uid": 10000,
        "apk_sha256": ("a".repeat(64)),
        "authority": "test.data",
        "access": "read"
    });
    let mut missing_token = preparation.clone();
    missing_token.as_object_mut().unwrap().remove("token");

    let mut cases = Vec::new();
    let mut group = |mode, values| {
        let Value::Array(items) = values else {
            unreachable!("reply list")
        };
        cases.extend(items.into_iter().map(|item| (mode, item)));
    };
    group(
        "provider",
        json!([
            {"ok": true},
            {"ok": true, "provider": (with(&provider_reply, json!({"authority": "test.other"})))},
            {"ok": true, "provider": (with(&provider_reply, json!({"access": "write"})))},
            {"ok": true, "provider": (with(&provider_reply, json!({"uid": "10000"})))},
            {"ok": true, "provider": (with(&provider_reply, json!({"process": "bad/path"})))},
            {"ok": true, "provider": (with(&provider_reply, json!({"apk_sha256": "bad"})))},
            {"ok": false, "error": "denied", "provider": provider_reply},
        ]),
    );
    group(
        "selected-sync",
        json!([
            {"ok": true, "sync_adapters": [sync_reply, sync_reply]},
        ]),
    );
    group(
        "sync",
        json!([
            {"ok": true},
            {"ok": true, "sync_adapters": [(with(&sync_reply, json!({"uid": "10000"})))]},
            {"ok": true, "sync_adapters": [(with(&sync_reply, json!({"user_visible": "false"})))]},
            {"ok": true, "sync_adapters": [(with(&sync_reply, json!({"process": "bad/path"})))]},
            {"ok": true, "sync_adapters": [(with(&sync_reply, json!({"apk_sha256": "bad"})))]},
            {"ok": true, "sync_adapters": [(with(&sync_reply, json!({"unexpected": true})))]},
            {"ok": false, "error": "denied", "sync_adapters": []},
        ]),
    );
    group(
        "job",
        json!([
            {"ok": true},
            {"ok": true, "job": (with(&job, json!({"uid": "10000"})))},
            {"ok": true, "job": (with(&job, json!({"uid": 10000.0})))},
            {"ok": true, "job": (with(&job, json!({"package": "test.other"})))},
            {"ok": true, "job": (with(&job, json!({"component": "test.Wrong"})))},
            {"ok": true, "job": (with(&job, json!({"process": ":bad:process"})))},
            {"ok": true, "job": (with(&job, json!({"apk_sha256": "bad"})))},
            {"ok": false, "error": "denied", "job": job},
            {"ok": true, "error": "denied", "job": job},
        ]),
    );
    group(
        "lookup",
        json!([
            {"ok": true, "packages": [{"package": "test.target", "uid": 10001}]},
            {"ok": true},
            {"ok": true, "packages": [{"package": "a/b", "uid": 10000}]},
        ]),
    );
    group(
        "signature",
        json!([
            {"ok": true, "result": 1},
            {"ok": true},
            {"ok": true, "result": 0, "error": "contradiction"},
        ]),
    );
    group(
        "permission",
        json!([
            {"ok": true, "result": 1},
            {"ok": true, "result": "0"},
            {"ok": true, "result": 0.0},
            {"ok": true},
            {"ok": true, "result": 0, "error": "contradiction"},
        ]),
    );
    group(
        "token-preparation",
        json!([
            {"ok": true, "result": null},
            {"ok": true, "result": (with(&preparation, json!({"owner_uid": 0})))},
            {"ok": true, "result": (with(&preparation, json!({"owner_sha256": "invalid"})))},
            {"ok": true, "result": (with(&preparation, json!({"revision": "invalid"})))},
            {"ok": true, "result": (with(&preparation, json!({"custom_tokens": "false"})))},
            {"ok": true, "result": (with(&preparation, json!({"token": 123})))},
            {"ok": true, "result": (with(&preparation, json!({"custom_tokens": true, "token": "fixture-token"})))},
            {"ok": true, "result": missing_token},
        ]),
    );
    group(
        "custom-token",
        json!([
            {"ok": true, "result": preparation},
            {"ok": true, "result": (with(&custom_preparation, json!({"expires_ms": null})))},
            {"ok": true, "result": (with(&custom_preparation, json!({"expires_ms": "2000"})))},
            {"ok": true, "result": (with(&custom_preparation, json!({"expires_ms": 2.5})))},
            {"ok": true, "result": (with(&custom_preparation, json!({"expires_ms": -1})))},
            {"ok": true, "result": (with(&custom_preparation, json!({"expires_ms": (1u64 << 63)})))},
            {"ok": true, "result": (with(&custom_preparation, json!({"token": null})))},
            {"ok": true, "result": (with(&custom_preparation, json!({"custom_tokens": false})))},
        ]),
    );
    group(
        "activity",
        json!([
            {"ok": true},
            {"ok": true, "activity": null},
            {"ok": "true", "activity": activity_target},
            {"ok": true, "activity": (with(&activity_target, json!({"uid": 0})))},
            {"ok": true, "activity": (with(&activity_target, json!({"launch_mode": "1"})))},
            {"ok": true, "activity": (with(&activity_target, json!({"launch_mode": 5})))},
            {"ok": true, "activity": (with(&activity_target, json!({"apk_sha256": "invalid"})))},
            {"ok": true, "activity": (with(&activity_target, json!({"component": "../Login"})))},
            {"ok": true, "activity": (with(&activity_target, json!({"requested_component": "test.auth.Other"})))},
            {"ok": true, "activity": (with(&activity_target, json!({"package": "test.other"})))},
            {"ok": true, "activity": (with(&activity_target, json!({"process": ":bad:process"})))},
            {"ok": false, "error": "denied", "activity": activity_target},
        ]),
    );
    group(
        "activity-open",
        json!([
            {"ok": true, "activity": (with(&activity_target, json!({"uid": 10003}))), "lease": ("c".repeat(32))},
            {"ok": true, "activity": (with(&activity_target, json!({"process": ":other"}))), "lease": ("c".repeat(32))},
            {"ok": true, "activity": (with(&activity_target, json!({"apk_sha256": ("b".repeat(64))}))), "lease": ("c".repeat(32))},
            {"ok": true, "activity": activity_target, "lease": "invalid"},
            {"ok": false, "error": "denied"},
        ]),
    );
    group(
        "activity-open-nofd",
        json!([
            {"ok": true, "activity": activity_target, "lease": ("c".repeat(32))},
        ]),
    );
    group(
        "account-snapshot",
        json!([
            {"ok": true, "result": null},
            {"ok": true, "result": {}},
            {"ok": true, "result": {"revision": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"}},
            {"ok": true, "result": {"accounts": []}},
            {"ok": true, "result": {"revision": 1, "accounts": []}},
            {"ok": true, "result": {"revision": "gggggggggggggggggggggggggggggggggggggggggggggggggggggggggggggggg", "accounts": []}},
            {"ok": true, "result": {"revision": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb", "accounts": []}},
            {"ok": true, "result": {"revision": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb", "accounts": null}},
            {"ok": true, "result": {"revision": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb", "accounts": [{"name": "x", "type": "t"}, {"name": "x", "type": "t"}]}},
            {"ok": true, "result": {"revision": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb", "accounts": [], "extra": false}},
        ]),
    );
    group(
        "account-watch",
        json!([
            {"ok": true, "lease": ("a".repeat(32)), "revision": ("b".repeat(64))},
            {"ok": true},
            {"ok": "true"},
            {"ok": false, "error": "denied", "revision": ("b".repeat(64))},
        ]),
    );
    group(
        "account-watch-fd",
        json!([
            {"ok": true, "lease": "bad", "revision": ("b".repeat(64))},
            {"ok": true, "lease": ("a".repeat(32)), "revision": "bad"},
            {"ok": false, "error": "denied"},
        ]),
    );
    group(
        "account-notice",
        json!([
            {},
            {"revision": null},
            {"revision": "bad"},
            {"revision": ("b".repeat(64)), "extra": true},
            {"revision": ("b".repeat(300))},
        ]),
    );
    group(
        "account-notice-fd",
        json!([
            {"revision": ("b".repeat(64))},
        ]),
    );
    group(
        "account",
        json!([
            {"ok": true},
            {"ok": true, "result": true},
            {"ok": true, "result": null, "error": "contradiction"},
            {"ok": false, "error": "denied", "result": null},
        ]),
    );
    group(
        "account-list",
        json!([
            {"ok": true, "result": [{"name": 42, "type": "test.accounts"}]},
            {"ok": true, "result": null},
            {"ok": true, "result": [{"type": "test.accounts"}]},
            {"ok": true, "result": [{"name": "fixture", "type": "wrong.type"}]},
            {"ok": true, "result": [{"name": "fixture", "type": "test.accounts"}, {"name": "fixture", "type": "test.accounts"}]},
        ]),
    );
    group(
        "account-add",
        json!([
            {"ok": true, "result": null},
            {"ok": true, "result": "true"},
        ]),
    );
    group(
        "authenticator-open",
        json!([
            {"ok": true},
            {"ok": true, "service": auth_service, "lease": ("a".repeat(32))},
            {"ok": true, "service": (with(&auth_service, json!({"uid": 10002}))), "lease": ("a".repeat(32))},
            {"ok": true, "service": (with(&auth_service, json!({"process": ":wrong"}))), "lease": ("a".repeat(32))},
            {"ok": true, "service": (with(&auth_service, json!({"apk_sha256": ("b".repeat(64))}))), "lease": ("a".repeat(32))},
            {"ok": false, "error": "denied", "lease": ("a".repeat(32))},
        ]),
    );
    group(
        "authenticator-resolution",
        json!([
            {"ok": true},
            {"ok": true, "authenticator": null},
            {"ok": true, "authenticator": (with(&authenticator, json!({"type": "wrong.type"})))},
            {"ok": true, "authenticator": (with(&authenticator, json!({"type": 42})))},
            {"ok": true, "authenticator": (with(&authenticator, json!({"uid": 0})))},
            {"ok": true, "authenticator": (with(&authenticator, json!({"apk_sha256": "invalid"})))},
            {"ok": true, "authenticator": authenticator, "error": "contradiction"},
            {"ok": false, "authenticator": authenticator, "error": "denied"},
        ]),
    );
    group(
        "authenticators",
        json!([
            {"ok": true},
            {"ok": true, "authenticators": [(with(&authenticator, json!({"type": ""})))]},
            {"ok": true, "authenticators": [(with(&authenticator, json!({"process": ":bad:process"})))]},
            {"ok": true, "authenticators": [(with(&authenticator, json!({"label": 0.5})))]},
            {"ok": true, "authenticators": [(with(&authenticator, json!({"icon": 4294967296u64})))]},
            {"ok": true, "authenticators": [authenticator, authenticator]},
            {"ok": true, "authenticators": [], "error": "contradiction"},
        ]),
    );
    group(
        "dynamic-open",
        json!([
            {"ok": true},
            {"ok": true, "receiver": dynamic, "lease": ("c".repeat(32))},
            {"ok": false, "error": "denied", "lease": ("c".repeat(32))},
            {"ok": true, "receiver": (with(&dynamic, json!({"registration": ("d".repeat(32))}))), "lease": ("c".repeat(32))},
        ]),
    );
    group(
        "dynamic-query",
        json!([
            {"ok": true},
            {"ok": true, "receivers": [(with(&dynamic, json!({"uid": 10001.0})))]},
            {"ok": true, "receivers": [(with(&dynamic, json!({"registration": "bad"})))]},
            {"ok": true, "receivers": [(with(&dynamic, json!({"package": "test.other"})))]},
            {"ok": true, "receivers": [(with(&dynamic, json!({"process": "test.other:events"})))]},
            {"ok": true, "receivers": [dynamic, dynamic]},
            {"ok": true, "receivers": [dynamic, (with(&dynamic, json!({"receiver": ("c".repeat(32)), "registration": ("d".repeat(32)), "apk_sha256": ("b".repeat(64))})))]},
            {"ok": true, "receivers": [], "error": "contradiction"},
        ]),
    );
    group(
        "dynamic",
        json!([
            {"ok": true},
            {"ok": true, "registration": "../bad"},
            {"ok": true, "registration": ("a".repeat(32)), "error": "contradiction"},
            {"ok": false, "error": "denied", "registration": ("a".repeat(32))},
        ]),
    );
    group(
        "dynamic-remove",
        json!([
            {"ok": true, "registration": ("a".repeat(32))},
        ]),
    );
    group(
        "receiver-open",
        json!([
            {"ok": false, "error": "denied", "filtered": false},
            {"ok": true, "receiver": receiver, "filtered": true},
            {"ok": false, "filtered": true},
            {"ok": false, "error": "denied", "filtered": true, "lease": ("a".repeat(32))},
        ]),
    );
    group(
        "service",
        json!([
            {"ok": false, "error": "denied", "filtered": true},
        ]),
    );
    group(
        "receiver",
        json!([
            {"ok": true},
            {"ok": true, "receivers": [(with(&receiver, json!({"package": "test.other"})))]},
            {"ok": true, "receivers": [receiver, receiver]},
            {"ok": true, "receivers": [receiver, (with(&receiver, json!({"component": "test.target.Other", "apk_sha256": ("b".repeat(64))})))]},
            {"ok": true, "receivers": [], "error": "contradiction"},
        ]),
    );
    cases
}
