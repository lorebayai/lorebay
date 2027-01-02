use sea_orm::QueryTrait;
use std::collections::HashMap;
use std::num::NonZeroU32;

use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{
    Alias, DynIden, Expr, ExprTrait, Func, IntoIden, JoinType, Order, Query, SelectStatement,
    SimpleExpr, WindowStatement,
};
use sea_orm::{
    ColumnTrait, Condition, ConnectionTrait, DbErr, EntityTrait, FromQueryResult, QueryFilter,
    QueryOrder, QuerySelect, RelationTrait,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::space_goal_finding::{ActiveModel, Column, Entity, Model, Relation};
use crate::entity::{space_goal_check as check, space_goal_term_check as term_check};

/// A check whose current wording a finding has passed, claimed or failed.
#[derive(Clone, Debug, FromQueryResult, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct CheckStanding {
    pub goal_id: Uuid,
    pub check_id: Uuid,
    pub number: i64,
    pub state: String,
    /// When the finding that set the state was recorded.
    pub at: DateTimeWithTimeZone,
}

/// A check referencing a file version, with its goal's title and current terms version.
#[derive(Clone, Debug, FromQueryResult)]
pub(crate) struct VersionCheckRef {
    pub goal_id: Uuid,
    pub goal_number: i64,
    pub terms_version: i64,
    pub goal_title: String,
    pub check_id: Uuid,
    pub check_number: i64,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct GoalFindingRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> GoalFindingRepository<'_, C> {
    pub async fn checks_for_version(
        &self,
        tenant: Uuid,
        version: Uuid,
    ) -> Result<Vec<VersionCheckRef>, DbErr> {
        use crate::entity::space_goal as goal;
        Entity::find()
            .select_only()
            .column_as(goal::Column::Id, "goal_id")
            .column_as(goal::Column::Number, "goal_number")
            .column_as(goal::Column::TermsVersion, "terms_version")
            .column_as(goal::Column::Title, "goal_title")
            .column_as(check::Column::Id, "check_id")
            .column_as(check::Column::Number, "check_number")
            .join(JoinType::InnerJoin, Relation::SpaceGoalCheck.def())
            .join(JoinType::InnerJoin, Relation::SpaceGoal.def())
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::EvidenceVersionId.eq(version))
            .distinct()
            .order_by_asc(goal::Column::Number)
            .order_by_asc(check::Column::Number)
            .into_model::<VersionCheckRef>()
            .all(self.connection)
            .await
    }

    pub async fn evidence_checks_for(
        &self,
        tenant: Uuid,
        file_id: Uuid,
        version_ids: &[Uuid],
    ) -> Result<Vec<(Uuid, Uuid)>, DbErr> {
        let query = |filter: SimpleExpr| {
            Entity::find()
                .select_only()
                .column(Column::GoalId)
                .column(Column::CheckId)
                .filter(Column::TenantId.eq(tenant))
                .filter(filter)
                .into_tuple::<(Uuid, Uuid)>()
        };
        let mut pairs = query(Column::EvidenceFileId.eq(file_id))
            .all(self.connection)
            .await?;
        for chunk in super::unique_uuids(version_ids).chunks(super::RESULT_BATCH) {
            pairs.extend(
                query(Column::EvidenceVersionId.is_in(chunk.iter().copied()))
                    .all(self.connection)
                    .await?,
            );
        }
        pairs.sort_unstable();
        pairs.dedup();
        Ok(pairs)
    }

    pub async fn has_evidence_version(&self, tenant: Uuid, version: Uuid) -> Result<bool, DbErr> {
        Ok(Entity::find()
            .select_only()
            .column(Column::Id)
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::EvidenceVersionId.eq(version))
            .into_tuple::<Uuid>()
            .one(self.connection)
            .await?
            .is_some())
    }

    pub async fn count_since(&self, goal: Uuid, since: DateTimeWithTimeZone) -> Result<u64, DbErr> {
        use sea_orm::PaginatorTrait;
        Entity::find()
            .filter(Column::GoalId.eq(goal))
            .filter(Column::CreatedAt.gt(since))
            .count(self.connection)
            .await
    }

    pub async fn insert_many(&self, rows: Vec<ActiveModel>) -> Result<(), DbErr> {
        super::insert_batched::<Entity, _>(self.connection, rows).await
    }

    pub async fn by_evidence_file(
        &self,
        tenant: Uuid,
        file_id: Uuid,
    ) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::EvidenceFileId.eq(file_id))
            .one(self.connection)
            .await
    }

    pub async fn clear_evidence_files(&self, tenant: Uuid, file_ids: &[Uuid]) -> Result<(), DbErr> {
        if file_ids.is_empty() {
            return Ok(());
        }
        Entity::update_many()
            .col_expr(Column::EvidenceFileId, Expr::value(Option::<Uuid>::None))
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::EvidenceFileId.is_in(file_ids.iter().copied()))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn by_ids(&self, ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .filter(Column::Id.is_in(ids.iter().copied()))
            .all(self.connection)
            .await
    }

    pub async fn for_round(&self, round: Uuid) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::RoundId.eq(round))
            .order_by_asc(Column::Id)
            .all(self.connection)
            .await
    }

    /// The standing of each check of the given goal terms, in check order.
    pub async fn states_at(
        &self,
        pairs: &[(Uuid, i64)],
        bounds: &HashMap<Uuid, (DateTimeWithTimeZone, DateTimeWithTimeZone)>,
    ) -> Result<Vec<CheckStanding>, DbErr> {
        if pairs.is_empty() {
            return Ok(Vec::new());
        }
        self.connection
            .query_all(&states(pairs, bounds))
            .await?
            .iter()
            .map(|row| CheckStanding::from_query_result(row, ""))
            .collect()
    }

    /// The last finding of each check on each wording it has had.
    pub async fn latest_by_wording(
        &self,
        goal: Uuid,
        bounds: Option<(DateTimeWithTimeZone, DateTimeWithTimeZone)>,
    ) -> Result<Vec<Model>, DbErr> {
        let later = Alias::new("later");
        let other = |column| Expr::col((later.clone(), column));
        let mut newer = Query::select()
            .expr(Expr::val(1))
            .from_as(Entity, later.clone())
            .and_where(other(Column::CheckId).equals((Entity, Column::CheckId)))
            .and_where(other(Column::WordingVersion).equals((Entity, Column::WordingVersion)))
            .and_where(other(Column::Number).gt(Expr::col((Entity, Column::Number))))
            .to_owned();
        if let Some((from, through)) = bounds {
            newer.and_where(other(Column::CreatedAt).between(from, through));
        }
        Entity::find()
            .filter(Column::GoalId.eq(goal))
            .apply_if(bounds, |q, (from, through)| {
                q.filter(Column::CreatedAt.between(from, through))
            })
            .filter(Expr::exists(newer).not())
            .all(self.connection)
            .await
    }

    /// The checks' failures that counted and claimed passes with evidence, newest first.
    pub async fn claims_and_failures(&self, checks: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        if checks.is_empty() {
            return Ok(Vec::new());
        }
        let evidence = Condition::any()
            .add(Column::EvidenceLink.is_not_null())
            .add(Column::EvidenceNote.is_not_null())
            .add(Column::EvidenceFileId.is_not_null());
        let claim = Condition::all()
            .add(Column::Verdict.eq("passed"))
            .add(Column::Independent.eq(false))
            .add(evidence);
        let failure = Condition::all()
            .add(Column::Verdict.eq("failed"))
            .add(Column::SetsState.eq(true));
        Entity::find()
            .filter(Column::CheckId.is_in(checks.iter().copied()))
            .filter(Condition::any().add(claim).add(failure))
            .order_by_desc(Column::Number)
            .all(self.connection)
            .await
    }

    /// Each check's newest `shown` entries on wordings up to `version`, newest first.
    pub async fn recent(
        &self,
        goal: Uuid,
        version: i64,
        shown: NonZeroU32,
    ) -> Result<Vec<Model>, DbErr> {
        let newest = Query::select()
            .column(Column::Id)
            .from_subquery(ranked(goal, version), Alias::new("ranked"))
            .and_where(Expr::col(Alias::new("place")).lte(i64::from(shown.get())))
            .to_owned();
        Entity::find()
            .filter(Column::Id.in_subquery(newest))
            .order_by_desc(Column::Number)
            .all(self.connection)
            .await
    }
}

fn states(
    pairs: &[(Uuid, i64)],
    bounds: &HashMap<Uuid, (DateTimeWithTimeZone, DateTimeWithTimeZone)>,
) -> SelectStatement {
    let setter = Alias::new("setter");
    let finding = |column| Expr::col((Entity, column));
    let newer = newer_finding_query(pairs, bounds);
    let within = period_scope(pairs, bounds, Entity.into_iden());
    let terms = pairs
        .iter()
        .fold(Condition::any(), |any, &(goal, version)| {
            any.add(
                Expr::col((term_check::Entity, term_check::Column::GoalId))
                    .eq(goal)
                    .and(Expr::col((term_check::Entity, term_check::Column::Version)).eq(version)),
            )
        });
    Query::select()
        .expr_as(finding(Column::GoalId), Alias::new("goal_id"))
        .expr_as(
            Expr::col((term_check::Entity, term_check::Column::CheckId)),
            Alias::new("check_id"),
        )
        .expr_as(
            Expr::col((check::Entity, check::Column::Number)),
            Alias::new("number"),
        )
        .expr_as(finding(Column::State), Alias::new("state"))
        .expr_as(
            Expr::col((setter.clone(), Column::CreatedAt)),
            Alias::new("at"),
        )
        .from(term_check::Entity)
        .inner_join(
            check::Entity,
            Expr::col((check::Entity, check::Column::Id))
                .equals((term_check::Entity, term_check::Column::CheckId)),
        )
        .inner_join(
            Entity,
            finding(Column::CheckId)
                .equals((term_check::Entity, term_check::Column::CheckId))
                .and(
                    finding(Column::WordingVersion)
                        .equals((term_check::Entity, term_check::Column::WordingVersion)),
                ),
        )
        .join_as(
            JoinType::InnerJoin,
            Entity,
            setter.clone(),
            Expr::col((setter, Column::Id)).equals((Entity, Column::StateFindingId)),
        )
        .cond_where(terms)
        .cond_where(within)
        .and_where(Expr::exists(newer).not())
        .order_by((check::Entity, check::Column::Number), Order::Asc)
        .to_owned()
}

fn newer_finding_query(
    pairs: &[(Uuid, i64)],
    bounds: &HashMap<Uuid, (DateTimeWithTimeZone, DateTimeWithTimeZone)>,
) -> SelectStatement {
    let later = Alias::new("later");
    let other = |column| Expr::col((later.clone(), column));
    let mut newer = Query::select()
        .expr(Expr::val(1))
        .from_as(Entity, later.clone())
        .and_where(other(Column::CheckId).equals((Entity, Column::CheckId)))
        .and_where(other(Column::WordingVersion).equals((Entity, Column::WordingVersion)))
        .and_where(other(Column::Number).gt(Expr::col((Entity, Column::Number))))
        .to_owned();
    newer.cond_where(period_scope(pairs, bounds, later.into_iden()));
    newer
}

/// Numbers each check's entries from the newest, leaving out the rows a later failure folds in.
fn ranked(goal: Uuid, version: i64) -> SelectStatement {
    let next = Alias::new("next");
    let other = |column| Expr::col((next.clone(), column));
    let continued = Query::select()
        .expr(Expr::val(1))
        .from_as(Entity, next.clone())
        .and_where(other(Column::CheckId).equals((Entity, Column::CheckId)))
        .and_where(other(Column::Number).eq(Expr::col((Entity, Column::Number)).add(1)))
        .and_where(other(Column::Failures).gt(1))
        .to_owned();
    Query::select()
        .column(Column::Id)
        .expr_window_as(
            Func::cust(Alias::new("row_number")),
            WindowStatement::partition_by(Column::CheckId)
                .order_by(Column::Number, Order::Desc)
                .take(),
            Alias::new("place"),
        )
        .from(Entity)
        .and_where(Column::GoalId.eq(goal))
        .and_where(Column::WordingVersion.lte(version))
        .and_where(Expr::exists(continued).not())
        .to_owned()
}

impl<C: ConnectionTrait> GoalFindingRepository<'_, C> {
    pub async fn for_goals(&self, tenant: Uuid, goals: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        if goals.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::GoalId.is_in(super::unique_uuids(goals)))
            .order_by_asc(Column::GoalId)
            .order_by_asc(Column::CheckId)
            .order_by_asc(Column::WordingVersion)
            .order_by_asc(Column::Number)
            .all(self.connection)
            .await
    }

    pub async fn history_through(
        &self,
        tenant: Uuid,
        goal: Uuid,
        through: Option<DateTimeWithTimeZone>,
    ) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::GoalId.eq(goal))
            .apply_if(through, |q, at| q.filter(Column::CreatedAt.lte(at)))
            .order_by_asc(Column::CheckId)
            .order_by_asc(Column::WordingVersion)
            .order_by_asc(Column::Number)
            .all(self.connection)
            .await
    }
}

fn period_scope(
    pairs: &[(Uuid, i64)],
    bounds: &HashMap<Uuid, (DateTimeWithTimeZone, DateTimeWithTimeZone)>,
    alias: DynIden,
) -> Condition {
    pairs.iter().fold(Condition::any(), |c, (goal, _)| {
        let within = Expr::col((alias.clone(), Column::GoalId)).eq(*goal);
        c.add(if let Some(&(from, through)) = bounds.get(goal) {
            within.and(Expr::col((alias.clone(), Column::CreatedAt)).between(from, through))
        } else {
            within
        })
    })
}
