// SPDX-License-Identifier: GPL-3.0-only
//! Composite page surfaces on animation ticks. A page may continue to
//! invalidate itself (ripples, list rows, clocks) while moving. Keep its
//! dirty bits intact so the final traversal sees all of those changes.

use super::*;

const REUSE: &str = "(Landroid/view/View;)Z";
const PAINT: &str = "Landroid/graphics/Paint;";
const RECT: &str = "Landroid/graphics/Rect;";
const EXTEND: &str = "(Landroid/graphics/Canvas;Landroid/graphics/Bitmap;)V";
const DRAW: &str =
    "(Landroid/graphics/Canvas;Landroid/graphics/Bitmap;Landroid/view/animation/Transformation;)V";

pub(super) fn extend(class: &mut SmaliClass) -> Result<()> {
    class.methods.push(implementation(
        "shirazReusePage",
        REUSE,
        4,
        vec![
            virtual_call(TRANSITION, "hasCachedContent", "()Z", &[p(0)]),
            Op(MoveResult { dest: v(0) }),
            Op(IfEqz {
                reg: v(0),
                offset: label("done"),
            }),
            Op(IGetObject {
                dest: v(1),
                object: p(0),
                field: member(TRANSITION, "shirazBackdrop", TRANSFORM),
            }),
            Op(IfEqz {
                reg: v(1),
                offset: label("live"),
            }),
            // Coalesce layout while most of the page is in flight. Refresh
            // posted rows in the easing tail, before landing on the final
            // frame. A long or paused animation mustn't freeze a live view.
            virtual_call(VIEW, "isLayoutRequested", "()Z", &[p(1)]),
            Op(MoveResult { dest: v(0) }),
            Op(IfEqz {
                reg: v(0),
                offset: label("budget"),
            }),
            virtual_call(TRANSITION, "progressPermille", "()I", &[p(0)]),
            Op(MoveResult { dest: v(0) }),
            Op(Const16 {
                dest: v(1),
                value: 600,
            }),
            Op(IfGe {
                reg1: v(0),
                reg2: v(1),
                offset: label("redraw"),
            }),
            Label(label("budget")),
            // The existing first-frame budget is scaled and capped at 180 ms.
            // Never hold the last frame. Keep the final dirty check in renderFrame.
            virtual_call(TRANSITION, "firstFrameDeadline", "()J", &[p(0)]),
            Op(MoveResultWide { dest: v(0) }),
            static_call("Landroid/os/SystemClock;", "uptimeMillis", "()J", &[]),
            Op(MoveResultWide { dest: v(2) }),
            Op(CmpLong {
                dest: v(0),
                src1: v(0),
                src2: v(2),
            }),
            Op(IfGtz {
                reg: v(0),
                offset: label("reuse"),
            }),
            Label(label("live")),
            virtual_call(VIEW, "isLayoutRequested", "()Z", &[p(1)]),
            Op(MoveResult { dest: v(0) }),
            Op(IfNez {
                reg: v(0),
                offset: label("redraw"),
            }),
            virtual_call(VIEW, "shirazIsInvalidated", "()Z", &[p(1)]),
            Op(MoveResult { dest: v(0) }),
            Op(IfNez {
                reg: v(0),
                offset: label("redraw"),
            }),
            Label(label("reuse")),
            Op(Const4 {
                dest: v(0),
                value: 1,
            }),
            Label(label("done")),
            Op(Return { src: v(0) }),
            Label(label("redraw")),
            Op(Const4 {
                dest: v(0),
                value: 0,
            }),
            Op(Return { src: v(0) }),
        ],
    ));
    // A full-width decelerating slide already travels 20% of a 150 ms
    // animation in the first 16 ms. Start half a tick in, then follow time.
    let compose = method(class, "composeCached", "(Landroid/graphics/Bitmap;J)Z")?;
    let (at, lead) = compose
        .ops
        .iter()
        .enumerate()
        .find_map(|(i, op)| match op {
            Op(ConstWide16 { dest, value: 16 }) => Some((i, dest.clone())),
            _ => None,
        })
        .ok_or_else(|| dex_error("missing activity animation lead"))?;
    let standard_lead = compose.ops[at].clone();
    compose.ops.splice(
        at..=at,
        [
            Op(IGetObject {
                dest: lead.clone(),
                object: p(0),
                field: member(TRANSITION, "shirazBackdrop", TRANSFORM),
            }),
            Op(IfEqz {
                reg: lead.clone(),
                offset: label("normalLead"),
            }),
            Op(ConstWide16 {
                dest: lead,
                value: 8,
            }),
            Op(Goto {
                offset: label("lead"),
            }),
            Label(label("normalLead")),
            standard_lead,
            Label(label("lead")),
        ],
    );
    edges(class)
}

pub(super) fn renderer(class: &mut SmaliClass) -> Result<()> {
    let frame = method(class, "renderFrame", "()Z")?;
    // Replace just the three predicates that decide whether the page itself
    // can be reused. Leave permission, toast, popup, dialog and resize guards
    // on the regular path, and retain the second dirty check at completion.
    let start = frame
        .ops
        .iter()
        .position(|op| {
            matches!(op, Op(InvokeVirtual { method, .. })
        if *method == call(TRANSITION, "hasCachedContent", "()Z"))
        })
        .ok_or_else(|| dex_error("missing page composition gate"))?;
    let Some(
        [
            Op(InvokeVirtual {
                registers: surface, ..
            }),
            Op(MoveResult { dest }),
            Op(IfEqz { reg, offset }),
            Op(InvokeVirtual {
                registers: root,
                method: layout,
            }),
            Op(MoveResult {
                dest: layout_result,
            }),
            Op(IfNez {
                reg: layout_test,
                offset: a,
            }),
            Op(InvokeVirtual {
                registers: view,
                method: dirty,
            }),
            Op(MoveResult { dest: dirty_result }),
            Op(IfNez {
                reg: dirty_test,
                offset: b,
            }),
        ],
    ) = frame.ops.get(start..start + 9)
    else {
        return Err(dex_error("unrecognized page composition gate"));
    };
    if surface.len() != 1
        || root.len() != 1
        || root != view
        || reg != dest
        || offset != a
        || offset != b
        || layout_result != layout_test
        || dirty_result != dirty_test
        || *layout != call(VIEW, "isLayoutRequested", "()Z")
        || *dirty != call(VIEW, "shirazIsInvalidated", "()Z")
    {
        return Err(dex_error("unexpected page composition dependencies"));
    }
    let check = virtual_call(
        TRANSITION,
        "shirazReusePage",
        REUSE,
        &[surface[0].clone(), view[0].clone()],
    );
    frame.ops[start] = check;
    frame.ops.drain(start + 3..start + 9);
    Ok(())
}

// Draw the outside rows, columns and corner pixels into the margins of the
// scaled backdrop. Keep the application's actual matrix and dimming curve.
// The existing canvas clip limits the work to exposed pixels. Never extend
// the moving foreground window into those margins.
fn edges(class: &mut SmaliClass) -> Result<()> {
    let draw = method(class, "draw", DRAW)?;
    let (at, temp) = draw
        .ops
        .iter()
        .enumerate()
        .find_map(|(i, op)| match op {
            Op(IGetBoolean { dest, field, .. })
                if *field == member(TRANSITION, "extendEdges", "Z") =>
            {
                Some((i, dest.clone()))
            }
            _ => None,
        })
        .ok_or_else(|| dex_error("missing activity layer edge handling"))?;
    draw.ops.splice(
        at..at,
        [
            Op(IGetObject {
                dest: temp.clone(),
                object: p(0),
                field: member(TRANSITION, "shirazBackdrop", TRANSFORM),
            }),
            Op(IfNe {
                reg1: temp,
                reg2: p(3),
                offset: label("ordinary"),
            }),
            Op(InvokeDirect {
                registers: vec![p(0), p(1), p(2)],
                method: call(TRANSITION, "shirazEdges", EXTEND),
            }),
            Label(label("ordinary")),
        ],
    );
    let mut ops = vec![
        virtual_call(BITMAP, "getWidth", "()I", &[p(2)]),
        Op(MoveResult { dest: v(0) }),
        virtual_call(BITMAP, "getHeight", "()I", &[p(2)]),
        Op(MoveResult { dest: v(1) }),
        Op(Const4 {
            dest: v(2),
            value: 0,
        }),
        Op(Const4 {
            dest: v(3),
            value: 1,
        }),
        Op(IGetObject {
            dest: v(10),
            object: p(0),
            field: member(TRANSITION, "edgeSrc", RECT),
        }),
        Op(IGetObject {
            dest: v(11),
            object: p(0),
            field: member(TRANSITION, "edgeDst", RECT),
        }),
        Op(IGetObject {
            dest: v(12),
            object: p(0),
            field: member(TRANSITION, "drawPaint", PAINT),
        }),
    ];
    // Each axis is split into leading border, original content and trailing
    // border. Generate calls once when staging the SDK. No per-frame arrays.
    for axis in 0..=1 {
        ops.extend([
            Op(AddIntLit8 {
                dest: v(axis + 4),
                src: v(axis),
                literal: -1,
            }),
            Op(NegInt {
                dest: v(axis + 6),
                src: v(axis),
            }),
            Op(MulIntLit8 {
                dest: v(axis + 8),
                src: v(axis),
                literal: 2,
            }),
        ]);
    }
    let bands = |size| {
        [
            ([2, 3], [size + 6, 2]),
            ([2, size], [2, size]),
            ([size + 4, size], [size, size + 8]),
        ]
    };
    for (i, (x, dx)) in bands(0u16).into_iter().enumerate() {
        for (j, (y, dy)) in bands(1u16).into_iter().enumerate() {
            if i == 1 && j == 1 {
                continue;
            }
            for (rect, xs, ys) in [(10, x, y), (11, dx, dy)] {
                ops.push(virtual_call(
                    RECT,
                    "set",
                    "(IIII)V",
                    &[v(rect), v(xs[0]), v(ys[0]), v(xs[1]), v(ys[1])],
                ));
            }
            ops.push(virtual_call(CANVAS,"drawBitmap","(Landroid/graphics/Bitmap;Landroid/graphics/Rect;Landroid/graphics/Rect;Landroid/graphics/Paint;)V",&[p(1),p(2),v(10),v(11),v(12)]));
        }
    }
    ops.push(Op(ReturnVoid));
    let mut m = implementation("shirazEdges", EXTEND, 13, ops);
    m.modifiers = vec![Modifier::Private];
    class.methods.push(m);
    Ok(())
}
