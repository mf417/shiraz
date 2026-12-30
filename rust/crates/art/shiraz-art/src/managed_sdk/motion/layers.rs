// SPDX-License-Identifier: GPL-3.0-only
//! Admit only plain software page surfaces into the one-pass compositor.
//! Animations still run and supply their own matrices for every frame.

use super::*;
use smali::smali_ops::RegisterRange;

const MATRIX: &str = "Landroid/graphics/Matrix;";
const CONFIG: &str = "Landroid/graphics/Bitmap$Config;";
const DRAW: &str = "(Landroid/graphics/Bitmap;Landroid/graphics/Bitmap;Landroid/view/animation/Transformation;Landroid/view/animation/Transformation;)Z";
const COMPOSE: &str = "(Landroid/graphics/Bitmap;)Z";
// Output, back, front, width, height, two 3x3 matrices and the two alphas.
pub(super) const SIGNATURE: &str = "([I[I[III[F[FFF)Z";

pub(super) fn hook(class: &mut SmaliClass) -> Result<()> {
    let mut ops = vec![
        Op(IGetObject {
            dest: v(0),
            object: p(0),
            field: member(TRANSITION, "shirazBackdrop", TRANSFORM),
        }),
        Op(IfEqz {
            reg: v(0),
            offset: label("skip"),
        }),
        Op(IGetBoolean {
            dest: v(0),
            object: p(0),
            field: member(TRANSITION, "closing", "Z"),
        }),
        Op(IfNez {
            reg: v(0),
            offset: label("close"),
        }),
    ];
    for (back, front) in [(0, 1), (1, 0)] {
        if back == 1 {
            ops.push(Label(label("close")))
        }
        let images = ["outgoing", "incoming"];
        let matrices = ["outTransform", "inTransform"];
        for (reg, name, ty) in [
            (0, images[back], BITMAP),
            (1, images[front], BITMAP),
            (2, matrices[back], TRANSFORM),
            (3, matrices[front], TRANSFORM),
        ] {
            ops.push(Op(IGetObject {
                dest: v(reg),
                object: p(0),
                field: member(TRANSITION, name, ty),
            }));
        }
        if back == 0 {
            ops.push(Op(Goto {
                offset: label("draw"),
            }))
        }
    }
    ops.extend([
        Label(label("draw")),
        virtual_call(
            BITMAP,
            "shirazDrawPages",
            DRAW,
            &[p(1), v(0), v(1), v(2), v(3)],
        ),
        Op(MoveResult { dest: v(0) }),
        Op(Return { src: v(0) }),
        Label(label("skip")),
        Op(Const4 {
            dest: v(0),
            value: 0,
        }),
        Op(Return { src: v(0) }),
    ]);
    let mut compose = implementation("shirazCompose", COMPOSE, 4, ops);
    compose.modifiers = vec![Modifier::Private];
    class.methods.push(compose);

    // Reuse the scratch register assigned immediately before the black clear.
    // On a miss, the original code overwrites it before reading it.
    let m = method(class, "composeCached", "(Landroid/graphics/Bitmap;J)Z")?;
    let (at, temp) = m
        .ops
        .windows(2)
        .enumerate()
        .find_map(|(i, ops)| match ops {
            [
                Op(ConstHigh16 { dest, .. }),
                Op(InvokeVirtual { registers, method }),
            ] if registers == &[p(1), dest.clone()]
                && *method == call(BITMAP, "eraseColor", "(I)V") =>
            {
                Some((i, dest.clone()))
            }
            _ => None,
        })
        .ok_or_else(|| dex_error("missing activity surface clear"))?;
    m.ops.splice(
        at..at,
        [
            Op(InvokeDirect {
                registers: vec![p(0), p(1)],
                method: call(TRANSITION, "shirazCompose", COMPOSE),
            }),
            Op(MoveResult { dest: temp.clone() }),
            Op(IfEqz {
                reg: temp.clone(),
                offset: label("canvas"),
            }),
            Op(Return { src: temp }),
            Label(label("canvas")),
        ],
    );
    Ok(())
}

pub(super) fn bitmap(class: &mut SmaliClass) {
    // Keep pixel references inside Bitmap. No pixel array is returned to
    // app code, and mutable generations are advanced on the normal path.
    let skip = || label("skip");
    let mut ops = vec![
        static_call("Lshiraz/runtime/NativeGpu;", "available", "()Z", &[]),
        Op(MoveResult { dest: v(0) }),
        Op(IfNez {
            reg: v(0),
            offset: skip(),
        }),
        Op(SGetObject {
            dest: v(5),
            field: member(CONFIG, "ARGB_8888", CONFIG),
        }),
    ];
    for i in 0..3 {
        ops.extend([
            virtual_call(BITMAP, "isMutable", "()Z", &[p(i)]),
            Op(MoveResult { dest: v(9) }),
            Op(IfEqz {
                reg: v(9),
                offset: skip(),
            }),
            virtual_call(BITMAP, "shirazHasGpu", "()Z", &[p(i)]),
            Op(MoveResult { dest: v(9) }),
            Op(IfNez {
                reg: v(9),
                offset: skip(),
            }),
            Op(IGetBoolean {
                dest: v(9),
                object: p(i),
                field: member(BITMAP, "hasAlpha", "Z"),
            }),
            Op(IfEqz {
                reg: v(9),
                offset: skip(),
            }),
            Op(IGetObject {
                dest: v(9),
                object: p(i),
                field: member(BITMAP, "config", CONFIG),
            }),
            Op(IfNe {
                reg1: v(9),
                reg2: v(5),
                offset: skip(),
            }),
            Op(IGetObject {
                dest: v(i),
                object: p(i),
                field: member(BITMAP, "pixels", "[I"),
            }),
        ]);
        for (reg, name) in [(3, "width"), (4, "height"), (6, "density")] {
            let dest = if i == 0 { v(reg) } else { v(9) };
            ops.push(Op(IGet {
                dest,
                object: p(i),
                field: member(BITMAP, name, "I"),
            }));
            if i != 0 {
                ops.push(Op(IfNe {
                    reg1: v(9),
                    reg2: v(reg),
                    offset: skip(),
                }))
            }
        }
    }
    for i in 0..2 {
        ops.extend([
            virtual_call(TRANSFORM, "hasClipRect", "()Z", &[p(3 + i)]),
            Op(MoveResult { dest: v(9) }),
            Op(IfNez {
                reg: v(9),
                offset: skip(),
            }),
            Op(Const16 {
                dest: v(9),
                value: 9,
            }),
            Op(NewArray {
                dest: v(5 + i),
                size_reg: v(9),
                class: "[F".into(),
            }),
            virtual_call(
                TRANSFORM,
                "getMatrix",
                "()Landroid/graphics/Matrix;",
                &[p(3 + i)],
            ),
            Op(MoveResultObject { dest: v(9) }),
            virtual_call(MATRIX, "getValues", "([F)V", &[v(9), v(5 + i)]),
            virtual_call(TRANSFORM, "getAlpha", "()F", &[p(3 + i)]),
            Op(MoveResult { dest: v(7 + i) }),
        ]);
    }
    ops.extend([
        virtual_call(BITMAP, "requireMutable", "()V", &[p(0)]),
        Op(InvokeStaticRange {
            range: RegisterRange::new(v(0), v(8)),
            method: call(NATIVE, "shirazDrawPages", SIGNATURE),
        }),
        Op(MoveResult { dest: v(0) }),
        Op(Return { src: v(0) }),
        Label(skip()),
        Op(Const4 {
            dest: v(0),
            value: 0,
        }),
        Op(Return { src: v(0) }),
    ]);
    let mut m = implementation("shirazDrawPages", DRAW, 10, ops);
    m.modifiers.push(Modifier::Final);
    class.methods.push(m);
}
