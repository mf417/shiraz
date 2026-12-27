// SPDX-License-Identifier: GPL-3.0-only
//! A selector state is identified by its compiled resource ID. Applications
//! can declare boolean states with names other than "state_*", and resource
//! optimizers can remove their names altogether. The existing native decoder
//! rejects these before it returns any entries. Retry only that specific
//! failure, reusing the framework's bounded binary XML and value resolution.

mod budget;

use super::RESOURCES;
use crate::managed_sdk::{dex::*, xml::DRAWABLE};
use smali::smali_ops::{DexOp::*, p, v};
use smali::types::{
    CatchDirective, Modifier, SmaliClass, SmaliMethod,
    SmaliOp::{self, Label, Op},
    TryRange,
};

const EXCEPTION: &str = "Ljava/lang/UnsupportedOperationException;";
const PARSER: &str = "Lshiraz/runtime/CompiledXmlParser;";
const NODE: &str = "Lshiraz/runtime/BinaryXml$Node;";
const ATTR: &str = "Lshiraz/runtime/BinaryXml$Attribute;";
const VALUE: &str = "Lshiraz/runtime/BinaryXml$Value;";
const COLORS: &str = "Landroid/content/res/ColorStateList;";
const LIST: &str = "Ljava/util/List;";
const LOAD: &str = "(ILandroid/content/res/Resources$Theme;Z)Landroid/content/res/ColorStateList;";
const SELECT: &str = "(Landroid/content/res/Resources;ILandroid/content/res/Resources$Theme;Ljava/lang/UnsupportedOperationException;)Landroid/content/res/ColorStateList;";
const STATES: &str = "(Lshiraz/runtime/BinaryXml$Node;Ljava/lang/UnsupportedOperationException;)[I";
const COLOR: &str = "(Lshiraz/runtime/BinaryXml$Node;)I";

pub(in crate::managed_sdk) fn extend(classes: &mut [SmaliClass]) {
    let Some(xml) = classes
        .iter_mut()
        .find(|c| c.name.as_jni_type() == DRAWABLE)
    else {
        return;
    };
    if !["decimal", "colors"]
        .iter()
        .all(|n| xml.methods.iter().any(|m| m.name == *n))
    {
        return;
    }
    xml.methods.extend([selector(), states(), color()]);
    let Some(resources) = classes
        .iter_mut()
        .find(|c| c.name.as_jni_type() == RESOURCES)
    else {
        return;
    };
    if !budget::install(resources) {
        return;
    }
    let Ok(native) = method(resources, "loadColors", LOAD) else {
        return;
    };
    native.name = "shirazLoadColors".into();
    let mut wrapper = implementation(
        "loadColors",
        LOAD,
        2,
        vec![
            Label(label("start")),
            Op(InvokeDirect {
                method: call(RESOURCES, "shirazLoadColors", LOAD),
                registers: vec![p(0), p(1), p(2), p(3)],
            }),
            Op(MoveResultObject { dest: v(0) }),
            Label(label("end")),
            Op(ReturnObject { src: v(0) }),
            Label(label("unsupported")),
            Op(MoveException { dest: v(0) }),
            virtual_call(EXCEPTION, "getMessage", "()Ljava/lang/String;", &[v(0)]),
            Op(MoveResultObject { dest: v(1) }),
            literal(p(3), "Unsupported color selector item attribute"),
            virtual_call(
                "Ljava/lang/String;",
                "equals",
                "(Ljava/lang/Object;)Z",
                &[p(3), v(1)],
            ),
            Op(MoveResult { dest: v(1) }),
            Op(IfEqz {
                reg: v(1),
                offset: label("error"),
            }),
            static_call(
                RESOURCES,
                "shirazBoundedSelector",
                SELECT,
                &[p(0), p(1), p(2), v(0)],
            ),
            Op(MoveResultObject { dest: v(1) }),
            Op(ReturnObject { src: v(1) }),
            Label(label("error")),
            Op(Throw { src: v(0) }),
            SmaliOp::Catch(CatchDirective::Catch {
                exception: EXCEPTION.into(),
                try_range: TryRange {
                    start: label("start"),
                    end: label("end"),
                },
                handler: label("unsupported"),
            }),
        ],
    );
    wrapper.modifiers = vec![Modifier::Private];
    resources.methods.push(wrapper);
}

/// Validate the complete tree and the same per-item bounds as nativeColorList.
/// v0 is the loader, v1 the items, v2 the count, v3/v4 the result arrays.
fn selector() -> SmaliMethod {
    let mut ops = Vec::from(construct(
        v(0),
        DRAWABLE,
        "(Landroid/content/res/Resources;Landroid/content/res/Resources$Theme;)V",
        &[p(0), p(2)],
    ));
    ops.extend([
        virtual_call(
            RESOURCES,
            "getXml",
            "(I)Landroid/content/res/XmlResourceParser;",
            &[p(0), p(1)],
        ),
        Op(MoveResultObject { dest: v(1) }),
        Op(CheckCast {
            dest: v(1),
            class: PARSER.into(),
        }),
        virtual_call(PARSER, "next", "()I", &[v(1)]),
        virtual_call(
            PARSER,
            "shirazNode",
            "()Lshiraz/runtime/BinaryXml$Node;",
            &[v(1)],
        ),
        Op(MoveResultObject { dest: v(2) }),
        virtual_call(PARSER, "close", "()V", &[v(1)]),
        Op(IfEqz {
            reg: v(2),
            offset: label("invalid"),
        }),
    ]);
    ops.extend(expect_node(2, "selector"));
    ops.extend([
        Op(IGetObject {
            dest: v(1),
            object: v(2),
            field: member(NODE, "children", LIST),
        }),
        interface_call(LIST, "size", "()I", &[v(1)]),
        Op(MoveResult { dest: v(2) }),
        Op(IfLez {
            reg: v(2),
            offset: label("invalid"),
        }),
        Op(Const16 {
            dest: v(3),
            value: 4096,
        }),
        Op(IfGt {
            reg1: v(2),
            reg2: v(3),
            offset: label("invalid"),
        }),
        Op(NewArray {
            dest: v(3),
            size_reg: v(2),
            class: "[[I".into(),
        }),
        Op(NewArray {
            dest: v(4),
            size_reg: v(2),
            class: "[I".into(),
        }),
        Op(Const4 {
            dest: v(5),
            value: 0,
        }),
        Label(label("item")),
        Op(IfGe {
            reg1: v(5),
            reg2: v(2),
            offset: label("end"),
        }),
        interface_call(LIST, "get", "(I)Ljava/lang/Object;", &[v(1), v(5)]),
        Op(MoveResultObject { dest: v(6) }),
        Op(CheckCast {
            dest: v(6),
            class: NODE.into(),
        }),
    ]);
    ops.extend(expect_node(6, "item"));
    ops.extend([
        Op(IGetObject {
            dest: v(7),
            object: v(6),
            field: member(NODE, "children", LIST),
        }),
        interface_call(LIST, "isEmpty", "()Z", &[v(7)]),
        Op(MoveResult { dest: v(7) }),
        Op(IfEqz {
            reg: v(7),
            offset: label("invalid"),
        }),
        static_call(DRAWABLE, "shirazStates", STATES, &[v(6), p(3)]),
        Op(MoveResultObject { dest: v(7) }),
        Op(APutObject {
            src: v(7),
            array: v(3),
            index: v(5),
        }),
        Op(InvokeDirect {
            method: call(DRAWABLE, "shirazItemColor", COLOR),
            registers: vec![v(0), v(6)],
        }),
        Op(MoveResult { dest: v(7) }),
        Op(APut {
            src: v(7),
            array: v(4),
            index: v(5),
        }),
        Op(AddIntLit8 {
            dest: v(5),
            src: v(5),
            literal: 1,
        }),
        Op(Goto {
            offset: label("item"),
        }),
        Label(label("end")),
    ]);
    ops.extend(construct(v(0), COLORS, "([[I[I)V", &[v(3), v(4)]));
    ops.extend([
        Op(ReturnObject { src: v(0) }),
        Label(label("invalid")),
        Op(Throw { src: p(3) }),
    ]);
    let mut m = implementation("shirazSelector", SELECT, 9, ops);
    m.modifiers.push(Modifier::Static);
    m
}

fn expect_node(index: u16, name: &str) -> [SmaliOp; 5] {
    [
        Op(IGetObject {
            dest: v(7),
            object: v(index),
            field: member(NODE, "name", "Ljava/lang/String;"),
        }),
        literal(v(8), name),
        virtual_call(
            "Ljava/lang/String;",
            "equals",
            "(Ljava/lang/Object;)Z",
            &[v(8), v(7)],
        ),
        Op(MoveResult { dest: v(7) }),
        Op(IfEqz {
            reg: v(7),
            offset: label("invalid"),
        }),
    ]
}

/// Keep declaration order and sign (required vs forbidden). Never ignore
/// an unknown non-boolean predicate since that would broaden the match.
fn states() -> SmaliMethod {
    const ATTR_COLOR: i32 = 0x010101a5;
    const ATTR_ALPHA: i32 = 0x0101031f;
    let mut m = implementation(
        "shirazStates",
        STATES,
        9,
        vec![
            Op(IGetObject {
                dest: v(0),
                object: p(0),
                field: member(NODE, "attributes", LIST),
            }),
            interface_call(LIST, "size", "()I", &[v(0)]),
            Op(MoveResult { dest: v(1) }),
            Op(Const16 {
                dest: v(2),
                value: 64,
            }),
            Op(IfGt {
                reg1: v(1),
                reg2: v(2),
                offset: label("invalid"),
            }),
            Op(NewArray {
                dest: v(2),
                size_reg: v(1),
                class: "[I".into(),
            }),
            Op(Const4 {
                dest: v(3),
                value: 0,
            }),
            Op(Const4 {
                dest: v(4),
                value: 0,
            }),
            Label(label("attribute")),
            Op(IfGe {
                reg1: v(3),
                reg2: v(1),
                offset: label("end"),
            }),
            interface_call(LIST, "get", "(I)Ljava/lang/Object;", &[v(0), v(3)]),
            Op(MoveResultObject { dest: v(5) }),
            Op(CheckCast {
                dest: v(5),
                class: ATTR.into(),
            }),
            Op(IGet {
                dest: v(6),
                object: v(5),
                field: member(ATTR, "resourceId", "I"),
            }),
            Op(IfLez {
                reg: v(6),
                offset: label("invalid"),
            }),
            Op(Const {
                dest: v(7),
                value: ATTR_COLOR,
            }),
            Op(IfEq {
                reg1: v(6),
                reg2: v(7),
                offset: label("next"),
            }),
            Op(Const {
                dest: v(7),
                value: ATTR_ALPHA,
            }),
            Op(IfEq {
                reg1: v(6),
                reg2: v(7),
                offset: label("next"),
            }),
            Op(IGetObject {
                dest: v(5),
                object: v(5),
                field: member(ATTR, "value", VALUE),
            }),
            Op(IGet {
                dest: v(7),
                object: v(5),
                field: member(VALUE, "type", "I"),
            }),
            Op(Const16 {
                dest: v(8),
                value: 18,
            }),
            Op(IfNe {
                reg1: v(7),
                reg2: v(8),
                offset: label("invalid"),
            }),
            Op(IGet {
                dest: v(7),
                object: v(5),
                field: member(VALUE, "data", "I"),
            }),
            Op(IfNez {
                reg: v(7),
                offset: label("positive"),
            }),
            Op(NegInt {
                dest: v(6),
                src: v(6),
            }),
            Label(label("positive")),
            Op(APut {
                src: v(6),
                array: v(2),
                index: v(4),
            }),
            Op(AddIntLit8 {
                dest: v(4),
                src: v(4),
                literal: 1,
            }),
            Label(label("next")),
            Op(AddIntLit8 {
                dest: v(3),
                src: v(3),
                literal: 1,
            }),
            Op(Goto {
                offset: label("attribute"),
            }),
            Label(label("end")),
            static_call("Ljava/util/Arrays;", "copyOf", "([II)[I", &[v(2), v(4)]),
            Op(MoveResultObject { dest: v(0) }),
            Op(ReturnObject { src: v(0) }),
            Label(label("invalid")),
            Op(Throw { src: p(1) }),
        ],
    );
    m.modifiers = vec![Modifier::Private, Modifier::Static];
    m
}

/// Use the same theme, reference and nested state-list resolution as a
/// drawable. Multiply the original alpha by the per-item opacity.
fn color() -> SmaliMethod {
    let mut m = implementation(
        "shirazItemColor",
        COLOR,
        4,
        vec![
            literal(v(0), "color"),
            virtual_call(
                NODE,
                "android",
                "(Ljava/lang/String;)Lshiraz/runtime/BinaryXml$Value;",
                &[p(1), v(0)],
            ),
            Op(MoveResultObject { dest: v(0) }),
            Op(InvokeDirect {
                method: call(
                    DRAWABLE,
                    "colors",
                    "(Lshiraz/runtime/BinaryXml$Value;)Landroid/content/res/ColorStateList;",
                ),
                registers: vec![p(0), v(0)],
            }),
            Op(MoveResultObject { dest: v(0) }),
            virtual_call(COLORS, "getDefaultColor", "()I", &[v(0)]),
            Op(MoveResult { dest: v(0) }),
            literal(v(1), "alpha"),
            Op(Const {
                dest: v(2),
                value: 1.0_f32.to_bits() as i32,
            }),
            Op(InvokeDirect {
                method: call(
                    DRAWABLE,
                    "decimal",
                    "(Lshiraz/runtime/BinaryXml$Node;Ljava/lang/String;F)F",
                ),
                registers: vec![p(0), p(1), v(1), v(2)],
            }),
            Op(MoveResult { dest: v(1) }),
            Op(UshrIntLit8 {
                dest: v(2),
                src: v(0),
                literal: 24,
            }),
            Op(IntToFloat {
                dest: v(2),
                src: v(2),
            }),
            Op(MulFloat {
                dest: v(2),
                src1: v(1),
                src2: v(2),
            }),
            static_call("Ljava/lang/Math;", "round", "(F)I", &[v(2)]),
            Op(MoveResult { dest: v(2) }),
            Op(Const4 {
                dest: v(3),
                value: 0,
            }),
            static_call("Ljava/lang/Math;", "max", "(II)I", &[v(2), v(3)]),
            Op(MoveResult { dest: v(2) }),
            Op(Const16 {
                dest: v(3),
                value: 255,
            }),
            static_call("Ljava/lang/Math;", "min", "(II)I", &[v(2), v(3)]),
            Op(MoveResult { dest: v(2) }),
            Op(ShlIntLit8 {
                dest: v(2),
                src: v(2),
                literal: 24,
            }),
            Op(Const {
                dest: v(3),
                value: 0x00ff_ffff,
            }),
            Op(AndInt {
                dest: v(0),
                src1: v(0),
                src2: v(3),
            }),
            Op(OrInt {
                dest: v(0),
                src1: v(0),
                src2: v(2),
            }),
            Op(Return { src: v(0) }),
        ],
    );
    m.modifiers = vec![Modifier::Private];
    m
}
