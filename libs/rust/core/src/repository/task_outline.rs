use std::collections::HashMap;

use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::{
    ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QueryOrder, QuerySelect,
    QueryTrait, Select,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::{
    space_agent_file_version as version, space_checkpoint as checkpoint,
    space_person_request as request, space_task as task, space_task_result as result,
    space_task_result_decision as decision, space_task_result_open_note as note,
    space_task_verified_item as check,
};

type CheckpointHeading = (Uuid, i64, String, DateTimeWithTimeZone);
type ChildTuple = (
    Uuid,
    Uuid,
    DateTimeWithTimeZone,
    String,
    Option<DateTimeWithTimeZone>,
    Option<DateTimeWithTimeZone>,
);
pub(crate) type SectionTimes = HashMap<Uuid, Vec<(Uuid, DateTimeWithTimeZone)>>;

#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ResultSectionTimes {
    pub decisions: SectionTimes,
    pub checks: SectionTimes,
    pub notes: SectionTimes,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct OutlineChildRow {
    pub id: Uuid,
    pub random_id: Uuid,
    pub created_at: DateTimeWithTimeZone,
    pub state: String,
    pub started_at: Option<DateTimeWithTimeZone>,
    pub ended_at: Option<DateTimeWithTimeZone>,
}

pub(crate) struct TaskOutlineRepository<'a, C> {
    pub connection: &'a C,
    pub task_id: Uuid,
    pub tenant_id: Uuid,
    pub space_id: Uuid,
}

impl<C: ConnectionTrait> TaskOutlineRepository<'_, C> {
    pub async fn headings(&self) -> Result<Vec<CheckpointHeading>, DbErr> {
        checkpoint::Entity::find()
            .select_only()
            .columns([
                checkpoint::Column::Id,
                checkpoint::Column::Chapter,
                checkpoint::Column::Headline,
                checkpoint::Column::CreatedAt,
            ])
            .filter(checkpoint::Column::TenantId.eq(self.tenant_id))
            .filter(checkpoint::Column::TaskId.eq(self.task_id))
            .order_by_asc(checkpoint::Column::Chapter)
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub async fn checkpoints(&self, ids: Vec<Uuid>) -> Result<Vec<checkpoint::Model>, DbErr> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        checkpoint::Entity::find()
            .filter(checkpoint::Column::TenantId.eq(self.tenant_id))
            .filter(checkpoint::Column::TaskId.eq(self.task_id))
            .filter(checkpoint::Column::Id.is_in(ids))
            .all(self.connection)
            .await
    }

    pub async fn children(&self) -> Result<Vec<OutlineChildRow>, DbErr> {
        let rows: Vec<ChildTuple> = task::Entity::find()
            .select_only()
            .columns([
                task::Column::Id,
                task::Column::RandomId,
                task::Column::CreatedAt,
                task::Column::State,
                task::Column::StartedAt,
                task::Column::EndedAt,
            ])
            .filter(task::Column::TenantId.eq(self.tenant_id))
            .filter(task::Column::ParentId.eq(self.task_id))
            .filter(task::Column::SpaceId.eq(self.space_id))
            .into_tuple()
            .all(self.connection)
            .await?;
        Ok(rows
            .into_iter()
            .map(
                |(id, random_id, created_at, state, started_at, ended_at)| OutlineChildRow {
                    id,
                    random_id,
                    created_at,
                    state,
                    started_at,
                    ended_at,
                },
            )
            .collect())
    }

    pub async fn child_checkpoints(
        &self,
        child_ids: &[Uuid],
    ) -> Result<Vec<(Uuid, String, DateTimeWithTimeZone)>, DbErr> {
        if child_ids.is_empty() {
            return Ok(Vec::new());
        }
        checkpoint::Entity::find()
            .select_only()
            .columns([
                checkpoint::Column::TaskId,
                checkpoint::Column::Headline,
                checkpoint::Column::CreatedAt,
            ])
            .filter(checkpoint::Column::TenantId.eq(self.tenant_id))
            .filter(checkpoint::Column::TaskId.is_in(child_ids.iter().copied()))
            .order_by_asc(checkpoint::Column::TaskId)
            .order_by_asc(checkpoint::Column::CreatedAt)
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub async fn requests(&self) -> Result<Vec<request::Model>, DbErr> {
        request::Entity::find()
            .filter(request::Column::FromTaskId.eq(self.task_id))
            .filter(request::Column::SpaceId.eq(self.space_id))
            .filter(request::Column::TenantId.eq(self.tenant_id))
            .order_by_asc(request::Column::CreatedAt)
            .order_by_asc(request::Column::Id)
            .all(self.connection)
            .await
    }

    pub async fn versions(&self) -> Result<Vec<version::Model>, DbErr> {
        super::agent_file_version::live_versions()
            .filter(version::Column::TenantId.eq(self.tenant_id))
            .filter(version::Column::SpaceId.eq(self.space_id))
            .filter(version::Column::TaskId.eq(self.task_id))
            .filter(super::agent_file::non_capture_file_condition())
            .all(self.connection)
            .await
    }

    fn result_rows(&self) -> Select<result::Entity> {
        result::Entity::find()
            .filter(result::Column::TenantId.eq(self.tenant_id))
            .filter(result::Column::TaskId.eq(self.task_id))
            .filter(result::Column::CheckpointId.is_null())
    }

    pub async fn results(&self, include_draft: bool) -> Result<Vec<result::Model>, DbErr> {
        let query = self.result_rows();
        if include_draft {
            query
        } else {
            query.filter(result::Column::Version.gt(0))
        }
        .all(self.connection)
        .await
    }

    pub async fn result_section_times(&self) -> Result<ResultSectionTimes, DbErr> {
        Ok(ResultSectionTimes {
            decisions: self
                .section_times(
                    decision::Entity,
                    [
                        decision::Column::TaskResultId,
                        decision::Column::Id,
                        decision::Column::CreatedAt,
                        decision::Column::Number,
                    ],
                )
                .await?,
            checks: self
                .section_times(
                    check::Entity,
                    [
                        check::Column::TaskResultId,
                        check::Column::Id,
                        check::Column::CreatedAt,
                        check::Column::Number,
                    ],
                )
                .await?,
            notes: self
                .section_times(
                    note::Entity,
                    [
                        note::Column::TaskResultId,
                        note::Column::Id,
                        note::Column::CreatedAt,
                        note::Column::Number,
                    ],
                )
                .await?,
        })
    }

    async fn section_times<E: EntityTrait>(
        &self,
        _entity: E,
        [result_id, id, created_at, number]: [E::Column; 4],
    ) -> Result<SectionTimes, DbErr> {
        let results = self
            .result_rows()
            .select_only()
            .column(result::Column::Id)
            .filter(result::Column::Version.gt(0));
        let rows: Vec<(Uuid, Uuid, DateTimeWithTimeZone)> = E::find()
            .select_only()
            .columns([result_id, id, created_at])
            .filter(result_id.in_subquery(results.into_query()))
            .order_by_asc(number)
            .into_tuple()
            .all(self.connection)
            .await?;
        let mut times = SectionTimes::new();
        for (result, id, at) in rows {
            times.entry(result).or_default().push((id, at));
        }
        Ok(times)
    }
}
