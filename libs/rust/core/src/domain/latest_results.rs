use std::collections::{HashMap, HashSet};
use std::future::Future;

use lorebay_storage::{ScopeKind, non_removal_tombstones};
use lorebay_types::{CursorBinding, SortKey};
use sea_orm::sea_query::{Expr, ExprTrait, Query, SelectStatement};
use sea_orm::{
    ColumnTrait, Condition, DatabaseTransaction, EntityTrait, JoinType, QueryFilter, QueryOrder,
    QuerySelect, RelationTrait,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_names::{agent_name, agent_names_for_caller};
use super::done_lately::{NamedSpace, asked_spaces};
use super::pagination::{cursor_binding, decode_keyset, encode_keyset};
use super::request_decide::live_database_now;
use super::space_access::check_active_person;
use super::task_marks::{add_agent_marks, latest_slots};
use super::task_result_sections::load_deliverables_for_results;
use super::task_state::TaskState;
use crate::domain::stored::{require_stored_id, stored_time, valid_wire_time, wire_time};
use crate::entity::{
    member, space_agent_file as file, space_agent_file_version as version, space_task,
    space_task_result as result, space_task_result_deliverable as line,
};
use crate::repository::{
    PersonRequestRepository, RESULT_BATCH, SpaceRepository, TaskRepository, listed_file_condition,
    live_version_condition,
};
use crate::{
    AgentFileError, AgentFileRole, AgentMark, Allowance, CallContext, CallOperation, CallTarget,
    Caller, FileTaskIdentity, LibraryState, OperationHandle, Page, PageOptions, ResultDeliverable,
    SpaceIdentity, TargetKind, TaskReviewState,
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
    /// The review asked for waits on the reader.
    pub waits_on_you: bool,
    pub agent_id: String,
    pub agent_name: String,
    pub agent_mark: Option<Box<AgentMark>>,
    pub files: Vec<ResultDeliverable>,
}

/// Lists, newest first, the latest result of each task in the space named, or with none named in
/// the unarchived spaces the person has joined.
///
/// A space the caller may not read, and two names for different spaces, are refused.
pub async fn list_latest_results(
    state: &LibraryState,
    caller: &Caller,
    named: NamedSpace<'_>,
    options: PageOptions,
) -> Result<Page<LatestResult>, AgentFileError> {
    caller.person()?;
    options.validate(state.settings().core.pages.largest)?;
    state
        .run_read(caller, "list_files", CallTarget::None, async |handle| {
            let (space, spaces) =
                asked_spaces(state, handle, caller, (named, "list_files")).await?;
            // The ID, so a slug and an ID share a cursor and no cursor crosses spaces.
            let list = space.map_or_else(
                || "latest-results".to_owned(),
                |space| format!("latest-results:{}", space.id),
            );
            let binding = cursor_binding(list, 1, caller);
            let after = after(&binding, options.cursor.as_deref())?;
            let mut rows = result_rows(
                handle.transaction(),
                require_stored_id(&caller.tenant_id)?,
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
            let items = items(state, handle, (caller, &spaces), rows).await?;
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
    check_active_person(handle, caller).await?;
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
    Ok(spaces
        .identities(&caller.tenant_id, &allowed, &state.settings().catalogs)
        .await?)
}

/// Each task's latest finished result that finished with a requested file or link.
async fn result_rows(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    spaces: impl Iterator<Item = Uuid>,
    after: Option<(i64, Uuid)>,
    limit: u64,
) -> Result<Vec<result::Model>, AgentFileError> {
    let mut query = result::Entity::find()
        .join(JoinType::InnerJoin, result::Relation::SpaceTask.def())
        .filter(result::Column::TenantId.eq(tenant))
        .filter(space_task::Column::TenantId.eq(tenant))
        .filter(space_task::Column::SpaceId.is_in(spaces))
        .filter(
            Expr::col((result::Entity, result::Column::Version))
                .equals((space_task::Entity, space_task::Column::ResultVersion)),
        )
        .filter(result::Column::Version.gt(0))
        .filter(standing_result())
        .filter(Expr::not_exists(non_removal_tombstones(
            ScopeKind::Record,
            Expr::col((space_task::Entity, space_task::Column::Id)),
        )))
        .filter(Expr::exists(requested_files()));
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

/// Accepted work stays; other work leaves once it is declined or its task canceled.
fn standing_result() -> Condition {
    let kept = Condition::all()
        .add(result::Column::ReviewState.ne(TaskReviewState::Declined.as_str()))
        .add(space_task::Column::State.ne(TaskState::Canceled.as_str()));
    Condition::any()
        .add(result::Column::ReviewState.eq(TaskReviewState::Accepted.as_str()))
        .add(kept)
}

/// What `requested` keeps, as a subquery on the outer result.
fn requested_files() -> SelectStatement {
    let version_of_line = Condition::all()
        .add(
            Expr::col((version::Entity, version::Column::FileId))
                .equals((line::Entity, line::Column::FileId)),
        )
        .add(
            Expr::col((version::Entity, version::Column::VersionNumber))
                .equals((line::Entity, line::Column::FileVersionNumber)),
        );
    Query::select()
        .expr(Expr::val(1))
        .from(line::Entity)
        .inner_join(
            file::Entity,
            Expr::col((file::Entity, file::Column::Id))
                .equals((line::Entity, line::Column::FileId)),
        )
        .join(JoinType::LeftJoin, version::Entity, version_of_line)
        .and_where(
            Expr::col((line::Entity, line::Column::TaskResultId))
                .equals((result::Entity, result::Column::Id)),
        )
        .cond_where(listed_file_condition())
        .cond_where(
            Condition::any()
                .add(Expr::col((file::Entity, file::Column::LinkAddress)).is_not_null())
                .add(
                    Condition::all()
                        .add(
                            Expr::col((version::Entity, version::Column::Role))
                                .eq(AgentFileRole::Requested.as_str()),
                        )
                        .add(live_version_condition()),
                ),
        )
        .to_owned()
}

async fn items(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    (caller, spaces): (&Caller, &HashMap<Uuid, SpaceIdentity>),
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
    let space_ids: Vec<_> = tasks.values().map(|task| task.space_id).collect();
    let agents = agent_names_for_caller(tx, &space_ids, caller).await?;
    // Drafts alone read the space argument, and these rows are all finished results.
    let mut files = load_deliverables_for_results(
        tx,
        (&caller.tenant_id, Uuid::nil(), Some(caller)),
        (&numbers, &agents, state.settings()),
        &rows,
        |_, _, _| {},
    )
    .await
    .map_err(anyhow::Error::from)?;
    let (asked, yours) = open_reviews(tx, caller, &ids).await?;
    let mut items: Vec<_> = rows
        .into_iter()
        .map(|row| {
            let task = tasks.get(&row.task_id).ok_or(AgentFileError::NotFound)?;
            let space = spaces.get(&task.space_id).ok_or(AgentFileError::NotFound)?;
            let review = TaskReviewState::try_from(row.review_state.as_str())
                .map_err(anyhow::Error::from)?;
            let mut delivered = files.remove(&row.id).unwrap_or_default();
            delivered.retain(requested);
            Ok(LatestResult {
                space: space.clone(),
                task: FileTaskIdentity::from_model(task.clone(), state.settings()),
                version: row.version,
                delivered_at: wire_time(row.created_at),
                review,
                to_review: review == TaskReviewState::Unreviewed && asked.contains(&row.task_id),
                waits_on_you: review == TaskReviewState::Unreviewed && yours.contains(&row.task_id),
                agent_id: row.agent_id.to_string(),
                agent_name: agent_name(&agents, row.agent_id)?,
                agent_mark: None,
                files: delivered,
            })
        })
        .collect::<Result<_, AgentFileError>>()?;
    filter_latest_files(state, handle, caller, &mut items).await?;
    let slots = latest_slots(&mut items);
    add_agent_marks(state, tx, &caller.tenant_id, slots).await?;
    Ok(items)
}

pub(in crate::domain) fn allowed_space_files<'a>(
    state: &'a LibraryState,
    tx: &'a DatabaseTransaction,
    caller: &'a Caller,
    pairs: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> impl Future<Output = Result<(HashSet<String>, HashSet<String>), AgentFileError>> + Send + 'a {
    let (spaces, files): (HashSet<_>, HashSet<_>) = pairs
        .into_iter()
        .map(|(space, file)| (space.to_owned(), file.to_owned()))
        .unzip();
    async move {
        if files.is_empty() {
            return Ok((HashSet::new(), HashSet::new()));
        }
        let spaces: Vec<_> = spaces.into_iter().collect();
        let files: Vec<_> = files.into_iter().collect();
        let calls: Vec<_> = spaces
            .iter()
            .map(|id| CallTarget::Space(id))
            .chain(
                files
                    .iter()
                    .map(|id| CallTarget::Object(TargetKind::File, id)),
            )
            .map(|target| {
                CallContext::builder()
                    .caller(caller)
                    .operation(CallOperation::Read("get_file"))
                    .target(target)
                    .build()
            })
            .collect();
        let mut answers = Vec::new();
        for batch in calls.chunks(RESULT_BATCH) {
            answers.extend(state.allow_caller_policy_batch(tx, batch).await?);
        }
        let space_count = spaces.len();
        let allowed_spaces = spaces
            .into_iter()
            .zip(&answers)
            .filter_map(|(id, answer)| matches!(answer, Allowance::Allowed).then_some(id))
            .collect();
        let allowed_files = files
            .into_iter()
            .zip(answers.iter().skip(space_count))
            .filter_map(|(id, answer)| matches!(answer, Allowance::Allowed).then_some(id))
            .collect();
        Ok((allowed_spaces, allowed_files))
    }
}

async fn filter_latest_files(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    items: &mut [LatestResult],
) -> Result<(), AgentFileError> {
    let (allowed_spaces, allowed_files) = allowed_space_files(
        state,
        handle.transaction(),
        caller,
        items.iter().flat_map(|item| {
            item.files.iter().filter_map(|file| match file {
                ResultDeliverable::File(file) => {
                    Some((item.space.id.as_str(), file.file.id.as_str()))
                }
                ResultDeliverable::Tombstone(_) => None,
            })
        }),
    )
    .await?;
    for item in items {
        item.files.retain(|file| match file {
            ResultDeliverable::File(file) => {
                allowed_spaces.contains(&item.space.id) && allowed_files.contains(&file.file.id)
            }
            ResultDeliverable::Tombstone(_) => true,
        });
    }
    Ok(())
}

/// The tasks a review is asked for, and those of them where it waits on the caller.
async fn open_reviews(
    tx: &DatabaseTransaction,
    caller: &Caller,
    tasks: &[Uuid],
) -> Result<(HashSet<Uuid>, HashSet<Uuid>), AgentFileError> {
    let requests = PersonRequestRepository::builder().connection(tx).build();
    let open = requests.open_results_for_tasks(tasks).await?;
    let ids: Vec<_> = open.iter().map(|request| request.id).collect();
    let person = require_stored_id(caller.person_id())?;
    let now = live_database_now(tx).await?;
    let reopened = super::goals::reopened_gates_for_rows(tx, &open, now).await?;
    let yours: HashSet<_> = requests
        .pending_ids_at(&ids, now, &reopened)
        .await?
        .into_iter()
        .filter_map(|(id, waits_on)| (waits_on == Some(person)).then_some(id))
        .collect();
    let task_of = |all: bool| {
        open.iter()
            .filter(|request| all || yours.contains(&request.id))
            .filter_map(|request| request.from_task_id)
            .collect()
    };
    Ok((task_of(true), task_of(false)))
}

fn requested(file: &ResultDeliverable) -> bool {
    match file {
        ResultDeliverable::File(file) => {
            file.file.link.is_some() || matches!(file.file.role, Some(AgentFileRole::Requested))
        }
        ResultDeliverable::Tombstone(_) => false,
    }
}
