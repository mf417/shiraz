// SPDX-License-Identifier: GPL-3.0-only
//! Route the software Canvas's two hot operations through the resident
//! window library when available. All original native methods stay intact.
//! GPU canvases and callers outside Canvas keep their own implementations.

use super::*;
use smali::smali_ops::RegisterRange;
use smali::types::{CatchDirective, TryRange};

const SYSTEM: &str = "Ljava/lang/System;";
// Original name, descriptor, native fast path, argument words (including
// both halves of each double). The wrapper has exactly the original ABI.
const OPS: [(&str, &str, &str, u16); 2] = [
    ("fillRect", "([IIIDDDDIZIIII)V", "windowFill", 17),
    (
        "drawEffects",
        "([III[IIIIIIIFFFFZIIIIIII[F)V",
        "windowDraw",
        23,
    ),
];

pub(super) fn canvas(class: &mut SmaliClass) -> Result<()> {
    for (name, sig, ..) in OPS {
        let mut found = false;
        for op in class.methods.iter_mut().flat_map(|m| &mut m.ops) {
            if let Op(InvokeStaticRange { method, .. }) = op
                && method.class == NATIVE
                && method.name == name
                && method.descriptor == sig
            {
                method.name = format!("shiraz_{name}");
                found = true;
            }
        }
        if !found {
            return Err(dex_error(format!("missing Canvas.{name} draw path")));
        }
    }
    Ok(())
}

pub(super) fn install(class: &mut SmaliClass) -> Result<()> {
    // Load only the canonical path selected and already preloaded by the Rust
    // window session. A cold launch, older bridge or other host is supported.
    let mut enabled = field("shirazRaster", "Z", Modifier::Private);
    enabled
        .modifiers
        .extend([Modifier::Static, Modifier::Final]);
    class.fields.push(enabled);
    let flag = || member(NATIVE, "shirazRaster", "Z");
    let init = method(class, "<clinit>", "()V")?;
    let at = init
        .ops
        .iter()
        .position(|op| matches!(op, Op(ReturnVoid)))
        .ok_or_else(|| dex_error("missing NativeBitmap initializer"))?;
    init.locals = init.locals.max(1);
    init.ops.splice(
        at..at,
        [
            literal(v(0), shiraz_types::window::BRIDGE),
            static_call(
                SYSTEM,
                "getenv",
                "(Ljava/lang/String;)Ljava/lang/String;",
                &[v(0)],
            ),
            Op(MoveResultObject { dest: v(0) }),
            Op(IfEqz {
                reg: v(0),
                offset: label("ready"),
            }),
            Label(label("load")),
            static_call(SYSTEM, "load", "(Ljava/lang/String;)V", &[v(0)]),
            static_call(NATIVE, "windowRasterV1", "()Z", &[]),
            Op(MoveResult { dest: v(0) }),
            Label(label("loaded")),
            Op(SPutBoolean {
                src: v(0),
                field: flag(),
            }),
            Op(Goto {
                offset: label("ready"),
            }),
            Label(label("legacy")),
            Op(MoveException { dest: v(0) }),
            Label(label("ready")),
        ],
    );
    init.ops.push(SmaliOp::Catch(CatchDirective::Catch {
        exception: "Ljava/lang/UnsatisfiedLinkError;".into(),
        try_range: TryRange {
            start: label("load"),
            end: label("loaded"),
        },
        handler: label("legacy"),
    }));
    let native = |name, sig: &str| {
        let mut m = static_method(name, sig, 0, vec![]);
        m.modifiers = vec![Modifier::Private, Modifier::Static, Modifier::Native];
        m
    };
    class.methods.push(native("windowRasterV1", "()Z"));
    class.methods.push(native("windowPages", layers::SIGNATURE));
    class.methods.push(static_method(
        "shirazDrawPages",
        layers::SIGNATURE,
        1,
        vec![
            Op(SGetBoolean {
                dest: v(0),
                field: flag(),
            }),
            Op(IfEqz {
                reg: v(0),
                offset: label("done"),
            }),
            Op(InvokeStaticRange {
                range: RegisterRange::new(p(0), p(8)),
                method: call(NATIVE, "windowPages", layers::SIGNATURE),
            }),
            Op(MoveResult { dest: v(0) }),
            Label(label("done")),
            Op(Return { src: v(0) }),
        ],
    ));
    for (name, sig, fast, count) in OPS {
        let checked = sig.replace(")V", ")Z");
        class.methods.push(native(fast, &checked));
        let invoke = |method, desc| {
            Op(InvokeStaticRange {
                range: RegisterRange::new(p(0), p(count - 1)),
                method: call(NATIVE, method, desc),
            })
        };
        class.methods.push(static_method(
            &format!("shiraz_{name}"),
            sig,
            1,
            vec![
                Op(SGetBoolean {
                    dest: v(0),
                    field: flag(),
                }),
                Op(IfEqz {
                    reg: v(0),
                    offset: label("fallback"),
                }),
                invoke(fast, &checked),
                Op(MoveResult { dest: v(0) }),
                Op(IfNez {
                    reg: v(0),
                    offset: label("done"),
                }),
                Label(label("fallback")),
                invoke(name, sig),
                Label(label("done")),
                Op(ReturnVoid),
            ],
        ));
    }
    Ok(())
}
