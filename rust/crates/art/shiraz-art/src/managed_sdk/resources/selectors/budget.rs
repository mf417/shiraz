// SPDX-License-Identifier: GPL-3.0-only
//! A selector item can resolve to another selector through a theme. Bound
//! the total number of fallback decodes per lookup, including cycles. Keep
//! the budget on the calling thread, outside any resource manager locks.

use super::*;

const LOCAL: &str = "Ljava/lang/ThreadLocal;";
const COUNTER: &str = "Ljava/util/concurrent/atomic/AtomicInteger;";
const FIELD: &str = "shirazColorBudget";

pub(super) fn install(resources: &mut SmaliClass) -> bool {
    let Ok(init) = method(resources, "<clinit>", "()V") else {
        return false;
    };
    init.locals = init.locals.max(1);
    let [new, construct_local] = construct(v(0), LOCAL, "()V", &[]);
    init.ops.splice(
        0..0,
        [
            new,
            construct_local,
            Op(SPutObject {
                src: v(0),
                field: member(RESOURCES, FIELD, LOCAL),
            }),
        ],
    );
    let mut budget = field(FIELD, LOCAL, Modifier::Private);
    budget.modifiers.extend([Modifier::Static, Modifier::Final]);
    resources.fields.push(budget);

    let decode = || {
        static_call(
            DRAWABLE,
            "shirazSelector",
            SELECT,
            &[p(0), p(1), p(2), p(3)],
        )
    };
    let remove = || virtual_call(LOCAL, "remove", "()V", &[v(0)]);
    let mut ops = vec![
        Op(SGetObject {
            dest: v(0),
            field: member(RESOURCES, FIELD, LOCAL),
        }),
        virtual_call(LOCAL, "get", "()Ljava/lang/Object;", &[v(0)]),
        Op(MoveResultObject { dest: v(1) }),
        Op(IfNez {
            reg: v(1),
            offset: label("nested"),
        }),
        Op(Const16 {
            dest: v(2),
            value: 31,
        }),
    ];
    ops.extend(construct(v(1), COUNTER, "(I)V", &[v(2)]));
    ops.extend([
        virtual_call(LOCAL, "set", "(Ljava/lang/Object;)V", &[v(0), v(1)]),
        Label(label("start")),
        decode(),
        Op(MoveResultObject { dest: v(1) }),
        Label(label("end")),
        remove(),
        Op(ReturnObject { src: v(1) }),
        Label(label("failed")),
        Op(MoveException { dest: v(1) }),
        remove(),
        Op(Throw { src: v(1) }),
        Label(label("nested")),
        Op(CheckCast {
            dest: v(1),
            class: COUNTER.into(),
        }),
        virtual_call(COUNTER, "decrementAndGet", "()I", &[v(1)]),
        Op(MoveResult { dest: v(2) }),
        Op(IfLtz {
            reg: v(2),
            offset: label("limit"),
        }),
        decode(),
        Op(MoveResultObject { dest: v(1) }),
        Op(ReturnObject { src: v(1) }),
        Label(label("limit")),
        Op(Throw { src: p(3) }),
        SmaliOp::Catch(CatchDirective::CatchAll {
            try_range: TryRange {
                start: label("start"),
                end: label("end"),
            },
            handler: label("failed"),
        }),
    ]);
    let mut m = implementation("shirazBoundedSelector", SELECT, 3, ops);
    m.modifiers = vec![Modifier::Private, Modifier::Static];
    resources.methods.push(m);
    true
}
