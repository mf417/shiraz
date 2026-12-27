// SPDX-License-Identifier: GPL-3.0-only
//! Restore the manifest's URI constraints before calling IntentFilter.match.
//! Keep the existing unsupported-data exception for unrecognized attributes.

use super::{application::PACKAGES, dex::*, dex_error};
use crate::Result;
use smali::smali_ops::{DexOp::*, RegisterRange, SmaliRegister, p, v};
use smali::types::{
    Modifier, SmaliClass, SmaliMethod,
    SmaliOp::{self, Label, Op},
};

const FILTER: &str = "Landroid/content/IntentFilter;";
const STRING: &str = "Ljava/lang/String;";
const PROPS: &str = "Ljava/util/Properties;";
const STR_STR: &str = "(Ljava/lang/String;)Ljava/lang/String;";
const ADD: &str = "(Ljava/lang/String;Landroid/content/IntentFilter;)Z";

pub(super) fn extend(class: &mut SmaliClass) -> Result<()> {
    let mut matched = false;
    for m in &mut class.methods {
        if matches!(
            m.name.as_str(),
            "queryActivityComponents" | "queryIntentContentProviders" | "queryIntentServices"
        ) && m
            .signature
            .to_jni()
            .starts_with("(Landroid/content/Intent;I")
        {
            instrument(m)?;
            matched = true;
        }
    }
    if matched {
        class.methods.push(apply_rules());
    }
    Ok(())
}

fn instrument(m: &mut SmaliMethod) -> Result<()> {
    let (index, key, filter) = m
        .ops
        .windows(3)
        .enumerate()
        .find_map(|(i, ops)| match ops {
            [
                Op(MoveResultObject { dest: key }),
                Op(NewInstance { dest, class }),
                Op(InvokeDirect { method, .. }),
            ] if class == FILTER && method.class == FILTER && method.name == "<init>" => {
                Some((i + 3, key.clone(), dest.clone()))
            }
            _ => None,
        })
        .ok_or_else(|| dex_error("missing intent filter constructor"))?;
    let check = m.ops.iter().position(|op| matches!(op,
        Op(ConstString { value, .. } | ConstStringJumbo { value, .. }) if value == "unsupported"
    )).ok_or_else(|| dex_error("missing filter data check"))?;
    let (branch, ok) = m
        .ops
        .windows(3)
        .enumerate()
        .skip(check)
        .find_map(|(i, ops)| match ops {
            [
                Op(InvokeDirect { method, .. }),
                Op(MoveResult { dest }),
                Op(IfEqz { reg, offset }),
            ] if method.name == "bool" && method.class == PACKAGES && reg == dest => {
                Some((i + 2, offset.clone()))
            }
            _ => None,
        })
        .ok_or_else(|| dex_error("unrecognized filter data check"))?;
    // The existing methods have high register numbers. Reserve three
    // consecutive locals for invoke-range, then reuse the first for its result.
    if index >= check || !(16..=253).contains(&m.locals) {
        return Err(dex_error("unrecognized intent query layout"));
    }
    let first = m.locals as u16;
    m.locals += 3;
    m.ops.insert(
        branch,
        Op(IfNez {
            reg: v(first),
            offset: ok,
        }),
    );
    m.ops.splice(
        index..index,
        [
            Op(MoveObjectFrom16 {
                dest: v(first),
                src: p(0),
            }),
            Op(MoveObjectFrom16 {
                dest: v(first + 1),
                src: key,
            }),
            Op(MoveObjectFrom16 {
                dest: v(first + 2),
                src: filter,
            }),
            Op(InvokeDirectRange {
                range: RegisterRange::Span {
                    start: v(first),
                    end: v(first + 2),
                },
                method: call(PACKAGES, "shirazFilterData", ADD),
            }),
            Op(MoveResult { dest: v(first) }),
        ],
    );
    Ok(())
}

fn key(base: SmaliRegister, field: &str) -> [SmaliOp; 3] {
    [
        literal(v(6), field),
        virtual_call(STRING, "concat", STR_STR, &[base, v(6)]),
        Op(MoveResultObject { dest: v(6) }),
    ]
}

fn property(field: &str, dest: SmaliRegister) -> Vec<SmaliOp> {
    let mut ops = Vec::from(key(v(3), field));
    ops.extend([
        virtual_call(PROPS, "getProperty", STR_STR, &[v(0), v(6)]),
        Op(MoveResultObject { dest }),
    ]);
    ops
}

fn integer(dest: SmaliRegister) -> [SmaliOp; 3] {
    [
        Op(Const4 {
            dest: v(7),
            value: 0,
        }),
        Op(InvokeDirect {
            registers: vec![p(0), v(6), v(7)],
            method: call(PACKAGES, "integer", "(Ljava/lang/String;I)I"),
        }),
        Op(MoveResult { dest }),
    ]
}

fn apply_rules() -> SmaliMethod {
    // v0 properties, v1 count, v2 index, v3 rule key, v4 host/path/part,
    // v5 port/pattern, v6 and v7 scratch. Missing URI data returns false.
    let mut ops = Vec::from(key(p(1), "uri.count"));
    ops.extend(integer(v(1)));
    ops.extend([
        Op(IfLez {
            reg: v(1),
            offset: label("absent"),
        }),
        Op(Const16 {
            dest: v(7),
            value: 1024,
        }),
        Op(IfGt {
            reg1: v(1),
            reg2: v(7),
            offset: label("absent"),
        }),
        Op(IGetObject {
            dest: v(0),
            object: p(0),
            field: member(PACKAGES, "values", PROPS),
        }),
        Op(Const4 {
            dest: v(2),
            value: 0,
        }),
        Label(label("next")),
    ]);
    ops.extend(key(p(1), "uri."));
    ops.extend([
        static_call(
            "Ljava/lang/Integer;",
            "toString",
            "(I)Ljava/lang/String;",
            &[v(2)],
        ),
        Op(MoveResultObject { dest: v(3) }),
        virtual_call(STRING, "concat", STR_STR, &[v(6), v(3)]),
        Op(MoveResultObject { dest: v(3) }),
    ]);
    ops.extend(property(".host", v(4)));
    ops.push(Op(IfEqz {
        reg: v(4),
        offset: label("pattern"),
    }));
    ops.extend(property(".port", v(5)));
    ops.extend([
        virtual_call(
            FILTER,
            "addDataAuthority",
            "(Ljava/lang/String;Ljava/lang/String;)V",
            &[p(2), v(4), v(5)],
        ),
        Op(Goto {
            offset: label("advance"),
        }),
        Label(label("pattern")),
    ]);
    ops.extend(key(v(3), ".pattern"));
    ops.extend(integer(v(5)));
    ops.extend(property(".path", v(4)));
    ops.extend([
        Op(IfEqz {
            reg: v(4),
            offset: label("part"),
        }),
        virtual_call(
            FILTER,
            "addDataPath",
            "(Ljava/lang/String;I)V",
            &[p(2), v(4), v(5)],
        ),
        Op(Goto {
            offset: label("advance"),
        }),
        Label(label("part")),
    ]);
    ops.extend(key(v(3), ".part"));
    ops.extend([
        Op(InvokeDirect {
            registers: vec![p(0), v(6)],
            method: call(PACKAGES, "required", STR_STR),
        }),
        Op(MoveResultObject { dest: v(4) }),
        virtual_call(
            FILTER,
            "addDataSchemeSpecificPart",
            "(Ljava/lang/String;I)V",
            &[p(2), v(4), v(5)],
        ),
        Label(label("advance")),
        Op(AddIntLit8 {
            dest: v(2),
            src: v(2),
            literal: 1,
        }),
        Op(IfLt {
            reg1: v(2),
            reg2: v(1),
            offset: label("next"),
        }),
        Op(Const4 {
            dest: v(0),
            value: 1,
        }),
        Op(Return { src: v(0) }),
        Label(label("absent")),
        Op(Const4 {
            dest: v(0),
            value: 0,
        }),
        Op(Return { src: v(0) }),
    ]);
    let mut helper = implementation("shirazFilterData", ADD, 8, ops);
    helper.modifiers = vec![Modifier::Private];
    helper
}
