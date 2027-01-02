use crate::domain::id::encode_task_id;
use crate::repository::CheckStanding;
use lorebay_types::{CursorBinding, Reference, SortKey, is_id_shaped};
use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::iter;
use std::slice::from_ref;

use chrono::{DateTime, Utc};
use lorebay_messages::{Value as MessageValue, message};
use sea_orm::DatabaseTransaction;
use sea_orm::prelude::DateTimeWithTimeZone;
use uuid::Uuid;

use crate::domain::request_ask::request_check_id;
use crate::domain::request_reads::{task_request_words, waiting_notice, waiting_notice_parts};
use crate::entity::{member, space_task};
use crate::{PersonRequestStatus, RequestRead, ServerWordsInput};

use super::check_state::{Board, NOT_CHECKED, PASSED};
use super::confirmation;
use super::health_inputs::RuleInputs;
use super::input::invalid;
use super::pursuit::{Pursuit, latest_pursuit, pursuits_and_pursuers};
use super::requests::{open_rows as open_goal_requests, word_blocks};
use super::spend_words::{read as read_spend, reads as read_spends};
use super::verifying::verifiers;
use super::words::{self, enum_value};
use super::*;
use crate::domain::agent_names::{
    agent_names, agent_names_for, matches_agent_query, qualifies_for_caller,
};
use crate::domain::key::{KeyKind, format_key};
use crate::domain::pagination::{cursor_binding, decode_keyset, encode_keyset};
use crate::domain::request_decide::live_database_now;
use crate::domain::short_links::request_short_link;
use crate::domain::space_access::{
    AuthorizedSpace, READ_ROLES, check_active_person, check_caller_namespace, check_space,
    read_operation_allowed,
};
use crate::domain::stored::require_stored_id;
use crate::domain::stored_reason::decode_request_prompt;
use crate::domain::suggestions::suggestions_for_goal;
use crate::domain::task_list;
use crate::domain::task_snapshot;
use crate::entity::{
    space_goal, space_goal_check, space_goal_term_check, space_goal_terms, space_person_request,
    space_request_relay,
};
use crate::messages;
use crate::repository::{
    GoalCheckRepository, GoalFindingRepository, GoalPageQuery, GoalPursuitRepository,
    GoalRepository, GoalRoundRepository, GoalTermCheckRepository, GoalTermsRepository,
    MemberRepository, PersonRequestRepository, SpaceSlugRepository, TaskRepository, goal_rank,
};
use crate::{
    CallTarget, Caller, LibraryState, LinkKind, OperationAccess, OperationHandle, PageOptions,
    SpaceRole, TargetKind, person_by_username, short_link_address,
};

/// Reads a goal; the version selects a proposal while Proposed and terms otherwise.
pub async fn get_goal(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    goal: &str,
    version: Option<i64>,
) -> Result<GoalRead, GoalError> {
    state
        .run_read(
            caller,
            "get_goal",
            CallTarget::Space(space),
            async |handle| {
                let authorized =
                    check_space(OperationAccess::Read(handle), caller, space, READ_ROLES).await?;
                let row = GoalRepository::builder()
                    .token_space(caller.token_space())
                    .connection(handle.transaction())
                    .build()
                    .by_space_and_number(authorized.space.id, goal)
                    .await?
                    .ok_or(GoalError::NotFound)?;
                read_record((handle, state, caller), row, &authorized, version).await
            },
        )
        .await
}

/// Reads a goal by ID without accepting a space-local key.
pub async fn get_goal_by_id(
    state: &LibraryState,
    caller: &Caller,
    id: &str,
    version: Option<i64>,
) -> Result<GoalRead, GoalError> {
    state
        .run_read(
            caller,
            "get_goal",
            CallTarget::Object(TargetKind::Goal, id),
            async |handle| {
                let row = GoalRepository::builder()
                    .token_space(caller.token_space())
                    .connection(handle.transaction())
                    .build()
                    .by_id(id)
                    .await?
                    .ok_or(GoalError::NotFound)?;
                let authorized = check_space(
                    OperationAccess::Read(handle),
                    caller,
                    &row.space_id.to_string(),
                    READ_ROLES,
                )
                .await?;
                read_record((handle, state, caller), row, &authorized, version).await
            },
        )
        .await
}

/// Lists goals in one readable space with a bound keyset cursor.
pub async fn list_goals(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    query: GoalQuery,
    page: PageOptions,
) -> Result<GoalPage, GoalError> {
    state
        .run_read(
            caller,
            "list_goals",
            CallTarget::Space(space),
            async |handle| {
                let authorized =
                    check_space(OperationAccess::Read(handle), caller, space, READ_ROLES).await?;
                list_in_spaces(
                    (handle, state, caller),
                    &[authorized.space.id],
                    (query, page),
                    ListScope::Space(authorized.space.id, authorized.role),
                )
                .await
            },
        )
        .await
}

/// Lists the caller's own goals; MCP omits the routing namespace.
pub async fn list_namespace_goals(
    state: &LibraryState,
    caller: &Caller,
    namespace: Option<&str>,
    query: GoalQuery,
    page: PageOptions,
) -> Result<GoalPage, GoalError> {
    state
        .run_read(caller, "list_goals", CallTarget::None, async |handle| {
            if let Some(namespace) = namespace {
                check_caller_namespace(handle.transaction(), caller, namespace).await?;
            } else {
                check_active_person(handle, caller).await?;
            }
            let candidates = own_goal_spaces(handle.transaction(), caller).await?;
            let mut spaces = Vec::new();
            // Host policy accepts one space target at a time; exclude denied spaces before paging.
            for id in candidates {
                if read_operation_allowed(
                    handle.transaction(),
                    state,
                    caller,
                    CallTarget::Space(&id.to_string()),
                    "list_goals",
                )
                .await?
                {
                    spaces.push(id);
                }
            }
            spaces.sort_unstable();
            list_in_spaces(
                (handle, state, caller),
                &spaces,
                (query, page),
                ListScope::Namespace,
            )
            .await
        })
        .await
}

pub(in crate::domain) async fn current_checks(
    (tx, state, caller): (&DatabaseTransaction, &LibraryState, &Caller),
    row: &space_goal::Model,
    space_name: &str,
) -> Result<(String, Vec<(i64, GoalCheck)>), GoalError> {
    let Some(terms) = GoalTermsRepository::builder()
        .connection(tx)
        .build()
        .at_version(row.id, row.terms_version)
        .await?
    else {
        return Ok((row.title.clone(), Vec::new()));
    };
    let (term_checks, identities, board, names) =
        load_goal_board((tx, state, caller), row, space_name, &terms).await?;
    let numbers: HashMap<Uuid, i64> = identities.iter().map(|id| (id.id, id.number)).collect();
    let checks = words::checks(&identities, &term_checks, &names, &board)?
        .into_iter()
        .filter_map(|check| {
            numbers
                .get(&check.id)
                .copied()
                .map(|number| (number, check))
        })
        .collect();
    Ok((terms.title, checks))
}

async fn own_goal_spaces(
    tx: &DatabaseTransaction,
    caller: &Caller,
) -> Result<Vec<Uuid>, GoalError> {
    let tenant = require_stored_id(&caller.tenant_id)?;
    let person = require_stored_id(caller.person_id())?;
    Ok(match caller.agent_id() {
        Some(agent) => {
            GoalPursuitRepository::builder()
                .token_space(caller.token_space())
                .connection(tx)
                .build()
                .namespace_spaces(tenant, person, agent)
                .await?
        }
        None => {
            GoalRepository::builder()
                .token_space(caller.token_space())
                .connection(tx)
                .build()
                .namespace_spaces(tenant, person)
                .await?
        }
    })
}

pub(super) async fn read_record(
    (handle, state, caller): (OperationHandle<'_>, &LibraryState, &Caller),
    row: space_goal::Model,
    authorized: &AuthorizedSpace,
    version: Option<i64>,
) -> Result<GoalRead, GoalError> {
    read_record_with_cache((handle, state, caller), None, row, authorized, version).await
}

pub(super) async fn read_record_with_cache(
    (handle, state, caller): (OperationHandle<'_>, &LibraryState, &Caller),
    cache: Option<&super::cache::GoalCache>,
    row: space_goal::Model,
    authorized: &AuthorizedSpace,
    version: Option<i64>,
) -> Result<GoalRead, GoalError> {
    let tx = handle.transaction();
    let words = match cache {
        Some(cache) => cache.request_words.clone(),
        None => request_words((state, tx), caller).await?,
    };
    let mut goal = render_goal_for_record(
        (tx, state, caller),
        cache,
        &row,
        authorized,
        (version, words.as_ref()),
    )
    .await?;
    apply_record_gate_approvals((tx, state), cache, &row, &mut goal, words.as_ref()).await?;
    let no_agent = no_agent(tx, caller, authorized, &goal, cache).await?;
    let work = goal_work(
        handle,
        state,
        caller,
        (&row, words.as_ref(), &authorized.slug),
        cache,
    )
    .await?;
    let doing_now = doing_now(tx, state, &row, &goal, cache).await?;
    let latest_update =
        super::update_reads::latest((tx, state, caller), &row, &goal, cache).await?;
    let suggestions = suggestions_for_goal(state, tx, caller, &row, &authorized.slug).await?;
    Ok(GoalRead {
        checks: goal.terms.checks.clone(),
        goal,
        no_agent,
        work,
        latest_update,
        doing_now,
        suggestions,
    })
}

async fn render_goal_for_record(
    (tx, state, caller): (&DatabaseTransaction, &LibraryState, &Caller),
    cache: Option<&super::cache::GoalCache>,
    row: &space_goal::Model,
    authorized: &AuthorizedSpace,
    (version, words): (Option<i64>, Option<&ServerWordsInput>),
) -> Result<Goal, GoalError> {
    let Some(version) = version.filter(|_| row.state == "proposed") else {
        return render_with_words(
            (tx, state, caller),
            cache,
            row.clone(),
            authorized,
            (version, words),
        )
        .await;
    };
    let requests: Vec<_> = match cache {
        Some(cache) => cache.proposal_requests(),
        None => super::proposal::requests(tx, &[row.id]).await?,
    }
    .into_iter()
    .filter(|r| r.kind == "goal_proposal")
    .map(|r| r.id)
    .collect();
    let saved = crate::repository::GoalProposalVersionRepository::builder()
        .connection(tx)
        .build()
        .at_version_in(&requests, version)
        .await?
        .ok_or(GoalError::NotFound)?;
    let draft = serde_json::from_value(saved.draft.ok_or(GoalError::NotFound)?)
        .map_err(anyhow::Error::from)?;
    let mut goal = render_draft((tx, state, caller), row, (authorized, &draft)).await?;
    if let Some(RequestRead::Full(proposed)) = &mut goal.proposed {
        proposed.version = version;
    }
    Ok(present_goal_requests(goal, words))
}

async fn apply_record_gate_approvals(
    (tx, state): (&DatabaseTransaction, &LibraryState),
    cache: Option<&super::cache::GoalCache>,
    row: &space_goal::Model,
    goal: &mut Goal,
    words: Option<&ServerWordsInput>,
) -> Result<(), GoalError> {
    match cache {
        Some(cache) => {
            let rows = cache.approved_gate_approvals();
            let ids: Vec<_> = rows
                .iter()
                .filter_map(|r| r.decided_by.map(|id| id.to_string()))
                .collect();
            let names = cache
                .people_with_former(tx, &row.tenant_id.to_string(), &ids)
                .await?;
            super::gates::apply_read_approvals(state, rows, &names, (goal, words))
        }
        None => super::gates::read_approvals((tx, state), row, (goal, words)).await,
    }
}

async fn doing_now(
    tx: &DatabaseTransaction,
    state: &LibraryState,
    row: &space_goal::Model,
    goal: &Goal,
    cache: Option<&super::cache::GoalCache>,
) -> Result<Option<GoalDoingNow>, GoalError> {
    if goal.state != GoalState::Active || goal.pursuer.is_none() {
        return Ok(None);
    }
    let owned_pursuit;
    let pursuit = match cache {
        Some(cache) => cache.latest_pursuit_row().filter(|p| p.ended_at.is_none()),
        None => {
            owned_pursuit = GoalPursuitRepository::builder()
                .connection(tx)
                .build()
                .latest_for(&[row.id])
                .await?
                .into_iter()
                .find(|pursuit| pursuit.ended_at.is_none());
            owned_pursuit.as_ref()
        }
    };
    let Some(pursuit) = pursuit else {
        return Ok(None);
    };
    let Some(round) = GoalRoundRepository::builder()
        .connection(tx)
        .build()
        .latest_for_pursuit(pursuit.id)
        .await?
    else {
        return Ok(None);
    };
    Ok(Some(GoalDoingNow {
        headline: round.headline,
        age: doing_now_age(state.read_time(), round.created_at),
    }))
}

pub(super) fn doing_now_age(now: DateTime<Utc>, at: DateTimeWithTimeZone) -> String {
    let minutes = now
        .signed_duration_since(at.with_timezone(&Utc))
        .num_minutes();
    if minutes < 1 {
        "just now".to_owned()
    } else if minutes < 60 {
        format!("{minutes} min ago")
    } else if minutes < 1_440 {
        format!("{} h ago", minutes / 60)
    } else {
        format!("{} d ago", minutes / 1_440)
    }
}

fn goal_work_from_cache(
    cache: &super::cache::GoalCache,
    goal_id: Uuid,
    shown: u64,
) -> (
    chrono::DateTime<chrono::Utc>,
    GoalWorkCounts,
    Vec<space_task::Model>,
    Vec<space_person_request::Model>,
) {
    let mut counts = GoalWorkCounts::default();
    for task in &cache.tasks {
        match task.state.as_str() {
            "planned" => counts.planned += 1,
            "working" => counts.working += 1,
            "waiting" => counts.waiting += 1,
            "done" => counts.done += 1,
            "failed" => counts.failed += 1,
            "canceled" => counts.canceled += 1,
            _ => {}
        }
    }
    let mut done: Vec<_> = cache
        .tasks
        .iter()
        .filter(|t| t.state == "done")
        .cloned()
        .collect();
    done.sort_by(|a, b| {
        b.ended_at
            .cmp(&a.ended_at)
            .then_with(|| b.number.cmp(&a.number))
    });
    done.truncate(usize::try_from(shown).unwrap_or(usize::MAX));
    let active_task_ids: HashSet<Uuid> = cache
        .tasks
        .iter()
        .filter(|t| matches!(t.state.as_str(), "planned" | "working" | "waiting"))
        .map(|t| t.id)
        .collect();
    let open_questions: Vec<_> = cache
        .effective_requests
        .iter()
        .filter(|r| {
            r.kind == "question"
                && r.status == "pending"
                && (r.from_task_id.is_none() && r.goal_id == Some(goal_id)
                    || r.from_task_id
                        .is_some_and(|id| active_task_ids.contains(&id)))
        })
        .take(usize::try_from(shown).unwrap_or(usize::MAX))
        .cloned()
        .collect();
    (cache.db_now, counts, done, open_questions)
}

async fn goal_work(
    handle: OperationHandle<'_>,
    state: &LibraryState,
    caller: &Caller,
    (goal, words, slug): (&space_goal::Model, Option<&ServerWordsInput>, &str),
    cache: Option<&super::cache::GoalCache>,
) -> Result<GoalWork, GoalError> {
    let tx = handle.transaction();
    let now = state.now_millis()?;
    let timers = &state.settings().core.tasks;
    let shown = timers.goal_items_shown;
    let (db_now, counts, done, open_questions) = match cache {
        Some(cache) => goal_work_from_cache(cache, goal.id, shown),
        None => {
            let db_now = live_database_now(tx).await?;
            let snapshot =
                task_snapshot::for_spaces(tx, &[goal.space_id], None, db_now, timers.claim_lease)
                    .await?;
            let tasks = TaskRepository::builder()
                .token_space(caller.token_space())
                .connection(tx)
                .snapshot(Some(snapshot))
                .build();
            let counts = goal_work_counts(&tasks, goal.id).await?;
            let done = tasks.done_under_goal(goal.id, shown).await?;
            let open_questions = PersonRequestRepository::builder()
                .token_space(caller.token_space())
                .connection(tx)
                .build()
                .open_questions_for_goal(goal.id, db_now, shown)
                .await?;
            (db_now, counts, done, open_questions)
        }
    };
    let results = task_list::summaries(handle, (state, caller), done, (now, db_now, timers))
        .await
        .map_err(anyhow::Error::from)?
        .into_iter()
        .map(|summary| GoalWorkResult {
            task_id: summary.task_id.expose().clone(),
            key: summary.key,
            short_link: summary.short_link,
            title: summary.title,
            review: summary.review_words.unwrap_or_default(),
        })
        .collect();
    let questions = open_questions
        .into_iter()
        .map(|request| goal_question(request, state, (words, slug)))
        .collect();
    Ok(GoalWork {
        counts,
        questions,
        results,
    })
}

fn goal_question(
    request: space_person_request::Model,
    state: &LibraryState,
    (words, slug): (Option<&ServerWordsInput>, &str),
) -> RequestRead<GoalWorkQuestion> {
    if let Some(words) = words {
        return waiting_notice(
            (&request.id.to_string(), Some(slug)),
            words,
            PersonRequestStatus::Pending,
        );
    }
    RequestRead::Full(GoalWorkQuestion {
        id: request.id,
        key: request
            .number
            .map(|number| format_key(KeyKind::Request, number))
            .unwrap_or_default(),
        title: decode_request_prompt(&request, &state.settings().catalogs)
            .map(|decoded| decoded.text)
            .unwrap_or_default(),
        short_link: request_short_link(state.settings(), &request.link_token),
    })
}

async fn goal_work_counts(
    tasks: &TaskRepository<'_, impl sea_orm::ConnectionTrait>,
    goal_id: Uuid,
) -> Result<GoalWorkCounts, GoalError> {
    let mut counts = GoalWorkCounts::default();
    for (state, total) in tasks.goal_work_counts(goal_id).await? {
        let count = u64::try_from(total).unwrap_or(0);
        match state.as_str() {
            "planned" => counts.planned = count,
            "working" => counts.working = count,
            "waiting" => counts.waiting = count,
            "done" => counts.done = count,
            "failed" => counts.failed = count,
            "canceled" => counts.canceled = count,
            _ => {}
        }
    }
    Ok(counts)
}

pub(super) async fn render(
    context: (&DatabaseTransaction, &LibraryState, &Caller),
    row: space_goal::Model,
    space: &AuthorizedSpace,
    version: Option<i64>,
) -> Result<Goal, GoalError> {
    render_with_cache(context, None, row, space, version).await
}

pub(super) async fn render_with_cache(
    context @ (tx, state, caller): (&DatabaseTransaction, &LibraryState, &Caller),
    cache: Option<&super::cache::GoalCache>,
    row: space_goal::Model,
    space: &AuthorizedSpace,
    version: Option<i64>,
) -> Result<Goal, GoalError> {
    let words = match cache {
        Some(cache) => cache.request_words.clone(),
        None => request_words((state, tx), caller).await?,
    };
    render_with_words(context, cache, row, space, (version, words.as_ref())).await
}

type WaitingPursuit = (
    Option<GoalConfirmation>,
    Vec<RequestRead<GoalWaiting>>,
    Option<Pursuit>,
    Option<GoalFinished>,
);

async fn render_waiting_and_pursuit(
    (tx, state, caller): (&DatabaseTransaction, &LibraryState, &Caller),
    cache: Option<&super::cache::GoalCache>,
    (row, space, names): (&space_goal::Model, &AuthorizedSpace, &mut words::Names),
    words: Option<&ServerWordsInput>,
) -> Result<WaitingPursuit, GoalError> {
    let (confirmation, mut waiting) = read_confirmation(
        (tx, state, caller),
        cache,
        (row, names),
        (words, Some(&space.slug)),
    )
    .await?;
    match cache {
        Some(cache) => {
            let rows = cache.gate_approvals_to_stale();
            waiting.extend(super::gates::waiting_from_rows(rows, &cache.people)?);
        }
        None => waiting.extend(super::gates::waiting((tx, state), row).await?),
    }
    let pursuit = match cache {
        Some(cache) => super::pursuit::latest_pursuit_cached(cache, caller)?,
        None => latest_pursuit((tx, state), caller, row.id).await?,
    };
    let finished = words::finished(
        row,
        names,
        pursuit
            .as_ref()
            .and_then(|latest| latest.released_for_confirmation(row)),
    )?;
    Ok((confirmation, waiting, pursuit, finished))
}

async fn terms_at_version(
    tx: &DatabaseTransaction,
    cache: Option<&super::cache::GoalCache>,
    goal_id: Uuid,
    version: i64,
) -> Result<space_goal_terms::Model, GoalError> {
    match cache {
        Some(cache) => cache.terms_at(version).cloned().ok_or(GoalError::NotFound),
        None => terms_at(tx, goal_id, version).await,
    }
}

async fn render_with_words(
    context @ (tx, state, _): (&DatabaseTransaction, &LibraryState, &Caller),
    cache: Option<&super::cache::GoalCache>,
    row: space_goal::Model,
    space: &AuthorizedSpace,
    (version, words): (Option<i64>, Option<&ServerWordsInput>),
) -> Result<Goal, GoalError> {
    let target_version = version.unwrap_or(row.terms_version);
    let terms = terms_at_version(tx, cache, row.id, target_version).await?;
    let (checks, identities, board, mut names) =
        goal_board(context, cache, (&row, space, &terms)).await?;
    let (confirmation, mut waiting, pursuit, finished) =
        render_waiting_and_pursuit(context, cache, (&row, space, &mut names), words).await?;
    let owner = words::person(&names, row.owner_person_id)?;
    let proposed = proposal_view(context, cache, &row, owner.clone(), &mut waiting).await?;
    let pursuer = pursuit.as_ref().and_then(|latest| latest.pursuer(&row));
    let (spend, standing, health, next_update_due) = render_goal_metrics(
        (context, cache),
        (&row, &terms, &space.slug),
        (&names, pursuer.as_ref(), proposed.as_ref()),
        (&confirmation, finished.as_ref()),
        (&mut waiting, words),
    )
    .await?;
    let checks = words::checks(&identities, &checks, &names, &board)?;
    let rendered = rendered_terms(context, cache, (&row, &terms), (checks, &names, &board)).await?;
    let passed = rendered.checks.iter().filter(|c| c.state == PASSED).count();
    let released = pursuit
        .as_ref()
        .and_then(|latest| latest.released(&row, &state.settings().catalogs));
    Ok(present_goal_requests(
        Goal {
            id: row.id,
            key: format_key(KeyKind::Goal, row.number),
            short_link: goal_link(state, &row),
            space: GoalSpace {
                id: row.space_id,
                slug: space.slug.clone(),
            },
            title: terms.title,
            state: enum_value(&row.state)?,
            kind: enum_value(&row.kind)?,
            owner,
            checks_passed: checks_passed(passed, rendered.checks.len()),
            standing,
            spend,
            terms: rendered,
            health,
            pursuer,
            released,
            verifiers: verifiers(context, &row, cache).await?,
            next_update_due,
            waiting,
            proposed: proposed.map(RequestRead::Full),
            changes_waiting: changes_waiting(tx, cache, row.id).await?,
            confirmation,
            finished,
            passed_on: words::passed_on(&row, &names)?,
            created_at: words::api_time(row.created_at),
            updated_at: words::api_time(row.updated_at),
            revision: row.revision,
            raised_request: None,
        },
        words,
    ))
}

type Said<'a> = (&'a Option<GoalConfirmation>, Option<&'a GoalFinished>);
type GoalMetrics = (
    super::GoalSpend,
    Option<GoalStanding>,
    GoalHealth,
    Option<ApiTime>,
);

async fn render_goal_metrics(
    (context @ (tx, state, _), cache): (
        (&DatabaseTransaction, &LibraryState, &Caller),
        Option<&super::cache::GoalCache>,
    ),
    (row, terms, slug): (&space_goal::Model, &space_goal_terms::Model, &str),
    (names, pursuer, proposed): (&words::Names, Option<&GoalPursuer>, Option<&GoalProposed>),
    said: Said<'_>,
    (waiting, words): (
        &mut Vec<RequestRead<GoalWaiting>>,
        Option<&ServerWordsInput>,
    ),
) -> Result<GoalMetrics, GoalError> {
    let owned_inputs;
    let inputs = match cache {
        Some(cache) => &cache.rule_inputs,
        None => {
            owned_inputs = RuleInputs::load((tx, state), from_ref(row)).await?;
            &owned_inputs
        }
    };
    let spend = match cache {
        Some(cache) => {
            super::spend_words::read_cached(context, cache, row, terms, (names, pursuer, inputs))
                .await?
        }
        None => read_spend(context, row, terms, (names, pursuer, inputs)).await?,
    };
    let standing = match cache {
        Some(cache) => super::standing_reads::read_cached(cache, row, &spend)?,
        None => super::standing_reads::read((tx, state.read_time()), row, &spend).await?,
    };
    let health = render_health(context, cache, row, (pursuer.is_some(), said), inputs).await?;
    let (mut health, next_update_due) = match cache {
        Some(cache) => {
            let updates = super::update_reads::from_cache(row, cache);
            let due = updates
                .next_due(row, cache.read_time, pursuer.is_some())?
                .map(words::api_time);
            (updates.health(row, pursuer, health, cache.read_time)?, due)
        }
        None => super::update_reads::read_health((tx, state), row, pursuer, health).await?,
    };
    match cache {
        Some(cache) => {
            super::requests::add_blocks_cached(cache, row, (waiting, &mut health, words, slug))?
        }
        None => {
            super::requests::add_blocks(context, row, (waiting, &mut health, words, slug)).await?
        }
    }
    if let Some(proposed) = proposed {
        health.reason = proposed.reason();
    }
    Ok((spend, standing, health, next_update_due))
}

async fn read_confirmation(
    (tx, state, caller): (&DatabaseTransaction, &LibraryState, &Caller),
    cache: Option<&super::cache::GoalCache>,
    (row, names): (&space_goal::Model, &mut words::Names),
    presentation: (Option<&ServerWordsInput>, Option<&str>),
) -> Result<(Option<GoalConfirmation>, Vec<RequestRead<GoalWaiting>>), GoalError> {
    let owned_answer;
    let answer = match cache {
        Some(cache) => {
            cache
                .latest_achievement_with_names(tx, &caller.tenant_id, names)
                .await?
        }
        None => {
            owned_answer = confirmation::answers(tx, &caller.tenant_id, &[row.id], names)
                .await?
                .remove(&row.id);
            owned_answer.as_ref()
        }
    };
    let (mut confirmation, waiting) =
        confirmation::view(row, answer, (names, caller.person_id()), presentation)?;
    if let Some(GoalConfirmation::NotYet { not_yet }) = &mut confirmation {
        not_yet.after_action = match cache {
            Some(cache) => {
                if let Some(hit) = confirmation::first_after_not_yet(
                    not_yet.at.0,
                    &cache.pursuits,
                    &cache.updates,
                    &cache.plans,
                    &cache.findings,
                ) {
                    let reader = qualifies_for_caller(caller).then_some(caller);
                    let agents = cache.named_agents_in_memory(reader, &[hit.agent_id])?;
                    let by = agents
                        .get(&hit.agent_id)
                        .cloned()
                        .ok_or_else(|| anyhow::anyhow!("Missing Not yet follow-through agent"))?;
                    Some(GoalNotYetAction {
                        kind: hit.kind.into(),
                        at: words::api_time(hit.at),
                        by,
                    })
                } else {
                    None
                }
            }
            None => confirmation::not_yet_after_actions(
                (tx, state, caller),
                &[(row.id, row.space_id, not_yet.at.0)],
            )
            .await?
            .remove(&row.id),
        };
    }
    Ok((confirmation, waiting))
}

fn present_waiting(
    waiting: &mut [RequestRead<GoalWaiting>],
    words: Option<&ServerWordsInput>,
    slug: Option<&str>,
) {
    let Some(words) = words else {
        return;
    };
    for request in waiting {
        if let RequestRead::Full(full) = request {
            *request = waiting_notice(
                (&full.request.id.to_string(), slug),
                words,
                PersonRequestStatus::Pending,
            );
        }
    }
}

fn present_goal_requests(mut goal: Goal, words: Option<&ServerWordsInput>) -> Goal {
    let Some(words) = words else {
        return goal;
    };
    let slug = Some(goal.space.slug.as_str());
    present_waiting(&mut goal.waiting, Some(words), slug);
    if let Some(RequestRead::Full(proposed)) = &goal.proposed {
        goal.proposed = Some(waiting_notice(
            (&proposed.request.id.to_string(), slug),
            words,
            PersonRequestStatus::Pending,
        ));
    }
    if let Some(RequestRead::Waiting { say, .. }) = &goal.proposed {
        goal.health.reason.clone_from(say);
    }
    goal
}

async fn goal_board(
    (tx, state, caller): (&DatabaseTransaction, &LibraryState, &Caller),
    cache: Option<&super::cache::GoalCache>,
    (row, space, terms): (
        &space_goal::Model,
        &AuthorizedSpace,
        &space_goal_terms::Model,
    ),
) -> Result<
    (
        Vec<space_goal_term_check::Model>,
        Vec<space_goal_check::Model>,
        Board,
        words::Names,
    ),
    GoalError,
> {
    if let Some(cache) = cache {
        let checks: Vec<_> = cache
            .term_checks
            .iter()
            .filter(|c| c.version == terms.version)
            .cloned()
            .collect();
        let identities = cache.identities.clone();
        let board = Board::load_with_cache(
            (tx, state, Some(caller)),
            (row, &space.space.name),
            (&checks, terms.version, words::gate_people(terms)?),
            &[],
            cache,
        )
        .await?;
        let ids = words::name_ids((from_ref(row), board.findings()), from_ref(terms), &checks);
        let names = cache
            .people_with_former(tx, &caller.tenant_id, &ids)
            .await?;
        return Ok((checks, identities, board, names));
    }
    load_goal_board((tx, state, caller), row, &space.space.name, terms).await
}

async fn load_goal_board(
    (tx, state, caller): (&DatabaseTransaction, &LibraryState, &Caller),
    row: &space_goal::Model,
    space_name: &str,
    terms: &space_goal_terms::Model,
) -> Result<
    (
        Vec<space_goal_term_check::Model>,
        Vec<space_goal_check::Model>,
        Board,
        words::Names,
    ),
    GoalError,
> {
    let (checks, identities) = check_rows(tx, row.id, terms.version).await?;
    let board = Board::load(
        (tx, state, Some(caller)),
        row,
        space_name,
        (&checks, terms.version, words::gate_people(terms)?),
        &[],
    )
    .await?;
    let names = words::names(
        tx,
        &caller.tenant_id,
        (from_ref(row), board.findings()),
        from_ref(terms),
        &checks,
    )
    .await?;
    Ok((checks, identities, board, names))
}

async fn terms_at(
    tx: &DatabaseTransaction,
    goal: Uuid,
    version: i64,
) -> Result<space_goal_terms::Model, GoalError> {
    GoalTermsRepository::builder()
        .connection(tx)
        .build()
        .at_version(goal, version)
        .await?
        .ok_or(GoalError::NotFound)
}

fn checks_passed(passed: usize, total: usize) -> String {
    format!("Checks {passed} of {total}")
}

async fn no_agent(
    tx: &DatabaseTransaction,
    caller: &Caller,
    space: &AuthorizedSpace,
    goal: &Goal,
    cache: Option<&super::cache::GoalCache>,
) -> Result<Option<GoalNoAgent>, GoalError> {
    if space.role == SpaceRole::Viewer || goal.state != GoalState::Active || goal.pursuer.is_some()
    {
        return Ok(None);
    }
    let person = require_stored_id(caller.person_id())?;
    let owned_agents;
    let agents: Vec<&member::Model> = match cache {
        Some(cache) => cache.active_agents_for_sponsor(person),
        None => {
            owned_agents = MemberRepository::builder()
                .token_space(caller.token_space())
                .connection(tx)
                .build()
                .active_agents_for_sponsor(space.space.id, person)
                .await?;
            owned_agents.iter().collect()
        }
    };
    let needs_connect = !agents.iter().any(|agent| {
        SpaceRole::try_from(agent.role.as_str())
            .is_ok_and(|role| role.for_agent() != SpaceRole::Viewer)
    });
    let read_only = if needs_connect {
        agents
            .iter()
            .filter_map(|agent| agent.agent_name.as_ref())
            .map(|name| format!("{name} can only read in {}.", space.space.name))
            .collect()
    } else {
        Vec::new()
    };
    Ok(Some(GoalNoAgent {
        line: "No agent is working on this yet.".into(),
        prompt: Some(GoalPrompt {
            words: format!("Work on {} in {}:", goal.key, space.slug),
            short_link: goal.short_link.clone(),
        }),
        needs_connect,
        read_only,
    }))
}

fn validate_query(
    query: &GoalQuery,
    (page, largest): (&PageOptions, u16),
) -> Result<(), GoalError> {
    page.validate(largest)
        .map_err(|error| invalid("limit", error.message()))?;
    for (field, value, allowed) in [
        (
            "view",
            query.view.as_deref(),
            &["active", "waiting", "mine", "repeating", "finished"][..],
        ),
        (
            "state",
            query.state.as_deref(),
            &["proposed", "active", "achieved", "dropped", "declined"][..],
        ),
        (
            "health",
            query.health.as_deref(),
            &[
                "off_track",
                "blocked_goal",
                "at_risk",
                "update_missing",
                "on_track",
                "proposed",
            ][..],
        ),
        ("order", query.order.as_deref(), &["health", "deadline"][..]),
    ] {
        if value.is_some_and(|value| !allowed.contains(&value)) {
            return Err(invalid(
                field,
                message!(messages, "core-validation-failed-goal-supported-value"),
            ));
        }
    }
    Ok(())
}

async fn list_in_spaces(
    (handle, state, caller): (OperationHandle<'_>, &LibraryState, &Caller),
    spaces: &[Uuid],
    (query, page): (GoalQuery, PageOptions),
    scope: ListScope,
) -> Result<GoalPage, GoalError> {
    let namespace = matches!(scope, ListScope::Namespace);
    let can_set = !matches!(scope, ListScope::Space(_, SpaceRole::Viewer)) && !caller.is_agent();
    validate_query(&query, (&page, state.settings().core.pages.largest))?;
    let tx = handle.transaction();
    let own = namespace || query.view.as_deref() == Some("mine");
    let explicit_owner = owner_filter(tx, caller, query.owner.as_deref()).await?;
    let explicit_pursuers = pursuer_filter(tx, caller, spaces, query.pursuer.as_deref()).await?;
    let target = match scope {
        ListScope::Namespace => format!("namespace:{}", caller.tenant_id),
        ListScope::Space(id, _) => format!("space:{id}"),
    };
    let bound = (
        explicit_owner,
        explicit_pursuers.as_deref(),
        query.view.as_deref(),
        query.state.as_deref(),
        query.health.as_deref(),
        query.order.as_deref(),
    );
    let binding = cursor_binding(format!("goals:{target}:{bound:?}"), 1, caller);
    let after = position(&binding, page.cursor.as_deref())?;
    let filter = apply_own_filter((explicit_owner, explicit_pursuers), caller, own)?;
    let empty = Vec::new();
    let states = states(&query);
    let mut rows = GoalRepository::builder()
        .connection(tx)
        .build()
        .page(GoalPageQuery {
            spaces: if filter.excludes_all { &empty } else { spaces },
            states: &states,
            owner: filter.owner,
            pursuers: filter.pursuers.as_deref(),
            health: query.health.as_deref(),
            standing: query.view.as_deref() == Some("repeating"),
            waiting: query.view.as_deref() == Some("waiting"),
            deadline: query.order.as_deref() == Some("deadline"),
            after,
            limit: page.page_size + 1,
            finished_since: (state.read_time() - state.settings().core.tasks.goals_done_shown_for)
                .fixed_offset(),
        })
        .await?;
    let more = rows.len() as u64 > page.page_size;
    rows.truncate(page.page_size as usize);
    let pairs: Vec<_> = rows.iter().map(|row| (row.id, row.terms_version)).collect();
    let terms = GoalTermsRepository::builder()
        .connection(tx)
        .build()
        .current_for(&pairs)
        .await?;
    let next_cursor = page_cursor(&binding, &rows, &terms, (more, query.order.as_deref()))?;
    let items = summaries(tx, state, caller, rows, terms).await?;
    Ok(GoalPage {
        empty: (items.is_empty() && query.view.is_none()).then(|| "No goals yet".into()),
        items,
        next_cursor,
        can_set,
    })
}

/// An agent's own goals are those it pursues; a person's are those they own.
fn apply_own_filter(
    (owner, pursuers): (Option<Uuid>, Option<Vec<Uuid>>),
    caller: &Caller,
    own: bool,
) -> Result<PeopleFilter, GoalError> {
    if !own {
        return Ok(PeopleFilter {
            owner,
            pursuers,
            excludes_all: false,
        });
    }
    if let Some(agent) = caller.agent_id() {
        let named = pursuers.is_none_or(|ids| ids.contains(&agent));
        return Ok(PeopleFilter {
            owner,
            pursuers: Some(vec![agent]),
            excludes_all: !named,
        });
    }
    let person = require_stored_id(caller.person_id())?;
    Ok(PeopleFilter {
        owner: Some(person),
        pursuers,
        excludes_all: owner.is_some_and(|id| id != person),
    })
}

/// The agents a `pursuer` query names: an ID, a bare name, or the reader's form.
async fn pursuer_filter(
    tx: &DatabaseTransaction,
    caller: &Caller,
    spaces: &[Uuid],
    pursuer: Option<&str>,
) -> Result<Option<Vec<Uuid>>, GoalError> {
    let Some(pursuer) = pursuer else {
        return Ok(None);
    };
    match Reference::parse(pursuer) {
        Reference::Id(id) => return Ok(Some(vec![id])),
        Reference::Name(name) if is_id_shaped(name) => return Ok(Some(Vec::new())),
        Reference::Name(_) => {}
    }
    let active: HashSet<Uuid> = GoalPursuitRepository::builder()
        .token_space(caller.token_space())
        .connection(tx)
        .build()
        .active_agent_ids(spaces)
        .await?
        .into_iter()
        .collect();
    if active.is_empty() {
        return Ok(Some(Vec::new()));
    }
    let query = pursuer.to_lowercase();
    let bare = agent_names(tx, spaces).await?;
    let shown = agent_names_for(tx, &caller.tenant_id, spaces, caller.person_id()).await?;
    let mut matches: Vec<(Uuid, String)> = bare
        .into_iter()
        .filter(|(id, _)| active.contains(id))
        .filter_map(|(id, name)| {
            let reader_name = shown.get(&id)?;
            matches_agent_query(&name, Some(reader_name.as_str()), &query)
                .then(|| (id, reader_name.clone()))
        })
        .collect();
    if matches.len() > 1 {
        matches.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
        let list = matches
            .into_iter()
            .map(|(id, name)| format!("{name} ({id})"))
            .collect::<Vec<_>>()
            .join(", ");
        return Err(GoalError::Validation {
            field: "pursuer".into(),
            detail: message!(
                messages,
                "core-validation-failed-goal-pursuer-ambiguous",
                pursuer = MessageValue::Text(pursuer.to_owned()),
                list = MessageValue::Text(list)
            ),
        });
    }
    Ok(Some(matches.into_iter().map(|(id, _)| id).collect()))
}

async fn owner_filter(
    tx: &DatabaseTransaction,
    caller: &Caller,
    owner: Option<&str>,
) -> Result<Option<Uuid>, GoalError> {
    let Some(owner) = owner else {
        return Ok(None);
    };
    let name = match Reference::parse(owner) {
        Reference::Id(id) => return Ok(Some(id)),
        Reference::Name(name) if is_id_shaped(name) => return Ok(Some(Uuid::nil())),
        Reference::Name(name) => name,
    };
    Ok(Some(
        person_by_username(tx, &caller.tenant_id, name)
            .await?
            .and_then(|person| Uuid::parse_str(&person.id).ok())
            .unwrap_or(Uuid::nil()),
    ))
}

fn states(query: &GoalQuery) -> Vec<&str> {
    let allowed = match query.view.as_deref() {
        Some("active") => vec!["active"],
        Some("finished") => vec!["achieved", "dropped"],
        _ if query.state.as_deref() == Some("declined") => vec!["declined"],
        _ => vec!["active", "proposed", "achieved", "dropped"],
    };
    match query.state.as_deref() {
        Some(state) if allowed.contains(&state) => vec![state],
        Some(_) => Vec::new(),
        None => allowed,
    }
}

fn cursor_sort(
    row: &space_goal::Model,
    terms: &[space_goal_terms::Model],
    order: Option<&str>,
) -> Result<String, GoalError> {
    let sort = if order == Some("deadline") {
        terms
            .iter()
            .find(|terms| terms.goal_id == row.id)
            .and_then(|terms| terms.deadline.clone())
            .unwrap_or_else(|| "9999-12-31".into())
    } else {
        goal_rank(&row.state, row.health.as_deref()).to_string()
    };
    serde_json::to_string(&(sort, row.number)).map_err(|error| anyhow::Error::from(error).into())
}

pub(in crate::domain) async fn summaries(
    tx: &DatabaseTransaction,
    state: &LibraryState,
    caller: &Caller,
    rows: Vec<space_goal::Model>,
    terms: Vec<space_goal_terms::Model>,
) -> Result<Vec<GoalSummary>, GoalError> {
    let updates = super::update_reads::load(tx, state, &rows).await?;
    summaries_with_updates((tx, state, caller), rows, terms, &updates).await
}

pub(in crate::domain) async fn summaries_with_updates(
    context @ (_, state, caller): (&DatabaseTransaction, &LibraryState, &Caller),
    rows: Vec<space_goal::Model>,
    terms: Vec<space_goal_terms::Model>,
    updates: &super::update_reads::UpdateReads,
) -> Result<Vec<GoalSummary>, GoalError> {
    let mut lookups = summary_lookups(context, &rows, &terms).await?;
    let mut terms_by_goal: HashMap<Uuid, space_goal_terms::Model> =
        terms.into_iter().map(|t| (t.goal_id, t)).collect();
    let now = state.read_time();
    rows.into_iter()
        .map(|row| {
            let deadline = terms_by_goal.remove(&row.id).and_then(|t| t.deadline);
            summary_item(state, caller, updates, &mut lookups, (row, deadline, now))
        })
        .collect()
}

fn summary_item(
    state: &LibraryState,
    caller: &Caller,
    updates: &super::update_reads::UpdateReads,
    lookups: &mut SummaryLookups,
    (row, deadline, now): (space_goal::Model, Option<String>, DateTime<Utc>),
) -> Result<GoalSummary, GoalError> {
    let owner = words::person(&lookups.names, row.owner_person_id)?;
    let pursuer = lookups.pursuers.remove(&row.id);
    let spend = lookups
        .spends
        .remove(&row.id)
        .ok_or_else(|| anyhow::anyhow!("Missing goal spend"))?;
    let (confirmation, finished, waiting, health) = summary_state_words(
        caller,
        updates,
        lookups,
        (&row, &owner, pursuer.as_ref(), now),
    )?;
    let (check_states, checks_passed_count) =
        summary_check_states(row.id, &lookups.standings, &lookups.checks);
    let checks_total_count = check_states.len();
    Ok(GoalSummary {
        id: row.id,
        key: format_key(KeyKind::Goal, row.number),
        short_link: goal_link(state, &row),
        space: summary_space(&row, &lookups.slugs)?,
        title: row.title.clone(),
        state: enum_value(&row.state)?,
        kind: enum_value(&row.kind)?,
        deadline,
        owner,
        health,
        checks_passed: checks_passed(checks_passed_count, checks_total_count),
        check_states,
        checks_passed_count,
        checks_total_count,
        standing: lookups.standing.remove(&row.id),
        spend,
        pursuer,
        update_age: updates.age(row.id, now),
        waiting,
        confirmation,
        finished,
        passed_on: words::passed_on(&row, &lookups.names)?,
    })
}

type SummaryWords = (
    Option<GoalConfirmation>,
    Option<GoalFinished>,
    Vec<RequestRead<GoalWaiting>>,
    GoalHealth,
);

fn summary_state_words(
    caller: &Caller,
    updates: &super::update_reads::UpdateReads,
    lookups: &mut SummaryLookups,
    (row, owner, pursuer, now): (
        &space_goal::Model,
        &PersonRef,
        Option<&GoalPursuer>,
        DateTime<Utc>,
    ),
) -> Result<SummaryWords, GoalError> {
    let presentation = (
        lookups.words.as_ref(),
        lookups.slugs.get(&row.space_id).map(String::as_str),
    );
    let (mut confirmation, confirmation_waiting) = confirmation::view(
        row,
        lookups.answers.get(&row.id),
        (&lookups.names, caller.person_id()),
        presentation,
    )?;
    if let Some(GoalConfirmation::NotYet { not_yet }) = &mut confirmation {
        not_yet.after_action = lookups.after_actions.remove(&row.id);
    }
    let released_agent = lookups
        .pursuits
        .get(&row.id)
        .and_then(|latest| latest.released_for_confirmation(row));
    let finished = words::finished(row, &lookups.names, released_agent)?;
    let instead = lookups
        .proposals
        .get(&row.id)
        .map(|proposed| proposal_reason(proposed, presentation))
        .or_else(|| said_instead(&confirmation, finished.as_ref(), &row.state));
    let base_health = summary_health(
        updates,
        (row, pursuer),
        (instead, &lookups.health_reads, now),
    )?;
    let open = lookups.open_requests.remove(&row.id).unwrap_or_default();
    let (mut waiting, blocks) =
        summary_waiting(open, &lookups.request_names, owner, confirmation_waiting)?;
    let health = word_blocks(base_health, &blocks, now, presentation);
    present_waiting(&mut waiting, presentation.0, presentation.1);
    Ok((confirmation, finished, waiting, health))
}

struct SummaryLookups {
    checks: Vec<space_goal_term_check::Model>,
    names: words::Names,
    answers: BTreeMap<Uuid, space_person_request::Model>,
    after_actions: HashMap<Uuid, GoalNotYetAction>,
    open_requests: HashMap<Uuid, Vec<space_person_request::Model>>,
    request_names: words::Names,
    standings: HashMap<(Uuid, Uuid), String>,
    slugs: HashMap<Uuid, String>,
    words: Option<ServerWordsInput>,
    pursuits: HashMap<Uuid, Pursuit>,
    pursuers: HashMap<Uuid, GoalPursuer>,
    proposals: HashMap<Uuid, GoalProposed>,
    spends: HashMap<Uuid, super::GoalSpend>,
    standing: HashMap<Uuid, GoalStanding>,
    health_reads: HashMap<Uuid, super::health_reads::HealthRead>,
}

async fn summary_lookups(
    context @ (tx, state, caller): (&DatabaseTransaction, &LibraryState, &Caller),
    rows: &[space_goal::Model],
    terms: &[space_goal_terms::Model],
) -> Result<SummaryLookups, GoalError> {
    let pairs: Vec<_> = rows.iter().map(|row| (row.id, row.terms_version)).collect();
    let now = state.read_time();
    let checks = GoalTermCheckRepository::builder()
        .connection(tx)
        .build()
        .for_versions(&pairs)
        .await?;
    let (names, answers) = named_answers(tx, &caller.tenant_id, (rows, terms, &checks)).await?;
    let not_yet_goals: Vec<_> = rows
        .iter()
        .filter_map(|row| {
            confirmation::active_not_yet_at(row, answers.get(&row.id))
                .map(|at| (row.id, row.space_id, at))
        })
        .collect();
    let after_actions = confirmation::not_yet_after_actions(context, &not_yet_goals).await?;
    let (open_requests, request_names) =
        open_goal_requests(tx, &caller.tenant_id, rows, now).await?;
    let standings = check_standings(tx, &pairs, now).await?;
    let slugs = space_slugs(tx, rows).await?;
    let words = request_words((state, tx), caller).await?;
    let (pursuits, pursuers) = pursuits_and_pursuers((tx, state), caller, rows).await?;
    let proposals = super::proposal::views((tx, state, caller), rows).await?;
    let inputs = RuleInputs::load((tx, state), rows).await?;
    let spends = read_spends(context, rows, terms, (&names, &pursuers, &inputs)).await?;
    let standing = super::standing_reads::reads(tx, rows, &spends, now).await?;
    let health_reads =
        super::health_reads::load((tx, state, Some(caller)), rows, &inputs, now).await?;
    Ok(SummaryLookups {
        checks,
        names,
        answers,
        after_actions,
        open_requests,
        request_names,
        standings,
        slugs,
        words,
        pursuits,
        pursuers,
        proposals,
        spends,
        standing,
        health_reads,
    })
}

/// How many checks of each goal stand passed.
async fn check_rows(
    tx: &DatabaseTransaction,
    goal: Uuid,
    version: i64,
) -> Result<
    (
        Vec<space_goal_term_check::Model>,
        Vec<space_goal_check::Model>,
    ),
    GoalError,
> {
    let checks = GoalTermCheckRepository::builder()
        .connection(tx)
        .build()
        .at_version(goal, version)
        .await?;
    let identities = GoalCheckRepository::builder()
        .connection(tx)
        .build()
        .for_goal(goal)
        .await?;
    Ok((checks, identities))
}

async fn named_answers(
    tx: &DatabaseTransaction,
    tenant: &str,
    (rows, terms, checks): (
        &[space_goal::Model],
        &[space_goal_terms::Model],
        &[space_goal_term_check::Model],
    ),
) -> Result<(words::Names, BTreeMap<Uuid, space_person_request::Model>), GoalError> {
    let mut names = words::names(tx, tenant, (rows, iter::empty()), terms, checks).await?;
    let ids: Vec<_> = rows.iter().map(|row| row.id).collect();
    let answers = confirmation::answers(tx, tenant, &ids, &mut names).await?;
    Ok((names, answers))
}

/// Passed and total checks of each goal at the given terms version.
pub(in crate::domain) async fn check_counts(
    tx: &DatabaseTransaction,
    pairs: &[(Uuid, i64)],
    now: chrono::DateTime<Utc>,
) -> Result<HashMap<Uuid, (usize, usize)>, GoalError> {
    let standings = check_standings(tx, pairs, now).await?;
    let mut counts: HashMap<Uuid, (usize, usize)> = HashMap::new();
    for check in GoalTermCheckRepository::builder()
        .connection(tx)
        .build()
        .for_versions(pairs)
        .await?
    {
        let entry = counts.entry(check.goal_id).or_default();
        entry.1 += 1;
        if standings
            .get(&(check.goal_id, check.check_id))
            .is_some_and(|state| state == PASSED)
        {
            entry.0 += 1;
        }
    }
    Ok(counts)
}

async fn check_standings(
    tx: &DatabaseTransaction,
    pairs: &[(Uuid, i64)],
    now: chrono::DateTime<Utc>,
) -> Result<HashMap<(Uuid, Uuid), String>, GoalError> {
    let bounds = super::periods::finding_bounds(
        tx,
        &pairs.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
        now,
    )
    .await?;
    let standings = GoalFindingRepository::builder()
        .connection(tx)
        .build()
        .states_at(pairs, &bounds)
        .await?;
    Ok(standings
        .into_iter()
        .map(|standing| ((standing.goal_id, standing.check_id), standing.state))
        .collect())
}

async fn space_slugs(
    tx: &DatabaseTransaction,
    rows: &[space_goal::Model],
) -> Result<HashMap<Uuid, String>, GoalError> {
    let spaces: Vec<_> = rows.iter().map(|row| row.space_id).collect();
    Ok(SpaceSlugRepository::builder()
        .connection(tx)
        .build()
        .current_of(&spaces)
        .await?
        .into_iter()
        .map(|row| (row.space_id, row.slug))
        .collect())
}

struct PeopleFilter {
    owner: Option<Uuid>,
    pursuers: Option<Vec<Uuid>>,
    excludes_all: bool,
}

enum ListScope {
    Namespace,
    Space(Uuid, SpaceRole),
}

fn position(
    binding: &CursorBinding,
    cursor: Option<&str>,
) -> Result<Option<(String, i64, Uuid)>, GoalError> {
    decode_keyset(
        binding,
        cursor,
        invalid("cursor", message!(lorebay_http, "validation-failed-cursor")),
    )?
    .map(|position| {
        let SortKey::Text(value) = position.sort_key else {
            return Err(invalid(
                "cursor",
                message!(messages, "core-validation-failed-goal-cursor"),
            ));
        };
        let (sort, number): (String, i64) = serde_json::from_str(&value).map_err(|_| {
            invalid(
                "cursor",
                message!(messages, "core-validation-failed-goal-cursor"),
            )
        })?;
        Ok((sort, number, position.id))
    })
    .transpose()
}

fn page_cursor(
    binding: &CursorBinding,
    rows: &[space_goal::Model],
    terms: &[space_goal_terms::Model],
    (more, order): (bool, Option<&str>),
) -> Result<Option<String>, GoalError> {
    Ok(if more {
        rows.last()
            .map(|row| cursor_sort(row, terms, order))
            .transpose()?
            .zip(rows.last())
            .map(|(sort, row)| encode_keyset(binding, SortKey::Text(sort), row.id))
    } else {
        None
    })
}

/// What a goal reads as in place of a health rule's reason: its wait, or that it was achieved.
fn said_instead(
    confirmation: &Option<GoalConfirmation>,
    finished: Option<&GoalFinished>,
    state: &str,
) -> Option<String> {
    match confirmation {
        Some(GoalConfirmation::Label { label }) => Some(label.clone()),
        _ => finished
            .filter(|_| state == "achieved")
            .map(|finished| finished.words.clone()),
    }
}

async fn render_health(
    context: (&DatabaseTransaction, &LibraryState, &Caller),
    cache: Option<&super::cache::GoalCache>,
    row: &space_goal::Model,
    (pursued, (confirmation, finished)): (bool, (&Option<GoalConfirmation>, Option<&GoalFinished>)),
    inputs: &RuleInputs,
) -> Result<(GoalHealth, Option<String>), GoalError> {
    let (tx, state, caller) = context;
    let reads = match cache {
        Some(cache) => {
            super::health_reads::load_from_cache((state, Some(caller)), row, inputs, cache, true)?
        }
        None => {
            super::health_reads::load(
                (tx, state, Some(caller)),
                from_ref(row),
                inputs,
                state.read_time(),
            )
            .await?
        }
    };
    let read = reads
        .get(&row.id)
        .ok_or_else(|| anyhow::anyhow!("Missing goal health words"))?;
    let instead = said_instead(confirmation, finished, &row.state);
    Ok((words::health(row, pursued, instead.clone(), read)?, instead))
}

fn summary_space(
    row: &space_goal::Model,
    slugs: &HashMap<Uuid, String>,
) -> Result<GoalSpace, GoalError> {
    Ok(GoalSpace {
        id: row.space_id,
        slug: slugs
            .get(&row.space_id)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("Missing goal space slug"))?,
    })
}

fn summary_health(
    updates: &super::update_reads::UpdateReads,
    (row, pursuer): (&space_goal::Model, Option<&GoalPursuer>),
    (instead, reads, now): (
        Option<String>,
        &HashMap<Uuid, super::health_reads::HealthRead>,
        chrono::DateTime<chrono::Utc>,
    ),
) -> Result<GoalHealth, GoalError> {
    let read = reads
        .get(&row.id)
        .ok_or_else(|| anyhow::anyhow!("Missing goal health words"))?;
    let base = words::health(row, pursuer.is_some(), instead.clone(), read)?;
    updates.health(row, pursuer, (base, instead), now)
}

fn summary_check_states(
    goal_id: Uuid,
    standings: &HashMap<(Uuid, Uuid), String>,
    checks: &[space_goal_term_check::Model],
) -> (Vec<String>, usize) {
    let mut states = Vec::new();
    let mut passed = 0;
    for check in checks.iter().filter(|check| check.goal_id == goal_id) {
        let state = standings
            .get(&(goal_id, check.check_id))
            .map_or(NOT_CHECKED, String::as_str);
        if state == PASSED {
            passed += 1;
        }
        states.push(state.to_owned());
    }
    (states, passed)
}

fn summary_waiting(
    open: Vec<space_person_request::Model>,
    request_names: &words::Names,
    owner: &PersonRef,
    mut waiting: Vec<RequestRead<GoalWaiting>>,
) -> Result<(Vec<RequestRead<GoalWaiting>>, Vec<GoalWaiting>), GoalError> {
    let mut gate_approvals = Vec::new();
    let mut proposals = Vec::new();
    let mut blocks = Vec::new();
    let mut check_waits = Vec::new();
    for row in open {
        match row.kind.as_str() {
            "approval" if row.gate.is_some() => gate_approvals.push(row),
            "goal_proposal" | "goal_change" => proposals.push(row),
            "blocked_goal" | "ownership" => blocks.push(row),
            "question" | "approval" if request_check_id(&row).is_some() => check_waits.push(row),
            _ => {}
        }
    }
    gate_approvals.sort_by_key(|row| row.id);
    for row in gate_approvals {
        waiting.push(RequestRead::Full(super::requests::waiting_row(
            row,
            request_names,
        )?));
    }
    proposals.sort_by_key(|row| Reverse((row.created_at, row.id)));
    for row in proposals {
        waiting.push(RequestRead::Full(super::proposal::waiting(
            &row,
            owner.clone(),
        )));
    }
    let blocks = blocks
        .into_iter()
        .map(|row| super::requests::waiting_row(row, request_names))
        .collect::<Result<Vec<_>, _>>()?;
    waiting.extend(blocks.iter().cloned().map(RequestRead::Full));
    for row in check_waits {
        waiting.push(RequestRead::Full(super::requests::waiting_row(
            row,
            request_names,
        )?));
    }
    Ok((waiting, blocks))
}

async fn terms_relayer(
    (tx, state, caller): (&DatabaseTransaction, &LibraryState, &Caller),
    goal: &space_goal::Model,
    terms: &space_goal_terms::Model,
) -> Result<Option<GoalRelayed>, GoalError> {
    let Some(id) = terms.decision_id else {
        return Ok(None);
    };
    let Some(relay) = crate::repository::RequestRelayRepository::builder()
        .connection(tx)
        .build()
        .by_ids(goal.tenant_id, &[id])
        .await?
        .into_iter()
        .next()
    else {
        return Ok(None);
    };
    if relay.voided_at.is_some() {
        return Ok(None);
    }
    let mut agents = super::pursuit::named_agents(
        (tx, state),
        &caller.tenant_id,
        &[goal.space_id],
        &[relay.agent_id],
        None,
    )
    .await?;
    let by = agents.remove(&relay.agent_id).ok_or(GoalError::NotFound)?;
    Ok(Some(GoalRelayed {
        by,
        reply: relay.quote.unwrap_or_default(),
    }))
}

async fn proposal_view(
    (tx, state, caller): (&DatabaseTransaction, &LibraryState, &Caller),
    cache: Option<&super::cache::GoalCache>,
    goal: &space_goal::Model,
    owner: PersonRef,
    waiting: &mut Vec<RequestRead<GoalWaiting>>,
) -> Result<Option<GoalProposed>, GoalError> {
    let requests = match cache {
        Some(cache) => cache.proposal_requests(),
        None => super::proposal::requests(tx, &[goal.id]).await?,
    };
    waiting.extend(
        requests
            .iter()
            .filter(|r| r.status == "pending")
            .map(|r| RequestRead::Full(super::proposal::waiting(r, owner.clone()))),
    );
    Ok(match cache {
        Some(cache) => super::proposal::views_from_cache(cache, caller, goal, &requests)?,
        None => {
            super::proposal::views_for_requests((tx, state, caller), from_ref(goal), &requests)
                .await?
        }
    }
    .remove(&goal.id))
}

fn goal_link(state: &LibraryState, goal: &space_goal::Model) -> String {
    short_link_address(&state.settings().web_base, LinkKind::Goal, &goal.link_token)
}

pub(super) async fn request_words(
    (state, tx): (&LibraryState, &DatabaseTransaction),
    caller: &Caller,
) -> Result<Option<ServerWordsInput>, GoalError> {
    task_request_words((state, tx), caller)
        .await
        .map_err(|error| {
            error
                .downcast::<CallerError>()
                .map_or_else(GoalError::Internal, GoalError::Caller)
        })
}

fn proposal_reason(
    proposed: &GoalProposed,
    (words, slug): (Option<&ServerWordsInput>, Option<&str>),
) -> String {
    match words {
        Some(words) => {
            waiting_notice_parts(
                (&proposed.request.id.to_string(), slug),
                words,
                PersonRequestStatus::Pending,
            )
            .0
        }
        None => proposed.reason(),
    }
}

pub(super) async fn render_draft(
    context @ (tx, state, caller): (&DatabaseTransaction, &LibraryState, &Caller),
    row: &space_goal::Model,
    (space, draft): (&AuthorizedSpace, &super::change::Draft),
) -> Result<Goal, GoalError> {
    let mut draft = draft.clone();
    super::change::merge_identities(tx, row.id, &mut draft).await?;
    let mut goal = Box::pin(render(context, row.clone(), space, None)).await?;
    let mut inputs = RuleInputs::load((tx, state), from_ref(row)).await?;
    inputs.serving.retain(|(_, _, number)| {
        draft.identities.iter().any(|id| {
            id.number == *number && draft.checks.iter().any(|check| check.check_id == id.id)
        })
    });
    goal.health = draft_health(context, row, (&draft, &goal), &inputs).await?;
    for check in &mut draft.checks {
        if check.wording_version == 0 {
            check.wording_version = row.terms_version + 1;
        }
    }
    let board = Board::load(
        (tx, state, Some(caller)),
        row,
        &space.space.name,
        (
            &draft.checks,
            row.terms_version,
            words::gate_people(&draft.terms)?,
        ),
        &[],
    )
    .await?;
    let names = words::names(
        tx,
        &caller.tenant_id,
        (from_ref(row), board.findings()),
        from_ref(&draft.terms),
        &draft.checks,
    )
    .await?;
    let checks = words::checks(&draft.identities, &draft.checks, &names, &board)?;
    goal.spend = super::spend_words::read(
        context,
        row,
        &draft.terms,
        (&names, goal.pursuer.as_ref(), &inputs),
    )
    .await?;
    goal.checks_passed = checks_passed(
        checks.iter().filter(|check| check.state == PASSED).count(),
        checks.len(),
    );
    goal.title = draft.terms.title.clone();
    goal.terms = words::terms(&draft.terms, checks, &names, &board)?;
    Ok(goal)
}

async fn taken_back_actor_name(
    tx: &DatabaseTransaction,
    cache: Option<&super::cache::GoalCache>,
    tenant_id: Uuid,
    voided_by: Option<Uuid>,
) -> Result<String, GoalError> {
    let ids: Vec<_> = voided_by.into_iter().map(|id| id.to_string()).collect();
    let names = match cache {
        Some(cache) => cache.people_names(tx, &tenant_id.to_string(), &ids).await?,
        None => crate::people_names(tx, &tenant_id.to_string(), &ids).await?,
    };
    Ok(voided_by
        .and_then(|id| names.get(&id.to_string()))
        .cloned()
        .unwrap_or_default())
}

async fn taken_back(
    (tx, _state): (&DatabaseTransaction, &LibraryState),
    cache: Option<&super::cache::GoalCache>,
    row: &space_goal::Model,
    terms: &space_goal_terms::Model,
) -> Result<Option<super::GoalTakenBack>, GoalError> {
    let Some(decision) = terms.takes_back_decision_id else {
        return Ok(None);
    };
    let Some(relay) = crate::repository::RequestRelayRepository::builder()
        .connection(tx)
        .build()
        .by_ids(row.tenant_id, &[decision])
        .await?
        .into_iter()
        .next()
    else {
        return Ok(None);
    };
    let who = taken_back_actor_name(tx, cache, row.tenant_id, relay.voided_by).await?;
    let undone = match cache {
        Some(cache) => cache
            .terms
            .iter()
            .find(|t| t.decision_id == Some(decision))
            .cloned(),
        None => {
            crate::repository::GoalTermsRepository::builder()
                .connection(tx)
                .build()
                .by_decision(row.id, decision)
                .await?
        }
    };
    let (words, canceled_tasks) = match undone {
        Some(undone) => (
            lorebay_messages::message!(
                messages,
                "goal-terms-taken-back",
                version = lorebay_messages::Value::Count(undone.version),
                person = lorebay_messages::Value::Text(who)
            )
            .english(),
            Vec::new(),
        ),
        None => (
            lorebay_messages::message!(
                messages,
                "goal-drop-taken-back",
                person = lorebay_messages::Value::Text(who)
            )
            .english(),
            canceled_tasks(tx, row.id, &relay).await?,
        ),
    };
    Ok(Some(super::GoalTakenBack {
        words,
        canceled_tasks,
    }))
}

async fn rendered_terms(
    context @ (tx, state, _caller): (&DatabaseTransaction, &LibraryState, &Caller),
    cache: Option<&super::cache::GoalCache>,
    (goal, terms): (&space_goal::Model, &space_goal_terms::Model),
    (checks, names, board): (Vec<super::GoalCheck>, &words::Names, &Board),
) -> Result<super::GoalTerms, GoalError> {
    let relayed = terms_relayer(context, goal, terms).await?;
    let taken_back = taken_back((tx, state), cache, goal, terms).await?;
    let mut rendered = words::terms(terms, checks, names, board)?;
    rendered.made.relayed = relayed;
    rendered.made.taken_back = taken_back;
    Ok(rendered)
}

async fn changes_waiting(
    tx: &DatabaseTransaction,
    cache: Option<&super::cache::GoalCache>,
    goal: Uuid,
) -> Result<Option<String>, GoalError> {
    let owned_requests;
    let requests = match cache {
        Some(cache) => &cache.raw_requests,
        None => {
            owned_requests = proposal::requests(tx, &[goal]).await?;
            &owned_requests
        }
    };
    let count = requests
        .iter()
        .filter(|r| r.goal_id == Some(goal) && r.kind == "goal_change" && r.status == "pending")
        .count();
    Ok((count > 0).then(|| {
        lorebay_messages::message!(
            messages,
            "goal-changes-waiting",
            count = lorebay_messages::Value::Count(i64::try_from(count).unwrap_or(i64::MAX))
        )
        .english()
    }))
}

fn draft_spend(draft: &super::change::Draft, goal: &Goal) -> Option<(f64, f64)> {
    draft
        .terms
        .budget_amount
        .zip(draft.terms.budget_unit.as_deref())
        .map(|(budget, unit)| {
            (
                goal.spend
                    .figures
                    .iter()
                    .filter(|f| f.unit.eq_ignore_ascii_case(unit))
                    .map(|f| f.amount)
                    .sum(),
                budget,
            )
        })
}

async fn draft_health(
    (tx, state, caller): (&DatabaseTransaction, &LibraryState, &Caller),
    row: &space_goal::Model,
    (draft, goal): (&super::change::Draft, &Goal),
    inputs: &RuleInputs,
) -> Result<super::GoalHealth, GoalError> {
    let mut derived = draft_derived((tx, state, caller), row, (draft, goal), inputs).await?;
    let latest = latest_pursuit((tx, state), caller, row.id).await?;
    let mut updates = super::update_reads::load(tx, state, from_ref(row)).await?;
    if draft.checks.iter().any(|check| check.wording_version == 0) {
        updates.updates.remove(&row.id);
    }
    let reset_at = super::health::check_reset_times(tx, &[(row.id, row.terms_version)])
        .await?
        .get(&row.id)
        .copied();
    let now = state.read_time();
    let rests = super::requests::rest_until(tx, &[row.id], now).await?;
    super::health::apply_periods(
        (
            updates.active_rows(row),
            updates
                .updates
                .get(&row.id)
                .filter(|u| super::health::update_is_current(u, reset_at)),
        ),
        row,
        latest.as_ref().map(|p| &p.row),
        (now, rests.get(&row.id).copied(), false),
        &mut derived,
    );
    let mut facts = row.clone();
    facts.health = derived.health();
    facts.health_rules = derived.rules_json();
    let reads = super::health_reads::load_with_terms(
        (tx, state, Some(caller)),
        from_ref(&facts),
        inputs,
        from_ref(&draft.terms),
        state.read_time(),
    )
    .await?;
    let read = reads.get(&row.id).ok_or(GoalError::NotFound)?;
    let health = words::health(&facts, goal.pursuer.is_some(), None, read)?;
    updates.health(
        &facts,
        goal.pursuer.as_ref(),
        (health, None),
        state.read_time(),
    )
}

async fn draft_derived(
    (tx, state, caller): (&DatabaseTransaction, &LibraryState, &Caller),
    row: &space_goal::Model,
    (draft, goal): (&super::change::Draft, &Goal),
    inputs: &RuleInputs,
) -> Result<super::health::Derived, GoalError> {
    let standings = draft_standings(tx, row, draft, state.read_time()).await?;
    let latest = latest_pursuit((tx, state), caller, row.id).await?;
    let spend = draft_spend(draft, goal);
    let waiting = confirmation::draft_waiting(tx, row, (draft.checks.len(), &standings)).await?;
    let mut derived = super::health::for_goal(
        row,
        &draft.terms,
        (latest.as_ref().map(|p| &p.row), waiting),
        (&standings, spend),
        (state.read_time(), state.settings().core.tasks.stalled_after),
    );
    inputs.apply(
        (
            row,
            &draft.terms,
            latest
                .as_ref()
                .map(|p| &p.row)
                .filter(|p| p.ended_at.is_none()),
        ),
        &standings,
        (state.read_time(), &state.settings().core.tasks),
        &mut derived,
    );
    Ok(derived)
}

async fn draft_standings(
    tx: &DatabaseTransaction,
    row: &space_goal::Model,
    draft: &super::change::Draft,
    now: chrono::DateTime<Utc>,
) -> Result<Vec<CheckStanding>, GoalError> {
    let bounds = super::periods::finding_bounds(tx, &[row.id], now).await?;
    let standings = crate::repository::GoalFindingRepository::builder()
        .connection(tx)
        .build()
        .states_at(&[(row.id, row.terms_version)], &bounds)
        .await?;
    let standings = standings
        .into_iter()
        .filter(|standing| {
            draft
                .identities
                .iter()
                .find(|id| id.number == standing.number)
                .is_some_and(|id| {
                    draft
                        .checks
                        .iter()
                        .any(|c| c.check_id == id.id && c.wording_version != 0)
                })
        })
        .collect::<Vec<_>>();
    Ok(standings)
}

async fn canceled_tasks(
    tx: &DatabaseTransaction,
    goal: Uuid,
    relay: &space_request_relay::Model,
) -> Result<Vec<super::GoalCanceledTask>, GoalError> {
    let undone = PersonRequestRepository::builder()
        .connection(tx)
        .build()
        .by_ids(relay.request_id.as_slice())
        .await?;
    if !undone.first().is_some_and(|request| {
        request
            .values
            .as_ref()
            .is_some_and(|v| v["drop_reason"].is_string())
    }) {
        return Ok(Vec::new());
    }
    let at = relay.created_at;
    let repo = TaskRepository::builder().connection(tx).build();
    let mut tasks = repo.canceled_for_ending((Some(goal), &[]), at).await?;
    let mut frontier = tasks.iter().map(|t| t.id).collect::<Vec<_>>();
    while !frontier.is_empty() {
        let children = repo.canceled_for_ending((None, &frontier), at).await?;
        frontier = children
            .iter()
            .filter(|child| !tasks.iter().any(|t| t.id == child.id))
            .map(|t| t.id)
            .collect();
        tasks.extend(children.into_iter().filter(|t| frontier.contains(&t.id)));
    }
    Ok(tasks
        .into_iter()
        .map(|task| super::GoalCanceledTask {
            id: encode_task_id(task.random_id),
            key: format_key(KeyKind::Task, task.number),
        })
        .collect())
}
