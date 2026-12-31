use std::collections::{BTreeSet, HashMap};

use chrono::{DateTime, Utc};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{Expr, JoinType};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, DbBackend, DbErr, EntityTrait,
    FromQueryResult, QueryFilter, QueryOrder, QuerySelect, QueryTrait, RelationTrait, Select, Set,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::request_hold::{
    PickDeadlines, RequestHoldRepository, due_voided_decisions, effective_waits_on,
};
use crate::domain::key::ItemRef;
use crate::domain::open_proposal_outdated;
use crate::domain::stored::{stored_id, stored_time};
use crate::entity::{
    space_knowledge as entry, space_knowledge_proposal as proposal, space_person_request as request,
};
use crate::search_text::folded_text;

#[derive(Clone, Debug, FromQueryResult, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct OpenProposalMeta {
    pub id: Uuid,
    pub request_id: Uuid,
    pub reverses_decision: Option<Uuid>,
    pub knowledge_id: Uuid,
    pub action: String,
    pub status: String,
    pub base_version: Option<i64>,
    pub base_path: Option<String>,
    pub base_display_name: Option<String>,
    pub new_path: Option<String>,
    pub new_rule: Option<bool>,
    pub requested_by: Uuid,
    pub requester_agent_id: Option<Uuid>,
    pub created_at: DateTimeWithTimeZone,
    pub request_number: Option<i64>,
    pub request_link_token: String,
    pub request_waits_on: Option<Uuid>,
    pub request_created_at: DateTimeWithTimeZone,
    pub entry_latest_version: Option<i64>,
    pub entry_path: String,
    pub entry_display_name: Option<String>,
    pub entry_rule: bool,
}

#[derive(Clone, Debug, FromQueryResult, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ProposalRequester {
    pub id: Uuid,
    pub request_id: Uuid,
    pub knowledge_id: Uuid,
    pub requested_by: Uuid,
    pub requester_agent_id: Option<Uuid>,
    pub base_version: Option<i64>,
    pub status: String,
    pub edited: bool,
    pub decided_channel: Option<String>,
    pub decided_tool: Option<String>,
    pub erased_at: Option<DateTimeWithTimeZone>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeProposalRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> KnowledgeProposalRepository<'_, C> {
    pub async fn pending_for_entry_locked(&self, id: Uuid) -> Result<Vec<proposal::Model>, DbErr> {
        self.pending_for_entries_locked(&BTreeSet::from([id])).await
    }

    pub async fn pending_for_entries_locked(
        &self,
        ids: &BTreeSet<Uuid>,
    ) -> Result<Vec<proposal::Model>, DbErr> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut query = proposal::Entity::find()
            .filter(proposal::Column::KnowledgeId.is_in(ids.iter().copied()))
            .filter(proposal::Column::Status.eq("pending"))
            .order_by_asc(proposal::Column::Id);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock_exclusive();
        }
        query.all(self.connection).await
    }

    pub async fn pending_parent_ids_for_entry(&self, id: Uuid) -> Result<Vec<Uuid>, DbErr> {
        self.pending_parent_ids_for_entries(&BTreeSet::from([id]))
            .await
    }

    pub async fn pending_parent_ids_for_entries(
        &self,
        ids: &BTreeSet<Uuid>,
    ) -> Result<Vec<Uuid>, DbErr> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        proposal::Entity::find()
            .select_only()
            .column(proposal::Column::RequestId)
            .distinct()
            .filter(proposal::Column::KnowledgeId.is_in(ids.iter().copied()))
            .filter(proposal::Column::Status.eq("pending"))
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub async fn pending_create_parent_id_for_entry(
        &self,
        id: Uuid,
    ) -> Result<Option<Uuid>, DbErr> {
        proposal::Entity::find()
            .select_only()
            .column(proposal::Column::RequestId)
            .filter(proposal::Column::KnowledgeId.eq(id))
            .filter(proposal::Column::Action.eq("create"))
            .filter(proposal::Column::Status.eq("pending"))
            .order_by_asc(proposal::Column::Id)
            .into_tuple()
            .one(self.connection)
            .await
    }

    pub async fn stale_ids(&self, ids: &[Uuid], at: i64, status: &str) -> Result<(), DbErr> {
        if ids.is_empty() {
            return Ok(());
        }
        proposal::Entity::update_many()
            .col_expr(proposal::Column::Status, Expr::value(status))
            .col_expr(proposal::Column::DecidedAt, Expr::value(stored_time(at)?))
            .col_expr(
                proposal::Column::HeldEdit,
                Expr::value(Option::<serde_json::Value>::None),
            )
            .col_expr(
                proposal::Column::HeldEditBy,
                Expr::value(Option::<Uuid>::None),
            )
            .filter(proposal::Column::Id.is_in(ids.iter().copied()))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn withdraw_requests(
        &self,
        ids: &[Uuid],
        actor: Option<Uuid>,
        at: i64,
    ) -> Result<(), DbErr> {
        proposal::Entity::update_many()
            .col_expr(proposal::Column::Status, Expr::value("withdrawn"))
            .col_expr(proposal::Column::DecidedBy, Expr::value(actor))
            .col_expr(proposal::Column::DecidedAt, Expr::value(stored_time(at)?))
            .col_expr(
                proposal::Column::HeldEdit,
                Expr::value(Option::<serde_json::Value>::None),
            )
            .col_expr(
                proposal::Column::HeldEditBy,
                Expr::value(Option::<Uuid>::None),
            )
            .filter(proposal::Column::RequestId.is_in(ids.iter().copied()))
            .filter(proposal::Column::Status.eq("pending"))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn clear_held_edits_in_spaces(
        &self,
        tenant: Uuid,
        person: Uuid,
        spaces: &[Uuid],
    ) -> Result<(), DbErr> {
        if spaces.is_empty() {
            return Ok(());
        }
        proposal::Entity::update_many()
            .col_expr(
                proposal::Column::HeldEdit,
                Expr::value(Option::<serde_json::Value>::None),
            )
            .col_expr(
                proposal::Column::HeldEditBy,
                Expr::value(Option::<Uuid>::None),
            )
            .filter(proposal::Column::TenantId.eq(tenant))
            .filter(proposal::Column::HeldEditBy.eq(person))
            .filter(proposal::Column::SpaceId.is_in(spaces.iter().copied()))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn clear_held_edits_in_tenant(
        &self,
        tenant: Uuid,
        person: Uuid,
    ) -> Result<(), DbErr> {
        proposal::Entity::update_many()
            .col_expr(
                proposal::Column::HeldEdit,
                Expr::value(Option::<serde_json::Value>::None),
            )
            .col_expr(
                proposal::Column::HeldEditBy,
                Expr::value(Option::<Uuid>::None),
            )
            .filter(proposal::Column::TenantId.eq(tenant))
            .filter(proposal::Column::HeldEditBy.eq(person))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn clear_held_edits_for_ids(&self, ids: &[Uuid]) -> Result<(), DbErr> {
        if ids.is_empty() {
            return Ok(());
        }
        proposal::Entity::update_many()
            .col_expr(
                proposal::Column::HeldEdit,
                Expr::value(Option::<serde_json::Value>::None),
            )
            .col_expr(
                proposal::Column::HeldEditBy,
                Expr::value(Option::<Uuid>::None),
            )
            .filter(proposal::Column::Id.is_in(ids.iter().copied()))
            .filter(proposal::Column::HeldEditBy.is_not_null())
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn insert_many(&self, mut models: Vec<proposal::ActiveModel>) -> Result<(), DbErr> {
        for model in &mut models {
            model.text_folded = Set(folded_proposal_text(model));
        }
        proposal::Entity::insert_many(models)
            .exec_without_returning(self.connection)
            .await?;
        Ok(())
    }
    pub async fn update(&self, mut model: proposal::ActiveModel) -> Result<proposal::Model, DbErr> {
        if model.new_path.is_set() || model.new_display_name.is_set() || model.new_summary.is_set()
        {
            model.text_folded = Set(folded_proposal_text(&model));
        }
        model.update(self.connection).await
    }
    pub async fn children(
        &self,
        requests: &[Uuid],
    ) -> Result<Vec<(proposal::Model, Option<entry::Model>)>, DbErr> {
        proposal::Entity::find()
            .filter(proposal::Column::RequestId.is_in(requests.iter().copied()))
            .order_by_asc(proposal::Column::CreatedAt)
            .order_by_asc(proposal::Column::Id)
            .select_also(entry::Entity)
            .join(
                JoinType::LeftJoin,
                proposal::Entity::belongs_to(entry::Entity)
                    .from(proposal::Column::KnowledgeId)
                    .to(entry::Column::Id)
                    .into(),
            )
            .all(self.connection)
            .await
    }
    /// Lists who asked for each change of these requests, decided changes included.
    pub async fn requesters(&self, requests: &[Uuid]) -> Result<Vec<ProposalRequester>, DbErr> {
        let mut rows = Vec::new();
        for chunk in super::unique_uuids(requests).chunks(super::RESULT_BATCH) {
            rows.extend(
                proposal::Entity::find()
                    .select_only()
                    .columns([
                        proposal::Column::Id,
                        proposal::Column::RequestId,
                        proposal::Column::KnowledgeId,
                        proposal::Column::RequestedBy,
                        proposal::Column::RequesterAgentId,
                        proposal::Column::BaseVersion,
                        proposal::Column::Status,
                        proposal::Column::Edited,
                        proposal::Column::DecidedChannel,
                        proposal::Column::DecidedTool,
                        proposal::Column::ErasedAt,
                    ])
                    .filter(proposal::Column::RequestId.is_in(chunk.iter().copied()))
                    .into_model()
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(rows)
    }
    pub async fn locked(&self, request: Uuid, id: &str) -> Result<Option<proposal::Model>, DbErr> {
        let Some(id) = stored_id(id) else {
            return Ok(None);
        };
        let mut query =
            proposal::Entity::find_by_id(id).filter(proposal::Column::RequestId.eq(request));
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock_exclusive();
        }
        query.one(self.connection).await
    }
    pub async fn space_of(&self, tenant: &str, id: &str) -> Result<Option<Uuid>, DbErr> {
        use crate::entity::space;
        let Some(id) = stored_id(id) else {
            return Ok(None);
        };
        proposal::Entity::find_by_id(id)
            .select_only()
            .column(proposal::Column::SpaceId)
            .inner_join(space::Entity)
            .filter(space::Column::TenantId.eq(stored_id(tenant)))
            .into_tuple()
            .one(self.connection)
            .await
    }

    pub async fn by_ids(&self, ids: &[Uuid]) -> Result<Vec<proposal::Model>, DbErr> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let ids = ids.iter().copied().collect::<BTreeSet<_>>();
        proposal::Entity::find()
            .filter(proposal::Column::Id.is_in(ids))
            .all(self.connection)
            .await
    }

    pub async fn by_id(&self, id: &str) -> Result<Option<proposal::Model>, DbErr> {
        let Some(id) = stored_id(id) else {
            return Ok(None);
        };
        proposal::Entity::find_by_id(id).one(self.connection).await
    }

    pub(crate) async fn in_tenant_by_id(
        &self,
        tenant: Uuid,
        id: Uuid,
        entry: Option<(Uuid, Uuid)>,
    ) -> Result<Option<proposal::Model>, DbErr> {
        proposal::Entity::find_by_id(id)
            .filter(proposal::Column::TenantId.eq(tenant))
            .apply_if(entry, |query, (space, entry)| {
                query
                    .filter(proposal::Column::SpaceId.eq(space))
                    .filter(proposal::Column::KnowledgeId.eq(entry))
            })
            .one(self.connection)
            .await
    }

    pub async fn in_space(&self, space: Uuid, id: &str) -> Result<Option<proposal::Model>, DbErr> {
        let Some(id) = stored_id(id) else {
            return Ok(None);
        };
        proposal::Entity::find_by_id(id)
            .filter(proposal::Column::SpaceId.eq(space))
            .one(self.connection)
            .await
    }

    pub async fn open_meta_in_space(
        &self,
        (space, batch): (Uuid, Option<ItemRef<'_>>),
        now: DateTime<Utc>,
    ) -> Result<Vec<OpenProposalMeta>, DbErr> {
        let holds = RequestHoldRepository::builder()
            .connection(self.connection)
            .build();
        let scope = request::Entity::find()
            .filter(request::Column::SpaceId.eq(space))
            .filter(request::Column::Kind.eq("knowledge"));
        let picks = holds.deadlines(scope, now).await?;
        let mut query = proposals_in_space(space)
            .column_as(effective_waits_on(now, &picks), "request_waits_on")
            .filter(effective_open_condition(now, &picks));
        if let Some(batch) = batch {
            let Some(condition) = batch.condition(request::Column::Number, request::Column::Id)
            else {
                return Ok(Vec::new());
            };
            query = query.filter(condition);
        }
        query
            .order_by_asc(proposal::Column::CreatedAt)
            .order_by_asc(proposal::Column::Id)
            .into_model()
            .all(self.connection)
            .await
    }

    pub async fn open_meta(
        &self,
        space: Uuid,
        id: Uuid,
    ) -> Result<Option<OpenProposalMeta>, DbErr> {
        open_in_space(space)
            .filter(proposal::Column::Id.eq(id))
            .into_model()
            .one(self.connection)
            .await
    }

    pub async fn open_entry_counts(
        &self,
        space: Uuid,
        entry: Option<Uuid>,
        now: DateTime<Utc>,
    ) -> Result<HashMap<Uuid, u64>, DbErr> {
        let holds = RequestHoldRepository::builder()
            .connection(self.connection)
            .build();
        let scope = request::Entity::find()
            .filter(request::Column::SpaceId.eq(space))
            .filter(request::Column::Kind.eq("knowledge"));
        let picks = holds.deadlines(scope, now).await?;
        let mut query = proposals_in_space(space)
            .column_as(effective_waits_on(now, &picks), "request_waits_on")
            .filter(effective_open_condition(now, &picks));
        if let Some(entry_id) = entry {
            query = query.filter(proposal::Column::KnowledgeId.eq(entry_id));
        }
        let rows = query
            .into_model::<OpenProposalMeta>()
            .all(self.connection)
            .await?;
        let mut counts = HashMap::new();
        for row in rows {
            if !open_proposal_outdated(&row) {
                *counts.entry(row.knowledge_id).or_insert(0) += 1;
            }
        }
        Ok(counts)
    }
}

fn effective_open_condition(now: DateTime<Utc>, picks: &PickDeadlines) -> Condition {
    // A proposal a due Not me put back lists before the settle writes it.
    let reopened = proposal::Column::DecisionId.in_subquery(due_voided_decisions(now, picks));
    Condition::any()
        .add(
            Condition::all()
                .add(proposal::Column::Status.eq("pending"))
                .add(request::Column::Status.eq("pending")),
        )
        .add(reopened)
}

fn open_in_space(space: Uuid) -> Select<proposal::Entity> {
    proposals_in_space(space)
        .column_as(request::Column::WaitsOn, "request_waits_on")
        .filter(proposal::Column::Status.eq("pending"))
        .filter(request::Column::Status.eq("pending"))
}

/// The columns of [`OpenProposalMeta`] but `request_waits_on`, over the space's Knowledge batches.
fn proposals_in_space(space: Uuid) -> Select<proposal::Entity> {
    proposal::Entity::find()
        .select_only()
        .columns([
            proposal::Column::Id,
            proposal::Column::RequestId,
            proposal::Column::KnowledgeId,
            proposal::Column::Action,
            proposal::Column::Status,
            proposal::Column::BaseVersion,
            proposal::Column::BasePath,
            proposal::Column::BaseDisplayName,
            proposal::Column::NewPath,
            proposal::Column::NewRule,
            proposal::Column::RequestedBy,
            proposal::Column::RequesterAgentId,
            proposal::Column::CreatedAt,
        ])
        .column_as(request::Column::ReversesDecision, "reverses_decision")
        .column_as(request::Column::Number, "request_number")
        .column_as(request::Column::LinkToken, "request_link_token")
        .column_as(request::Column::CreatedAt, "request_created_at")
        .column_as(entry::Column::LatestVersion, "entry_latest_version")
        .column_as(entry::Column::Path, "entry_path")
        .column_as(entry::Column::DisplayName, "entry_display_name")
        .column_as(entry::Column::Rule, "entry_rule")
        .join(
            JoinType::InnerJoin,
            proposal::Relation::SpacePersonRequest.def(),
        )
        .join(
            JoinType::InnerJoin,
            proposal::Relation::SpaceKnowledge1.def(),
        )
        .filter(proposal::Column::SpaceId.eq(space))
        .filter(request::Column::SpaceId.eq(space))
        .filter(request::Column::Kind.eq("knowledge"))
}

fn folded_proposal_text(model: &proposal::ActiveModel) -> String {
    let fields = [&model.new_path, &model.new_display_name, &model.new_summary]
        .map(|field| field.try_as_ref().and_then(Option::as_deref));
    folded_text(fields)
}
