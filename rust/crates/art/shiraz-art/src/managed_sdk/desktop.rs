// SPDX-License-Identifier: GPL-3.0-only
//! Translate Android's orientation and component availability rules for a
//! freeform desktop window and an optional remote service broker.

use super::{dex::*, dex_error};
use crate::Result;
use smali::smali_ops::{DexOp::*, p, v};
use smali::types::{
    SmaliClass,
    SmaliOp::{self, Op},
};

pub(super) const ORIENTATION: &str = "Lshiraz/runtime/OrientationRequest;";
pub(super) const SERVICES: &str = "Lshiraz/runtime/HostServices;";
pub(super) const SURFACE: &str = "Landroid/view/SurfaceView;";
pub(super) const WINDOW: &str = "Lshiraz/runtime/ActivityWindowState;";
const UNSUPPORTED: &str = "Ljava/lang/UnsupportedOperationException;";

/// On a touch-only Wayland seat, focus arrives with the first press. A
/// remapped surface needs the same first-frame allowance as a new window.
/// Otherwise the presenter can repaint the old buffer while the activity
/// remains stopped until a tap. Focus loss while mapped still pauses it.
pub(super) fn window(class: &mut SmaliClass) -> Result<()> {
    let m = method(class, "visibility", "(Z)Z")?;
    m.locals = m.locals.max(1);
    m.ops.splice(
        0..0,
        [
            Op(IfNez {
                reg: p(1),
                offset: label("map"),
            }),
            literal(v(0), shiraz_types::window::REQUEST),
            static_call(
                "Ljava/lang/System;",
                "getenv",
                "(Ljava/lang/String;)Ljava/lang/String;",
                &[v(0)],
            ),
            Op(MoveResultObject { dest: v(0) }),
            Op(IfEqz {
                reg: v(0),
                offset: label("map"),
            }),
            Op(IPutBoolean {
                src: p(1),
                object: p(0),
                field: member(WINDOW, "everFocused", "Z"),
            }),
            SmaliOp::Label(label("map")),
        ],
    );
    Ok(())
}

/// A resident window can keep an attached surface while paused. Recreating
/// its native buffers on every activation presents an empty surface before
/// the first producer frame. Still destroy on view hide or detach and never
/// create a new surface behind a hidden window.
pub(super) fn surface(class: &mut SmaliClass) -> Result<()> {
    use smali::types::SmaliOp::Label;
    let m = method(class, "wanted", "()Z")?;
    let (check, visible) = m
        .ops
        .windows(3)
        .enumerate()
        .find_map(|(i, ops)| match ops {
            [
                Op(InvokeVirtual { method, .. }),
                Op(MoveResult { dest }),
                Op(IfNez { reg, offset }),
            ] if method.name == "getWindowVisibility" && dest == reg && *reg == v(0) => {
                Some((i + 2, offset.clone()))
            }
            _ => None,
        })
        .ok_or_else(|| dex_error("missing SurfaceView visibility check"))?;
    m.ops.splice(
        check..=check,
        [
            Op(IfEqz {
                reg: v(0),
                offset: label("attached"),
            }),
            Op(IGetBoolean {
                dest: v(0),
                object: p(0),
                field: member(SURFACE, "active", "Z"),
            }),
            Op(IfEqz {
                reg: v(0),
                offset: visible.clone(),
            }),
            literal(v(0), shiraz_types::window::REQUEST),
            static_call(
                "Ljava/lang/System;",
                "getenv",
                "(Ljava/lang/String;)Ljava/lang/String;",
                &[v(0)],
            ),
            Op(MoveResultObject { dest: v(0) }),
            Op(IfEqz {
                reg: v(0),
                offset: visible,
            }),
            Label(label("attached")),
        ],
    );
    Ok(())
}

// Keep the framework's monitor, validation, preference deduplication and
// one-shot resize. Behind uses the existing window. Sensor requests follow
// user resizes. Reverse modes affect aspect, never rotate desktop pixels.
pub(super) fn orientation(class: &mut SmaliClass) -> Result<()> {
    let m = method(class, "request", "(III)V")?;
    let Some(start) = m
        .ops
        .iter()
        .position(|op| matches!(op, Op(NewInstance { class, .. }) if class == UNSUPPORTED))
    else {
        return Ok(());
    };
    let end = m.ops[start..]
        .iter()
        .position(|op| matches!(op, Op(Throw { .. })))
        .ok_or_else(|| dex_error("missing orientation fallback"))?
        + start;
    if !m.ops[start..end].iter().any(
        |op| matches!(op, Op(ConstString { value, .. }) if value.starts_with("Sensor/reverse/behind")),
    ) {
        return Err(dex_error("unrecognized orientation policy"));
    }
    m.ops.drain(start..=end);
    // Persist the original value for getRequestedOrientation. Only normalize
    // reverseLandscape and reversePortrait for the following aspect selection.
    let index = m
        .ops
        .iter()
        .position(|op| matches!(op, Op(IPut { field, src, .. }) if field.name == "requested" && *src == p(1)))
        .ok_or_else(|| dex_error("missing orientation assignment"))?
        + 1;
    let temp = v(m.locals as u16);
    m.locals += 1;
    m.ops.splice(
        index..index,
        [
            Op(Const16 {
                dest: temp.clone(),
                value: 8,
            }),
            Op(IfLt {
                reg1: p(1),
                reg2: temp.clone(),
                offset: label("aspect"),
            }),
            Op(Const16 {
                dest: temp.clone(),
                value: 9,
            }),
            Op(IfGt {
                reg1: p(1),
                reg2: temp,
                offset: label("aspect"),
            }),
            Op(AddIntLit8 {
                dest: p(1),
                src: p(1),
                literal: -8,
            }),
            SmaliOp::Label(label("aspect")),
        ],
    );
    Ok(())
}

// The broker path has already been tried before resolve() is invoked.
// When no process is available Android returns null for startService and
// false for stopService. Never execute another process's service locally.
pub(super) fn services(class: &mut SmaliClass) -> Result<()> {
    let m = method(
        class,
        "resolve",
        "(Landroid/content/Intent;)Landroid/content/ComponentName;",
    )?;
    let Some(i) = m.ops.windows(4).position(|ops| {
        matches!(ops, [
        Op(NewInstance { class, .. }), Op(ConstString { value, .. }), Op(InvokeDirect{..}), Op(Throw{..})
    ] if class == UNSUPPORTED && value.starts_with("Separate service processes"))
    }) else {
        return Ok(());
    };
    m.ops.splice(
        i..i + 4,
        [
            Op(ConstString {
                dest: v(0),
                value: "HostServices".into(),
            }),
            Op(ConstString {
                dest: v(1),
                value: "No broker available for separate service process".into(),
            }),
            Op(InvokeStatic {
                registers: vec![v(0), v(1)],
                method: call(
                    "Landroid/util/Log;",
                    "w",
                    "(Ljava/lang/String;Ljava/lang/String;)I",
                ),
            }),
            Op(Const4 {
                dest: v(0),
                value: 0,
            }),
            Op(ReturnObject { src: v(0) }),
        ],
    );
    Ok(())
}
