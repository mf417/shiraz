// SPDX-License-Identifier: GPL-3.0-only
//! Repeated animated-vector targets (for example radio buttons) share an
//! unbound animator prototype. Scope it to the resource owner and the exact
//! theme. Each target, including the first one, gets a fresh animation graph.

use super::super::resources::RESOURCES;
use super::*;

const CACHE: &str = "Landroid/util/LruCache;";
const SOFT: &str = "Ljava/lang/ref/SoftReference;";
const CONTEXT: &str = "Landroid/content/Context;";
const INFLATER: &str = "Landroid/animation/AnimatorInflater;";
const ANIMATOR: &str = "Landroid/animation/Animator;";
const LOAD: &str = "(Landroid/content/Context;I)Landroid/animation/Animator;";

pub(super) fn drawable(class: &mut SmaliClass) -> Result<()> {
    // Limit this to DrawableXml's vector-target loader. Public loads may
    // use arbitrary contexts or custom resources and stay independent.
    let mut found = false;
    for op in class.methods.iter_mut().flat_map(|m| &mut m.ops) {
        if let Op(InvokeStatic { method, .. }) = op
            && *method == call(INFLATER, "loadAnimator", LOAD)
        {
            *method = call(RESOURCES, "shirazVectorTarget", LOAD);
            found = true;
        }
    }
    if !found {
        return Err(dex_error("missing animated vector target loader"));
    }
    Ok(())
}

const KEY_SIG: &str = "(Landroid/content/res/Resources;I)Ljava/lang/Object;";

pub(super) fn theme(class: &mut SmaliClass) {
    // Match the framework's ColorStateList keys. An immutable style
    // sequence allows distinct wrappers with the same theme to share hits.
    let mut ops = vec![
        Op(InvokeDirect {
            registers: vec![p(0)],
            method: call(THEME, "owner", "()Landroid/content/res/Resources;"),
        }),
        Op(MoveResultObject { dest: v(0) }),
        Op(IfNe {
            reg1: v(0),
            reg2: p(1),
            offset: label("skip"),
        }),
        Op(InvokeDirect {
            registers: vec![p(0)],
            method: call(THEME, "sequence", "()[I"),
        }),
        Op(MoveResultObject { dest: v(0) }),
        Op(ArrayLength {
            dest: v(1),
            array: v(0),
        }),
        Op(Const16 {
            dest: v(2),
            value: 128,
        }),
        Op(IfGt {
            reg1: v(1),
            reg2: v(2),
            offset: label("skip"),
        }),
        Op(Const4 {
            dest: v(1),
            value: 0,
        }),
    ];
    ops.extend(construct(
        v(2),
        "Landroid/content/res/Resources$ColorQuery;",
        "(I[IZ)V",
        &[p(2), v(0), v(1)],
    ));
    ops.extend([
        Op(ReturnObject { src: v(2) }),
        Label(label("skip")),
        Op(Const4 {
            dest: v(0),
            value: 0,
        }),
        Op(ReturnObject { src: v(0) }),
    ]);
    let mut key = implementation("shirazVectorKey", KEY_SIG, 3, ops);
    key.modifiers.clear();
    class.methods.push(key);
}

pub(super) fn resources(class: &mut SmaliClass) -> Result<()> {
    let cache = || member(RESOURCES, "shirazVectors", CACHE);
    class
        .fields
        .push(field("shirazVectors", CACHE, Modifier::Private));
    // Drop prototypes on resource configuration changes and close.
    let invalidate = method(class, "clearXmlCache", "()V")?;
    invalidate.locals = invalidate.locals.max(1);
    invalidate.ops.splice(
        ..0,
        [
            Op(Const4 {
                dest: v(0),
                value: 0,
            }),
            Op(IPutObject {
                src: v(0),
                object: p(0),
                field: cache(),
            }),
        ],
    );
    let miss = || label("uncached");
    let load = || static_call(INFLATER, "loadAnimator", LOAD, &[p(0), p(1)]);
    let mut ops = vec![
        virtual_call(
            CONTEXT,
            "getTheme",
            "()Landroid/content/res/Resources$Theme;",
            &[p(0)],
        ),
        Op(MoveResultObject { dest: v(0) }),
        Op(IfEqz {
            reg: v(0),
            offset: miss(),
        }),
        virtual_call(
            CONTEXT,
            "getResources",
            "()Landroid/content/res/Resources;",
            &[p(0)],
        ),
        Op(MoveResultObject { dest: v(1) }),
        // Resources.getDrawable holds its owner for the entire inflation.
        // Never acquire a second resource lock or reuse a foreign theme.
        static_call(
            "Ljava/lang/Thread;",
            "holdsLock",
            "(Ljava/lang/Object;)Z",
            &[v(1)],
        ),
        Op(MoveResult { dest: v(2) }),
        Op(IfEqz {
            reg: v(2),
            offset: miss(),
        }),
        virtual_call(
            "Ljava/lang/Object;",
            "getClass",
            "()Ljava/lang/Class;",
            &[v(1)],
        ),
        Op(MoveResultObject { dest: v(2) }),
        Op(ConstClass {
            dest: v(3),
            class: RESOURCES.into(),
        }),
        Op(IfNe {
            reg1: v(2),
            reg2: v(3),
            offset: miss(),
        }),
        virtual_call(THEME, "shirazVectorKey", KEY_SIG, &[v(0), v(1), p(1)]),
        Op(MoveResultObject { dest: v(2) }),
        Op(IfEqz {
            reg: v(2),
            offset: miss(),
        }),
        Op(IGetObject {
            dest: v(0),
            object: v(1),
            field: cache(),
        }),
        Op(IfNez {
            reg: v(0),
            offset: label("lookup"),
        }),
        Op(Const16 {
            dest: v(3),
            value: 16,
        }),
    ];
    ops.extend(construct(v(0), CACHE, "(I)V", &[v(3)]));
    ops.extend([
        Op(IPutObject {
            src: v(0),
            object: v(1),
            field: cache(),
        }),
        Label(label("lookup")),
        virtual_call(
            CACHE,
            "get",
            "(Ljava/lang/Object;)Ljava/lang/Object;",
            &[v(0), v(2)],
        ),
        Op(MoveResultObject { dest: v(3) }),
        Op(IfEqz {
            reg: v(3),
            offset: label("inflate"),
        }),
        Op(CheckCast {
            dest: v(3),
            class: SOFT.into(),
        }),
        virtual_call(SOFT, "get", "()Ljava/lang/Object;", &[v(3)]),
        Op(MoveResultObject { dest: v(3) }),
        Op(IfEqz {
            reg: v(3),
            offset: label("inflate"),
        }),
        Op(CheckCast {
            dest: v(3),
            class: ANIMATOR.into(),
        }),
        Op(Goto {
            offset: label("clone"),
        }),
        Label(label("inflate")),
        load(),
        Op(MoveResultObject { dest: v(3) }),
    ]);
    ops.extend(construct(v(4), SOFT, "(Ljava/lang/Object;)V", &[v(3)]));
    ops.extend([
        virtual_call(
            CACHE,
            "put",
            "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
            &[v(0), v(2), v(4)],
        ),
        Label(label("clone")),
        virtual_call(ANIMATOR, "clone", "()Landroid/animation/Animator;", &[v(3)]),
        Op(MoveResultObject { dest: v(3) }),
        Op(ReturnObject { src: v(3) }),
        Label(miss()),
        load(),
        Op(MoveResultObject { dest: v(3) }),
        Op(ReturnObject { src: v(3) }),
    ]);
    class
        .methods
        .push(static_method("shirazVectorTarget", LOAD, 5, ops));
    Ok(())
}
