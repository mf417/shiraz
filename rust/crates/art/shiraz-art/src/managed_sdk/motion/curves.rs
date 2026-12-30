// SPDX-License-Identifier: GPL-3.0-only
//! Keep validated, immutable interpolation tables private to PathInterpolator.
//! The public sampling API must keep returning independent arrays. A common
//! radio button inflates several identical animated drawables per row.

use super::*;

const CACHE: &str = "Landroid/util/LruCache;";
const KEY: &str = "Landroid/graphics/Path$SampleKey;";
const KEY_SIG: &str = "(D)Ljava/lang/Object;";

// Path.SampleKey snapshots the exact command stream and sampling precision.
// Neither a mutable Path nor a resource ID identifies a particular curve.
pub(super) fn key(class: &mut SmaliClass) {
    let mut ops = vec![
        virtual_call(
            "Ljava/lang/Object;",
            "getClass",
            "()Ljava/lang/Class;",
            &[p(0)],
        ),
        Op(MoveResultObject { dest: v(0) }),
        Op(ConstClass {
            dest: v(1),
            class: PATH.into(),
        }),
        // A subclass can override the sampler independently of the geometry.
        Op(IfNe {
            reg1: v(0),
            reg2: v(1),
            offset: label("uncached"),
        }),
        virtual_call(PATH, "commands", "()[F", &[p(0)]),
        Op(MoveResultObject { dest: v(0) }),
        Op(ArrayLength {
            dest: v(1),
            array: v(0),
        }),
        Op(Const16 {
            dest: v(2),
            value: 64,
        }),
        Op(IfGt {
            reg1: v(1),
            reg2: v(2),
            offset: label("uncached"),
        }),
    ];
    ops.extend(construct(v(1), KEY, "([FD)V", &[v(0), p(1), p(2)]));
    ops.extend([
        Op(ReturnObject { src: v(1) }),
        Label(label("uncached")),
        Op(Const4 {
            dest: v(0),
            value: 0,
        }),
        Op(ReturnObject { src: v(0) }),
    ]);
    let mut key = implementation("shirazCurveKey", KEY_SIG, 3, ops);
    key.modifiers.push(Modifier::Final);
    class.methods.push(key);
}

pub(super) fn extend(class: &mut SmaliClass) -> Result<()> {
    // At most sixteen tables of 8192 doubles each (1 MiB of sample data).
    // LruCache synchronizes publication. A racing miss may compute twice.
    let mut f = field("shirazCurves", CACHE, Modifier::Private);
    f.modifiers.extend([Modifier::Static, Modifier::Final]);
    class.fields.push(f);
    let cache = || member(INTERPOLATOR, "shirazCurves", CACHE);
    let points = || member(INTERPOLATOR, "points", "[D");
    let mut init = vec![Op(Const16 {
        dest: v(0),
        value: 16,
    })];
    init.extend(construct(v(1), CACHE, "(I)V", &[v(0)]));
    init.extend([
        Op(SPutObject {
            src: v(1),
            field: cache(),
        }),
        Op(ReturnVoid),
    ]);
    let mut clinit = implementation("<clinit>", "()V", 2, init);
    clinit.modifiers = vec![Modifier::Static];
    clinit.constructor = true;
    class.methods.push(clinit);

    let ctor = method(class, "<init>", "(Landroid/graphics/Path;)V")?;
    let (sample, args) = ctor
        .ops
        .iter()
        .enumerate()
        .find_map(|(i, op)| match op {
            Op(InvokeVirtual { method, registers })
                if *method == call(PATH, "shirazAnimationPoints", "(D)[D") =>
            {
                Some((i, registers.clone()))
            }
            _ => None,
        })
        .ok_or_else(|| dex_error("missing path interpolation samples"))?;
    let end = ctor
        .ops
        .iter()
        .rposition(|op| matches!(op, Op(ReturnVoid)))
        .ok_or_else(|| dex_error("missing path validation exit"))?;
    // Keep the original constructor's null check, validation and exceptions.
    // Only its successful return can publish an array.
    // Field accesses and non-range calls encode four-bit registers, including
    // the two constructor parameters following our three temporary locals.
    if !(3..=11).contains(&ctor.locals) || sample >= end || args.first() != Some(&p(1)) {
        return Err(dex_error("unsupported path interpolator constructor"));
    }
    let first = ctor.locals as u16;
    let [key, table, scratch] = [v(first), v(first + 1), v(first + 2)];
    ctor.locals += 3;
    ctor.ops.splice(
        end..end,
        [
            Op(IfEqz {
                reg: key.clone(),
                offset: label("done"),
            }),
            Op(IGetObject {
                dest: v(0),
                object: p(0),
                field: points(),
            }),
            Op(ArrayLength {
                dest: v(1),
                array: v(0),
            }),
            Op(Const16 {
                dest: v(2),
                value: 8192,
            }),
            Op(IfGt {
                reg1: v(1),
                reg2: v(2),
                offset: label("done"),
            }),
            virtual_call(
                CACHE,
                "put",
                "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
                &[table.clone(), key.clone(), v(0)],
            ),
            Label(label("done")),
        ],
    );
    ctor.ops.splice(
        sample..sample,
        [
            virtual_call(PATH, "shirazCurveKey", KEY_SIG, &args),
            Op(MoveResultObject { dest: key.clone() }),
            Op(SGetObject {
                dest: table.clone(),
                field: cache(),
            }),
            Op(IfEqz {
                reg: key.clone(),
                offset: label("sample"),
            }),
            virtual_call(
                CACHE,
                "get",
                "(Ljava/lang/Object;)Ljava/lang/Object;",
                &[table, key.clone()],
            ),
            Op(MoveResultObject {
                dest: scratch.clone(),
            }),
            Op(IfEqz {
                reg: scratch.clone(),
                offset: label("miss"),
            }),
            Op(CheckCast {
                dest: scratch.clone(),
                class: "[D".into(),
            }),
            Op(IPutObject {
                src: scratch.clone(),
                object: p(0),
                field: points(),
            }),
            Op(ReturnVoid),
            // On a miss derive both table and key from the same private
            // snapshot, even if the caller mutates its Path during sampling.
            Label(label("miss")),
            Op(NewInstance {
                dest: scratch.clone(),
                class: PATH.into(),
            }),
            Op(InvokeDirect {
                registers: vec![scratch.clone(), p(1)],
                method: call(PATH, "<init>", "(Landroid/graphics/Path;)V"),
            }),
            Op(MoveObject {
                dest: p(1),
                src: scratch,
            }),
            virtual_call(PATH, "shirazCurveKey", KEY_SIG, &args),
            Op(MoveResultObject { dest: key }),
            Label(label("sample")),
        ],
    );
    Ok(())
}
