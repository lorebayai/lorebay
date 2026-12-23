use std::collections::{HashMap, HashSet};

use lorebay_types::{CursorBinding, SortKey};
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use sea_orm::{
    ColumnTrait, Condition, DatabaseTransaction, EntityTrait, JoinType, QueryFilter, QueryOrder,
    QuerySelect, RelationTrait,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_names::{agent_name, agent_names};
use super::pagination::{cursor_binding, decode_keyset, encode_keyset};
use super::task_result_sections::load_deliverables_for_results;
use crate::domain::stored::{require_stored_id, stored_time, valid_wire_time, wire_time};
use crate::entity::{member, space_task, space_task_result as result};
use crate::repository::{PersonRequestRepository, SpaceRepository, TaskRepository};
use crate::{
    AgentFileError, AgentFileRole, Allowance, CallContext, CallOperation, CallTarget, Caller,
    FileTaskIdentity, LibraryState, OperationHandle, Page, PageOptions, ResultDeliverable,
    SpaceIdentity, TaskReviewState,
};

/// A task's latest finished result, with the requested files it finished with.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct LatestResult {
    pub space: SpaceIdentity,
    pub task: FileTaskIdentity,
    pub version: i64,
    pub delivered_at: i64,
    pub review: TaskReviewState,
    /// A person is asked to review this result.
    pub to_review: bool,
    pub agent_id: String,
    pub agent_name: String,
    pub files: Vec<ResultDeliverable>,
}

/// Lists, newest first, the latest result of each task in the unarchived spaces a person has joined.
pub async fn list_latest_results(
    state: &LibraryState,
    caller: &Caller,
    options: PageOptions,
) -> Result<Page<LatestResult>, AgentFileError> {
    caller.person()?;
    options.validate()?;
    let binding = cursor_binding("latest-results".to_owned(), 1, caller);
    let after = after(&binding, options.cursor.as_deref())?;
    state
        .run_read(caller, "list_files", CallTarget::None, async |handle| {
            let spaces = open_spaces(state, handle, caller, "list_files").await?;
            let mut rows = result_rows(
                handle.transaction(),
                spaces.keys().copied(),
                after,
                options.page_size + 1,
            )
            .await?;
            let more = rows.len() > options.page_size as usize;
            rows.truncate(options.page_size as usize);
            let next_cursor = rows.last().filter(|_| more).map(|row| {
                let at = SortKey::Integer(wire_time(row.created_at));
                encode_keyset(&binding, at, row.id)
            });
            let items = items(handle, caller, &spaces, rows).await?;
            Ok(Page { items, next_cursor })
        })
        .await
}

fn after(
    binding: &CursorBinding,
    cursor: Option<&str>,
) -> Result<Option<(i64, Uuid)>, AgentFileError> {
    let Some(position) = decode_keyset(binding, cursor, AgentFileError::InvalidCursor)? else {
        return Ok(None);
    };
    match position.sort_key {
        SortKey::Integer(at) if valid_wire_time(at) => Ok(Some((at, position.id))),
        _ => Err(AgentFileError::InvalidCursor),
    }
}

/// The person's joined spaces that are live, unarchived and open to them by the host's policy.
pub(super) async fn open_spaces(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    operation: &'static str,
) -> Result<HashMap<Uuid, SpaceIdentity>, AgentFileError> {
    let tx = handle.transaction();
    let joined: Vec<Uuid> = member::Entity::find()
        .select_only()
        .column(member::Column::SpaceId)
        .filter(member::Column::TenantId.eq(require_stored_id(&caller.tenant_id)?))
        .filter(member::Column::AccountId.eq(require_stored_id(caller.person_id())?))
        .filter(member::Column::AgentId.is_null())
        .filter(member::Column::State.eq("active"))
        .into_tuple()
        .all(tx)
        .await?;
    let spaces = SpaceRepository::builder().connection(tx).build();
    let live: Vec<_> = spaces
        .live_by_ids(joined.iter().map(Uuid::to_string).collect())
        .await?
        .into_iter()
        .filter(|space| space.archived_at.is_none())
        .map(|space| space.id)
        .collect();
    let targets: Vec<_> = live.iter().map(Uuid::to_string).collect();
    let calls: Vec<_> = targets
        .iter()
        .map(|space| {
            CallContext::builder()
                .caller(caller)
                .operation(CallOperation::Read(operation))
                .target(CallTarget::Space(space))
                .build()
        })
        .collect();
    let answers = state.allow_caller_policy_batch(tx, &calls).await?;
    let allowed: Vec<_> = live
        .into_iter()
        .zip(answers)
        .filter_map(|(id, answer)| matches!(answer, Allowance::Allowed).then_some(id))
        .collect();
    Ok(spaces.identities(&caller.tenant_id, &allowed).await?)
}

async fn result_rows(
    tx: &DatabaseTransaction,
    spaces: impl Iterator<Item = Uuid>,
    after: Option<(i64, Uuid)>,
    limit: u64,
) -> Result<Vec<result::Model>, AgentFileError> {
    let newer = Alias::new("newer");
    let column = |column| Expr::col((newer.clone(), column));
    let superseded = Query::select()
        .expr(Expr::val(1))
        .from_as(result::Entity, newer.clone())
        .and_where(column(result::Column::TaskId).equals((result::Entity, result::Column::TaskId)))
        .and_where(
            column(result::Column::Version)
                .gt(Expr::col((result::Entity, result::Column::Version))),
        )
        .to_owned();
    let mut query = result::Entity::find()
        .join(JoinType::InnerJoin, result::Relation::SpaceTask.def())
        .filter(space_task::Column::SpaceId.is_in(spaces))
        .filter(result::Column::Version.gt(0))
        .filter(Expr::exists(superseded).not());
    if let Some((at, id)) = after {
        let at = stored_time(at)?;
        query = query.filter(
            Condition::any().add(result::Column::CreatedAt.lt(at)).add(
                Condition::all()
                    .add(result::Column::CreatedAt.eq(at))
                    .add(result::Column::Id.lt(id)),
            ),
        );
    }
    Ok(query
        .order_by_desc(result::Column::CreatedAt)
        .order_by_desc(result::Column::Id)
        .limit(limit)
        .all(tx)
        .await?)
}

async fn items(
    handle: OperationHandle<'_>,
    caller: &Caller,
    spaces: &HashMap<Uuid, SpaceIdentity>,
    rows: Vec<result::Model>,
) -> Result<Vec<LatestResult>, AgentFileError> {
    let tx = handle.transaction();
    let ids: Vec<_> = rows.iter().map(|row| row.task_id).collect();
    let tasks: HashMap<_, _> = TaskRepository::builder()
        .connection(tx)
        .build()
        .by_ids(&ids)
        .await?
        .into_iter()
        .map(|task| (task.id, task))
        .collect();
    let numbers = tasks.values().map(|task| (task.id, task.number)).collect();
    let space_ids: Vec<_> = spaces.keys().copied().collect();
    let agents = agent_names(tx, &space_ids).await?;
    // Drafts alone read the space argument, and these rows are all finished results.
    let mut files = load_deliverables_for_results(
        tx,
        (&caller.tenant_id, Uuid::nil()),
        (&numbers, &agents),
        &rows,
        |_, _, _| {},
    )
    .await
    .map_err(anyhow::Error::from)?;
    let asked: HashSet<_> = PersonRequestRepository::builder()
        .connection(tx)
        .build()
        .open_results_for_tasks(&ids)
        .await?
        .into_iter()
        .filter_map(|request| request.from_task_id)
        .collect();
    rows.into_iter()
        .map(|row| {
            let task = tasks.get(&row.task_id).ok_or(AgentFileError::NotFound)?;
            let space = spaces.get(&task.space_id).ok_or(AgentFileError::NotFound)?;
            let review = TaskReviewState::try_from(row.review_state.as_str())
                .map_err(anyhow::Error::from)?;
            let mut delivered = files.remove(&row.id).unwrap_or_default();
            delivered.retain(requested);
            Ok(LatestResult {
                space: space.clone(),
                task: task.clone().into(),
                version: row.version,
                delivered_at: wire_time(row.created_at),
                review,
                to_review: review == TaskReviewState::Unreviewed && asked.contains(&row.task_id),
                agent_id: row.agent_id.to_string(),
                agent_name: agent_name(&agents, row.agent_id)?,
                files: delivered,
            })
        })
        .collect()
}

fn requested(file: &ResultDeliverable) -> bool {
    match file {
        ResultDeliverable::File(file) => {
            file.file.link.is_some() || matches!(file.file.role, Some(AgentFileRole::Requested))
        }
        ResultDeliverable::Tombstone(_) => false,
    }
}
