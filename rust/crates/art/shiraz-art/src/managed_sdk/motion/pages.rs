// SPDX-License-Identifier: GPL-3.0-only
//! A clear-top launch can bring a previous activity to the front. That is
//! still an Intent launch, so the stack's "back" flag alone does not tell
//! us which window to paint last. Resolve this once, after initialization
//! has converted parent-relative distances into actual viewport pixels.

use super::*;

const SET: &str = "Landroid/view/animation/AnimationSet;";
const LIST: &str = "Ljava/util/List;";
const START: &str = "(Landroid/graphics/Bitmap;Landroid/content/Context;[IZZJ)V";
const PAIR: &str = "(Landroid/view/animation/Animation;Landroid/view/animation/Animation;I)Z";

pub(super) fn translate(class: &mut SmaliClass) {
    // Match travel between the origin and either horizontal edge. A dialog
    // nudge, parallax, two partial slides or a vertical shift must not match.
    let mut ops = vec![Op(Const4 {
        dest: v(2),
        value: 0,
    })];
    for axis in ["mFromYDelta", "mToYDelta"] {
        ops.extend([
            Op(IGet {
                dest: v(0),
                object: p(0),
                field: member(TRANSLATE, axis, "F"),
            }),
            Op(CmplFloat {
                dest: v(0),
                src1: v(0),
                src2: v(2),
            }),
            Op(IfNez {
                reg: v(0),
                offset: label("no"),
            }),
        ]);
    }
    ops.extend([
        Op(IGet {
            dest: v(0),
            object: p(0),
            field: member(TRANSLATE, "mFromXDelta", "F"),
        }),
        Op(IGet {
            dest: v(1),
            object: p(0),
            field: member(TRANSLATE, "mToXDelta", "F"),
        }),
        Op(CmplFloat {
            dest: v(3),
            src1: v(0),
            src2: v(2),
        }),
        Op(IfEqz {
            reg: v(3),
            offset: label("edge"),
        }),
        Op(CmplFloat {
            dest: v(3),
            src1: v(1),
            src2: v(2),
        }),
        Op(IfNez {
            reg: v(3),
            offset: label("no"),
        }),
        Label(label("edge")),
        Op(SubFloat {
            dest: v(0),
            src1: v(0),
            src2: v(1),
        }),
        static_call("Ljava/lang/Math;", "abs", "(F)F", &[v(0)]),
        Op(MoveResult { dest: v(0) }),
        Op(IntToFloat {
            dest: v(1),
            src: p(1),
        }),
        Op(CmplFloat {
            dest: v(0),
            src1: v(0),
            src2: v(1),
        }),
        Op(IfNez {
            reg: v(0),
            offset: label("no"),
        }),
    ]);
    boolean_result(&mut ops);
    class
        .methods
        .push(implementation("shirazPageSlide", "(I)Z", 4, ops));
}

fn boolean_result(ops: &mut Vec<SmaliOp>) {
    ops.extend([
        Op(Const4 {
            dest: v(0),
            value: 1,
        }),
        Op(Return { src: v(0) }),
        Label(label("no")),
        Op(Const4 {
            dest: v(0),
            value: 0,
        }),
        Op(Return { src: v(0) }),
    ]);
}

// Android XML often wraps even a single translate in an AnimationSet.
// Inspect it without flattening, replacing or starting any child animations.
fn pair(class: &mut SmaliClass) {
    let mut ops = vec![
        Op(InstanceOf {
            dest: v(0),
            src: p(0),
            class: SET.into(),
        }),
        Op(IfEqz {
            reg: v(0),
            offset: label("slide"),
        }),
        Op(CheckCast {
            dest: p(0),
            class: SET.into(),
        }),
        virtual_call(SET, "getAnimations", "()Ljava/util/List;", &[p(0)]),
        Op(MoveResultObject { dest: v(0) }),
        interface_call(LIST, "size", "()I", &[v(0)]),
        Op(MoveResult { dest: v(1) }),
        Op(Const4 {
            dest: v(2),
            value: 1,
        }),
        Op(IfNe {
            reg1: v(1),
            reg2: v(2),
            offset: label("no"),
        }),
        Op(Const4 {
            dest: v(2),
            value: 0,
        }),
        interface_call(LIST, "get", "(I)Ljava/lang/Object;", &[v(0), v(2)]),
        Op(MoveResultObject { dest: p(0) }),
        Label(label("slide")),
        Op(InstanceOf {
            dest: v(0),
            src: p(0),
            class: TRANSLATE.into(),
        }),
        Op(IfEqz {
            reg: v(0),
            offset: label("no"),
        }),
        Op(CheckCast {
            dest: p(0),
            class: TRANSLATE.into(),
        }),
        virtual_call(TRANSLATE, "shirazPageSlide", "(I)Z", &[p(0), p(2)]),
        Op(MoveResult { dest: v(0) }),
        Op(IfEqz {
            reg: v(0),
            offset: label("no"),
        }),
        // Accept precisely one scale and one fade, in either order.
        Op(InstanceOf {
            dest: v(0),
            src: p(1),
            class: SET.into(),
        }),
        Op(IfEqz {
            reg: v(0),
            offset: label("no"),
        }),
        Op(CheckCast {
            dest: p(1),
            class: SET.into(),
        }),
        virtual_call(SET, "getAnimations", "()Ljava/util/List;", &[p(1)]),
        Op(MoveResultObject { dest: v(0) }),
        interface_call(LIST, "size", "()I", &[v(0)]),
        Op(MoveResult { dest: v(1) }),
        Op(Const4 {
            dest: v(2),
            value: 2,
        }),
        Op(IfNe {
            reg1: v(1),
            reg2: v(2),
            offset: label("no"),
        }),
    ];
    for index in 0..=1 {
        ops.extend([
            Op(Const4 {
                dest: v(1),
                value: index,
            }),
            interface_call(LIST, "get", "(I)Ljava/lang/Object;", &[v(0), v(1)]),
            Op(MoveResultObject {
                dest: v(2 + index as u16),
            }),
        ]);
    }
    for kind in ["ScaleAnimation", "AlphaAnimation"] {
        let ty = format!("Landroid/view/animation/{kind};");
        let found = || label(kind);
        ops.extend([
            Op(InstanceOf {
                dest: v(0),
                src: v(2),
                class: ty.clone(),
            }),
            Op(IfNez {
                reg: v(0),
                offset: found(),
            }),
            Op(InstanceOf {
                dest: v(0),
                src: v(3),
                class: ty,
            }),
            Op(IfEqz {
                reg: v(0),
                offset: label("no"),
            }),
            Label(found()),
        ]);
    }
    boolean_result(&mut ops);
    let mut m = static_method("shirazPagePair", PAIR, 4, ops);
    m.modifiers = vec![Modifier::Private, Modifier::Static];
    class.methods.push(m);
}

pub(super) fn extend(class: &mut SmaliClass) -> Result<()> {
    pair(class);
    class
        .fields
        .push(field("shirazBackdrop", TRANSFORM, Modifier::Private));
    let backdrop = || member(TRANSITION, "shirazBackdrop", TRANSFORM);
    let mut ops = vec![
        Op(Const4 {
            dest: v(0),
            value: 0,
        }),
        Op(IPutObject {
            src: v(0),
            object: p(0),
            field: backdrop(),
        }),
        Op(IGetBoolean {
            dest: v(0),
            object: p(0),
            field: member(TRANSITION, "active", "Z"),
        }),
        Op(IfEqz {
            reg: v(0),
            offset: label("end"),
        }),
        Op(IGetBoolean {
            dest: v(0),
            object: p(0),
            field: member(TRANSITION, "extendEdges", "Z"),
        }),
        Op(IfNez {
            reg: v(0),
            offset: label("end"),
        }),
    ];
    for (i, name) in ["enter", "exit"].into_iter().enumerate() {
        let a = i as u16;
        ops.extend([
            Op(IGetObject {
                dest: v(a),
                object: p(0),
                field: member(TRANSITION, name, ANIMATION),
            }),
            Op(IfEqz {
                reg: v(a),
                offset: label("end"),
            }),
            virtual_call(ANIMATION, "getZAdjustment", "()I", &[v(a)]),
            Op(MoveResult { dest: v(a + 2) }),
        ]);
    }
    // An explicit z-order takes precedence over stack and geometry hints.
    ops.extend([
        Op(IfLt {
            reg1: v(2),
            reg2: v(3),
            offset: label("close"),
        }),
        Op(IfGt {
            reg1: v(2),
            reg2: v(3),
            offset: label("open"),
        }),
        Op(IGetObject {
            dest: v(2),
            object: p(0),
            field: member(TRANSITION, "outgoing", BITMAP),
        }),
        virtual_call(BITMAP, "getWidth", "()I", &[v(2)]),
        Op(MoveResult { dest: v(2) }),
    ]);
    for (front, back, transform, direction, next) in [
        (0, 1, "outTransform", "open", "reverse"),
        (1, 0, "inTransform", "close", "end"),
    ] {
        ops.extend([
            static_call(
                TRANSITION,
                "shirazPagePair",
                PAIR,
                &[v(front), v(back), v(2)],
            ),
            Op(MoveResult { dest: v(3) }),
            Op(IfEqz {
                reg: v(3),
                offset: label(next),
            }),
            Op(IGetObject {
                dest: v(3),
                object: p(0),
                field: member(TRANSITION, transform, TRANSFORM),
            }),
            Op(IPutObject {
                src: v(3),
                object: p(0),
                field: backdrop(),
            }),
            Label(label(direction)),
            Op(Const4 {
                dest: v(3),
                value: front as i8,
            }),
            Op(IPutBoolean {
                src: v(3),
                object: p(0),
                field: member(TRANSITION, "closing", "Z"),
            }),
            Op(ReturnVoid),
        ]);
        if front == 0 {
            ops.push(Label(label(next)));
        }
    }
    ops.extend([Label(label("end")), Op(ReturnVoid)]);
    let mut order = implementation("shirazOrder", "()V", 4, ops);
    order.modifiers = vec![Modifier::Private];
    class.methods.push(order);
    let start = method(class, "start", START)?;
    let hook = Op(InvokeDirect {
        registers: vec![p(0)],
        method: call(TRANSITION, "shirazOrder", "()V"),
    });
    let mut count = 0;
    for i in (0..start.ops.len()).rev() {
        if matches!(start.ops[i], Op(ReturnVoid)) {
            start.ops.insert(i, hook.clone());
            count += 1;
        }
    }
    if count == 0 {
        return Err(dex_error("missing activity transition initialization"));
    }
    Ok(())
}
