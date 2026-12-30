// SPDX-License-Identifier: GPL-3.0-only
//! A window-sized dialog (search, settings or a tall bottom sheet) covers
//! a page. Moving it as an opaque sheet avoids simultaneously scaling and
//! fading two pages of text. Ordinary floating dialogs keep their original
//! entrance. Use the same coordinates for drawing and hit testing.

use super::*;

const ANIMATOR: &str = "Landroid/animation/ValueAnimator;";
const UPDATE: &str = "(Landroid/animation/ValueAnimator;)V";

pub(super) fn start(class: &mut SmaliClass) -> Result<()> {
    // At this point the window has been laid out and both the theme and
    // system duration-scale checks have already allowed an entrance.
    let m = method(
        class,
        "startEntrance",
        "(Lshiraz/runtime/DialogOverlay$Entry;)V",
    )?;
    let (at, dest) = m
        .ops
        .windows(2)
        .enumerate()
        .find_map(|(i, pair)| match pair {
            [
                Op(ConstWide16 { dest, value: 220 }),
                Op(InvokeVirtual { method, registers }),
            ] if method.class == ANIMATOR
                && method.name == "setDuration"
                && registers.get(1) == Some(dest) =>
            {
                Some((i, dest.clone()))
            }
            _ => None,
        })
        .ok_or_else(|| dex_error("missing dialog entrance duration"))?;
    m.ops.splice(
        at..=at,
        [
            virtual_call(ENTRY, "shirazEntranceDuration", "()J", &[p(0)]),
            Op(MoveResultWide { dest }),
        ],
    );
    Ok(())
}

pub(super) fn entry(class: &mut SmaliClass) {
    class
        .fields
        .push(field("shirazTravel", "F", Modifier::Private));
    let travel = || member(ENTRY, "shirazTravel", "F");
    class.methods.push(implementation(
        "shirazEntranceDuration",
        "()J",
        3,
        vec![
            Op(Const4 {
                dest: v(0),
                value: 0,
            }),
            Op(IPut {
                src: v(0),
                object: p(0),
                field: travel(),
            }),
            Op(IGetObject {
                dest: v(0),
                object: p(0),
                field: member(ENTRY, "view", VIEW),
            }),
            Op(IGet {
                dest: v(1),
                object: p(0),
                field: member(ENTRY, "left", "I"),
            }),
            Op(IfNez {
                reg: v(1),
                offset: label("floating"),
            }),
            Op(IGet {
                dest: v(1),
                object: p(0),
                field: member(ENTRY, "width", "I"),
            }),
            virtual_call(VIEW, "getWidth", "()I", &[v(0)]),
            Op(MoveResult { dest: v(2) }),
            Op(IfNe {
                reg1: v(1),
                reg2: v(2),
                offset: label("floating"),
            }),
            // Reserve this motion for full-width panels occupying at least 80%
            // of the current window, including windows inset by a system bar.
            Op(IGet {
                dest: v(1),
                object: p(0),
                field: member(ENTRY, "height", "I"),
            }),
            Op(IfLez {
                reg: v(1),
                offset: label("floating"),
            }),
            virtual_call(VIEW, "getHeight", "()I", &[v(0)]),
            Op(MoveResult { dest: v(0) }),
            Op(MulIntLit8 {
                dest: v(0),
                src: v(0),
                literal: 5,
            }),
            Op(MulIntLit8 {
                dest: v(2),
                src: v(1),
                literal: 4,
            }),
            Op(IfLt {
                reg1: v(0),
                reg2: v(2),
                offset: label("floating"),
            }),
            Op(IntToFloat {
                dest: v(1),
                src: v(1),
            }),
            Op(Const {
                dest: v(2),
                value: 0.035f32.to_bits() as i32,
            }),
            Op(MulFloat {
                dest: v(1),
                src1: v(1),
                src2: v(2),
            }),
            Op(IPut {
                src: v(1),
                object: p(0),
                field: travel(),
            }),
            Op(ConstWide16 {
                dest: v(0),
                value: 150,
            }),
            Op(ReturnWide { src: v(0) }),
            Label(label("floating")),
            Op(ConstWide16 {
                dest: v(0),
                value: 220,
            }),
            Op(ReturnWide { src: v(0) }),
        ],
    ));
    // Keep the text aligned to physical pixels. A cubic ease-out accelerates
    // the reveal without introducing any independent clock or timer.
    class.methods.push(implementation(
        "shirazPanelPosition",
        UPDATE,
        3,
        vec![
            Op(IGet {
                dest: v(0),
                object: p(0),
                field: travel(),
            }),
            Op(Const4 {
                dest: v(1),
                value: 0,
            }),
            Op(CmplFloat {
                dest: v(1),
                src1: v(0),
                src2: v(1),
            }),
            Op(IfEqz {
                reg: v(1),
                offset: label("done"),
            }),
            Op(Const {
                dest: v(1),
                value: 1f32.to_bits() as i32,
            }),
            Op(IPut {
                src: v(1),
                object: p(0),
                field: member(ENTRY, "alpha", "F"),
            }),
            Op(IPut {
                src: v(1),
                object: p(0),
                field: member(ENTRY, "scale", "F"),
            }),
            virtual_call(ANIMATOR, "getAnimatedFraction", "()F", &[p(1)]),
            Op(MoveResult { dest: v(2) }),
            Op(SubFloat {
                dest: v(1),
                src1: v(1),
                src2: v(2),
            }),
            Op(MulFloat {
                dest: v(2),
                src1: v(1),
                src2: v(1),
            }),
            Op(MulFloat {
                dest: v(1),
                src1: v(1),
                src2: v(2),
            }),
            Op(MulFloat {
                dest: v(0),
                src1: v(0),
                src2: v(1),
            }),
            static_call("Ljava/lang/Math;", "round", "(F)I", &[v(0)]),
            Op(MoveResult { dest: v(0) }),
            Op(IntToFloat {
                dest: v(0),
                src: v(0),
            }),
            Op(IPut {
                src: v(0),
                object: p(0),
                field: member(ENTRY, "translationY", "F"),
            }),
            Label(label("done")),
            Op(ReturnVoid),
        ],
    ));
}

pub(super) fn update(class: &mut SmaliClass) -> Result<()> {
    let m = method(class, "onAnimationUpdate", UPDATE)?;
    // Both gravity paths rejoin before the startingEntrance test. Adjust the
    // position there so cancellation and revision tracking stay unchanged.
    let entry = m
        .ops
        .iter()
        .find_map(|op| match op {
            Op(IGetObject { field, .. })
                if field.class == ENTRANCE && field.descriptor == ENTRY =>
            {
                Some(field.clone())
            }
            _ => None,
        })
        .ok_or_else(|| dex_error("missing dialog entrance window"))?;
    let (at, temp) = m
        .ops
        .windows(2)
        .enumerate()
        .find_map(|(i, pair)| match pair {
            [Op(InvokeStatic { method, .. }), Op(MoveResult { dest })]
                if method.class == OVERLAY && method.descriptor == "()Z" =>
            {
                Some((i, dest.clone()))
            }
            _ => None,
        })
        .ok_or_else(|| dex_error("missing dialog entrance revision check"))?;
    m.ops.splice(
        at..at,
        [
            Op(IGetObject {
                dest: temp.clone(),
                object: p(0),
                field: entry,
            }),
            virtual_call(ENTRY, "shirazPanelPosition", UPDATE, &[temp, p(1)]),
        ],
    );
    Ok(())
}
