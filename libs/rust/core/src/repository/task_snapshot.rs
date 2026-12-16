use std::time::Duration;

use super::request_hold::expired_holds;
use crate::entity::space_task::{Column, Entity};
use crate::entity::{space_person_request as request, space_request_hold as hold};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Func, Order, Query, SelectStatement};
use sea_orm::{ColumnTrait, DbBackend, Iterable};
use uuid::Uuid;

enum EndFact {
    Agent,
    At,
    Person,
}

pub(super) fn snapshot(
    now: DateTimeWithTimeZone,
    lease: Duration,
    backend: DbBackend,
) -> SelectStatement {
    let active = holding(now);
    let resumed = Column::State
        .eq("waiting")
        .and(Expr::exists(active.clone()).not());
    let end = Expr::expr(Func::coalesce([
        Expr::from(last_end(now, EndFact::At)),
        Expr::col(Column::StateChangedAt),
    ]));
    let state = Expr::case(
        Column::State
            .is_in(["working", "waiting"])
            .and(Expr::exists(active)),
        "waiting",
    )
    .case(Column::State.eq("waiting"), "working")
    .finally(Expr::col(Column::State));
    let mut query = Query::select();
    query.columns(Column::iter().filter(stored_column));
    query
        .expr_as(state.clone(), Column::State)
        .expr_as(
            Expr::case(resumed.clone(), Option::<String>::None)
                .finally(Expr::col(Column::StateReason)),
            Column::StateReason,
        )
        .expr_as(
            Expr::case(resumed.clone(), end.clone()).finally(Expr::col(Column::StateChangedAt)),
            Column::StateChangedAt,
        )
        .expr_as(
            Expr::case(resumed.clone(), Expr::from(last_end(now, EndFact::Person)))
                .finally(Expr::col(Column::StateChangedBy)),
            Column::StateChangedBy,
        )
        .expr_as(
            Expr::case(resumed.clone(), Expr::from(last_end(now, EndFact::Agent)))
                .finally(Expr::col(Column::StateChangedAgentId)),
            Column::StateChangedAgentId,
        )
        .expr_as(
            Expr::case(
                resumed
                    .clone()
                    .and(end.clone().gt(Expr::col(Column::LastActivityAt))),
                end.clone(),
            )
            .finally(Expr::col(Column::LastActivityAt)),
            Column::LastActivityAt,
        )
        .expr_as(
            Expr::case(resumed, deadline(end, lease, backend))
                .finally(Expr::col(Column::ClaimLapsesAt)),
            Column::ClaimLapsesAt,
        )
        .expr_as(
            Expr::case(Expr::expr(state).eq("waiting"), false).finally(Expr::col(Column::Quiet)),
            Column::Quiet,
        )
        .from(Entity)
        .to_owned()
}

fn holding(now: DateTimeWithTimeZone) -> SelectStatement {
    let mut query = linked();
    query
        .expr(Expr::val(1))
        .and_where(request::Column::Status.eq("pending"))
        .and_where(
            request::Column::Id.not_in_subquery(expired_holds(now.with_timezone(&chrono::Utc))),
        )
        .to_owned()
}

fn linked() -> SelectStatement {
    Query::select()
        .from(request::Entity)
        .and_where(
            Expr::col((request::Entity, request::Column::FromTaskId)).equals((Entity, Column::Id)),
        )
        .and_where(
            Expr::col((request::Entity, request::Column::RequesterAgentId))
                .equals((Entity, Column::Holder)),
        )
        .and_where(request::Column::Kind.is_in(["question", "approval"]))
        .and_where(request::Column::Blocking.eq(true))
        .to_owned()
}

fn last_end(now: DateTimeWithTimeZone, fact: EndFact) -> SelectStatement {
    let end = Expr::expr(Func::coalesce([
        Expr::col((request::Entity, request::Column::DecidedAt)),
        Expr::col((hold::Entity, hold::Column::DeadlineAt)),
    ]));
    let field: Expr = match fact {
        EndFact::At => end.clone(),
        EndFact::Person => Func::coalesce([
            Expr::col((request::Entity, request::Column::DecidedBy)),
            Expr::col((hold::Entity, hold::Column::HolderPersonId)),
        ])
        .into(),
        EndFact::Agent => Expr::case(
            request::Column::DecidedChannel.eq("mcp"),
            Expr::col((request::Entity, request::Column::RequesterAgentId)),
        )
        .finally(Option::<Uuid>::None)
        .into(),
    };
    linked()
        .expr(field)
        .left_join(
            hold::Entity,
            Expr::col((hold::Entity, hold::Column::RequestId))
                .equals((request::Entity, request::Column::Id))
                .and(hold::Column::State.eq("held"))
                .and(hold::Column::DeadlineAt.lte(now)),
        )
        .and_where(end.clone().is_not_null())
        .order_by_expr(end, Order::Desc)
        .order_by((request::Entity, request::Column::Id), Order::Desc)
        .limit(1)
        .to_owned()
}

fn deadline(end: Expr, lease: Duration, backend: DbBackend) -> Expr {
    if backend == DbBackend::Postgres {
        end.add(Func::cust(Alias::new("make_interval")).args([
            Expr::val(0),
            Expr::val(0),
            Expr::val(0),
            Expr::val(0),
            Expr::val(0),
            Expr::val(0),
            Expr::val(lease.as_secs_f64()),
        ]))
    } else {
        Func::cust(Alias::new("strftime"))
            .args([
                Expr::val("%Y-%m-%d %H:%M:%f+00:00"),
                end,
                Expr::val(format!("+{} seconds", lease.as_secs_f64())),
            ])
            .into()
    }
}

fn stored_column(column: &Column) -> bool {
    !matches!(
        column,
        Column::State
            | Column::StateReason
            | Column::StateChangedAt
            | Column::StateChangedBy
            | Column::StateChangedAgentId
            | Column::LastActivityAt
            | Column::ClaimLapsesAt
            | Column::Quiet
    )
}
