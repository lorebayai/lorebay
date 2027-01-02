use std::time::Duration;

use super::request_hold::{
    PickDeadlines, effective_request_status, expired_holds, is_not_erased_question,
};
use crate::entity::space_task::{Column, Entity};
use crate::entity::space_task_result as result;
use crate::entity::{space_person_request as request, space_request_hold as hold};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Func, Order, Query, SelectStatement, SimpleExpr};
use sea_orm::{ColumnTrait, Condition, DbBackend, Iterable};
use uuid::Uuid;

enum EndFact {
    Agent,
    At,
    LeaseMillis,
    LeaseStart,
    Person,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SnapshotTimes {
    Resume,
    WaitAndResume,
}

pub(super) fn snapshot(
    now: DateTimeWithTimeZone,
    lease: Duration,
    backend: DbBackend,
    picks: &PickDeadlines,
    times: SnapshotTimes,
) -> SelectStatement {
    let active = Expr::exists(holding(now, picks));
    let resumed = Column::State.eq("waiting").and(active.clone().not());
    let end = Expr::expr(Func::coalesce([
        Expr::from(last_end(now, EndFact::At, backend, picks)),
        Expr::col(Column::StateChangedAt),
    ]));
    let state = Expr::case(
        Column::State.is_in(["working", "waiting"]).and(active),
        "waiting",
    )
    .case(Column::State.eq("waiting"), "working")
    .finally(Expr::col(Column::State));
    let waiting = Expr::expr(state.clone()).eq("waiting");
    let mut query = Query::select();
    query.columns(Column::iter().filter(stored_column));
    query.expr_as(
        state_changed_at(
            (now, picks, times),
            (resumed.clone(), waiting.clone()),
            end.clone(),
        ),
        Column::StateChangedAt,
    );
    project_resumed_facts(&mut query, resumed.clone(), now, backend, picks);
    project_lease(
        &mut query,
        resumed.clone(),
        waiting.clone(),
        (now, lease, backend),
        picks,
    );
    query
        .expr_as(state.clone(), Column::State)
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
            Expr::case(waiting, false).finally(Expr::col(Column::Quiet)),
            Column::Quiet,
        )
        .from(Entity)
        .to_owned()
}

fn project_resumed_facts(
    query: &mut SelectStatement,
    resumed: Expr,
    now: DateTimeWithTimeZone,
    backend: DbBackend,
    picks: &PickDeadlines,
) {
    let resumed_values: [(Column, Expr); 3] = [
        (Column::StateReason, Expr::val(Option::<String>::None)),
        (
            Column::StateChangedBy,
            last_end(now, EndFact::Person, backend, picks).into(),
        ),
        (
            Column::StateChangedAgentId,
            last_end(now, EndFact::Agent, backend, picks).into(),
        ),
    ];
    for (column, field) in resumed_values {
        query.expr_as(
            Expr::case(resumed.clone(), field).finally(Expr::col(column)),
            column,
        );
    }
}

fn state_changed_at(
    (now, picks, times): (DateTimeWithTimeZone, &PickDeadlines, SnapshotTimes),
    (resumed, waiting): (Expr, Expr),
    end: Expr,
) -> Expr {
    let stored_change = Expr::col(Column::StateChangedAt);
    let mut changed_at = Expr::case(resumed, end);
    if times == SnapshotTimes::WaitAndResume {
        let reopened = Expr::from(reopened_wait(now, picks));
        let covered = Expr::exists(blocking_before(now, picks, reopened.clone()));
        changed_at = changed_at.case(
            waiting.and(
                Column::State.eq("working").or(reopened
                    .clone()
                    .gt(stored_change.clone())
                    .and(covered.not())),
            ),
            Func::coalesce([reopened, stored_change.clone()]),
        );
    }
    changed_at.finally(stored_change).into()
}

fn project_lease(
    query: &mut SelectStatement,
    resumed: Expr,
    waiting: Expr,
    (now, lease, backend): (DateTimeWithTimeZone, Duration, DbBackend),
    picks: &PickDeadlines,
) {
    let start = Expr::expr(Func::coalesce([
        Expr::from(last_end(now, EndFact::LeaseStart, backend, picks)),
        Expr::col(Column::StateChangedAt),
    ]));
    for (column, value) in [
        (Column::ClaimLeaseStartedAt, start.clone()),
        (
            Column::ClaimLapsesAt,
            deadline(
                start,
                Func::coalesce([
                    Expr::from(last_end(now, EndFact::LeaseMillis, backend, picks)).div(1000.0),
                    Expr::val(lease.as_secs_f64()),
                ])
                .into(),
                backend,
            ),
        ),
    ] {
        query.expr_as(
            Expr::case(waiting.clone(), Option::<DateTimeWithTimeZone>::None)
                .case(resumed.clone(), value)
                .finally(Expr::col(column)),
            column,
        );
    }
}

pub(super) fn holding_from(now: DateTimeWithTimeZone, picks: &PickDeadlines) -> SelectStatement {
    let mut query = linked();
    query
        .and_where(effective_request_status(now.to_utc(), picks).eq("pending"))
        // A due Not me closes an answer its task has moved past, so the task waits on nothing.
        .and_where(not_superseded_not_me())
        .to_owned()
}

pub(super) fn not_superseded_not_me() -> SimpleExpr {
    Expr::col((request::Entity, request::Column::Status))
        .ne("resolved")
        .or(Expr::col((request::Entity, request::Column::TargetVersion))
            .gte(Expr::col((Entity, Column::ResultRevision)))
            .and(Expr::exists(finished_since_answer()).not()))
}

fn holding(now: DateTimeWithTimeZone, picks: &PickDeadlines) -> SelectStatement {
    holding_from(now, picks).expr(Expr::val(1)).to_owned()
}

fn finished_since_answer() -> SelectStatement {
    Query::select()
        .expr(Expr::val(1))
        .from(result::Entity)
        .and_where(Expr::col((result::Entity, result::Column::TaskId)).equals((Entity, Column::Id)))
        .and_where(result::Column::CheckpointId.is_null())
        .and_where(result::Column::Version.gt(0))
        .and_where(
            Expr::col((result::Entity, result::Column::CreatedAt))
                .gte(Expr::col((request::Entity, request::Column::DecidedAt))),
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

fn reopened_wait(now: DateTimeWithTimeZone, picks: &PickDeadlines) -> SelectStatement {
    let deadline = Expr::expr(picks.deadline_sql());
    linked()
        .expr(deadline.clone())
        .inner_join(
            hold::Entity,
            Expr::col((hold::Entity, hold::Column::RequestId))
                .equals((request::Entity, request::Column::Id)),
        )
        .and_where(request::Column::Status.eq("resolved"))
        .and_where(request::Column::TakeOptionId.is_null())
        .and_where(hold::Column::State.eq("held"))
        .and_where(hold::Column::Kind.eq("not_me"))
        .and_where(deadline.clone().lte(now))
        .order_by_expr(deadline, Order::Asc)
        .limit(1)
        .to_owned()
}

fn blocking_before(
    now: DateTimeWithTimeZone,
    picks: &PickDeadlines,
    reopened: Expr,
) -> SelectStatement {
    // A pick and reopening at the same deadline leave no gap.
    let picked = expired_holds(now.to_utc(), picks, "pick")
        .and_where(Expr::expr(picks.deadline_sql()).lt(reopened.clone()))
        .to_owned();
    linked()
        .expr(Expr::val(1))
        .and_where(Expr::col((request::Entity, request::Column::CreatedAt)).lt(reopened.clone()))
        .cond_where(
            Condition::any()
                .add(
                    request::Column::Status.eq("pending").and(
                        request::Column::HostKind
                            .is_not_null()
                            .or(request::Column::Id.not_in_subquery(picked)),
                    ),
                )
                .add(Expr::col((request::Entity, request::Column::DecidedAt)).gte(reopened)),
        )
        .to_owned()
}

fn last_end_field(fact: EndFact, end: &Expr, lease_start: Expr) -> Expr {
    match fact {
        EndFact::At => end.clone(),
        EndFact::LeaseStart => lease_start,
        EndFact::LeaseMillis => Expr::col((hold::Entity, hold::Column::ResumeLeaseMs)),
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
    }
}

fn last_end(
    now: DateTimeWithTimeZone,
    fact: EndFact,
    backend: DbBackend,
    picks: &PickDeadlines,
) -> SelectStatement {
    let pick_deadline = Expr::expr(picks.deadline_sql());
    let end = Expr::expr(Func::coalesce([
        Expr::col((request::Entity, request::Column::DecidedAt)),
        pick_deadline.clone(),
    ]));
    let lease_start: Expr = Expr::case(
        Expr::col((hold::Entity, hold::Column::Id)).is_not_null(),
        app_resume_time(end.clone(), backend),
    )
    .finally(end.clone())
    .into();
    let sort_time = if backend == DbBackend::Sqlite {
        sqlite_epoch(lease_start.clone())
    } else {
        lease_start.clone()
    };
    let field = last_end_field(fact, &end, lease_start);
    linked()
        .expr(field)
        .left_join(
            hold::Entity,
            Expr::col((hold::Entity, hold::Column::RequestId))
                .equals((request::Entity, request::Column::Id))
                .and(
                    hold::Column::State
                        .eq("held")
                        .and(request::Column::HostKind.is_null())
                        .and(is_not_erased_question())
                        .and(pick_deadline.lte(now))
                        .or(hold::Column::State.eq("settled").and(
                            Expr::col((request::Entity, request::Column::ResolutionOptionId))
                                .equals((hold::Entity, hold::Column::OptionId)),
                        ))
                        .and(hold::Column::Kind.eq("pick")),
                ),
        )
        .and_where(end.clone().is_not_null())
        // A due Not me has reopened the request, so it ended no wait.
        .and_where(request::Column::Id.not_in_subquery(expired_holds(
            now.to_utc(),
            picks,
            "not_me",
        )))
        .order_by_expr(sort_time, Order::Desc)
        .order_by((request::Entity, request::Column::Id), Order::Desc)
        .limit(1)
        .to_owned()
}

fn app_resume_time(end: Expr, backend: DbBackend) -> Expr {
    let app = Expr::col((hold::Entity, hold::Column::AppCreatedAt));
    let db = Expr::col((hold::Entity, hold::Column::CreatedAt));
    if backend == DbBackend::Postgres {
        return end.add(app.sub(db));
    }
    let seconds = sqlite_epoch(end).add(sqlite_epoch(app).sub(sqlite_epoch(db)));
    Func::cust(Alias::new("strftime"))
        .args([
            Expr::val("%Y-%m-%dT%H:%M:%f+00:00"),
            seconds,
            Expr::val("unixepoch"),
        ])
        .into()
}

fn sqlite_epoch(time: Expr) -> Expr {
    Func::cust(Alias::new("unixepoch"))
        .arg(time)
        .arg("subsec")
        .into()
}

fn deadline(end: Expr, seconds: Expr, backend: DbBackend) -> Expr {
    if backend == DbBackend::Postgres {
        end.add(Func::cust(Alias::new("make_interval")).args([
            Expr::val(0),
            Expr::val(0),
            Expr::val(0),
            Expr::val(0),
            Expr::val(0),
            Expr::val(0),
            seconds,
        ]))
    } else {
        Func::cust(Alias::new("strftime"))
            .args([
                Expr::val("%Y-%m-%dT%H:%M:%f+00:00"),
                end,
                Func::cust(Alias::new("printf"))
                    .args([Expr::val("%+.3f seconds"), seconds])
                    .into(),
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
            | Column::ClaimLeaseStartedAt
            | Column::Quiet
    )
}
