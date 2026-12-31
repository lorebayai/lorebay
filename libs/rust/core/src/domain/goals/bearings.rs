use lorebay_messages::{Value as MessageValue, message};
use sea_orm::DatabaseTransaction;
use serde::Serialize;
use std::collections::HashMap;
use std::mem::take;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::findings::readable_goal;
use super::input::invalid;
use super::read::render;
use super::{
    Goal, GoalCheck, GoalCheckKind, GoalDirection, GoalError, GoalText, GoalTextPart, PursuitTarget,
};
use crate::domain::key::{KeyKind, format_key};
use crate::domain::notification_reads::format_month_day;
use crate::domain::request_decide::live_database_now;
use crate::domain::space_access::{
    AuthorizedSpace, READ_ROLES, check_space, read_operation_allowed,
};
use crate::domain::stored::require_stored_id;
use crate::entity::{space_goal, space_person_request};
use crate::repository::{
    GoalFindingRepository, GoalRepository, GoalRoundDecisionRepository, PersonRequestRepository,
};
use crate::{
    CallTarget, Caller, CallerError, LibraryState, OperationAccess, OperationHandle,
    RequestAudience, messages, people_names,
};

// These caps keep the same goal context portable between agent harnesses.
const CONTEXT_CAP: usize = 4_000;
const DEAD_ENDS_CAP: usize = 8_000;

/// The goal's current bearings in a bounded agent context.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalBearings {
    /// The goal's stable ID.
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    /// The goal's key within its space.
    pub key: String,
    /// A generic share link to the goal.
    pub short_link: String,
    /// The goal terms version used for this context.
    pub terms_version: i64,
    /// At most 4,000 Unicode characters; the goal key and terms version stay whole.
    #[schema(max_length = 4_000)]
    pub text: String,
}

/// One part of every dead end recorded in the goal's rounds.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalDeadEnds {
    /// The goal's stable ID.
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    /// The goal's key within its space.
    pub key: String,
    /// A generic share link to the goal.
    pub short_link: String,
    /// The one-based part returned.
    pub part: i64,
    /// The total number of parts, at least one.
    pub parts: i64,
    /// At most 8,000 Unicode characters, including continuation instructions.
    #[schema(max_length = 8_000)]
    pub text: String,
}

/// The goal's current terms as a bounded done condition.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalDoneCondition {
    /// The goal's stable ID.
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    /// The goal's key within its space.
    pub key: String,
    /// A generic share link to the goal.
    pub short_link: String,
    /// The goal terms version used for this context.
    pub terms_version: i64,
    /// At most 4,000 Unicode characters from the current terms.
    #[schema(max_length = 4_000)]
    pub text: String,
}

/// Reads the goal's bearings by ID, or by key in its space.
pub async fn get_goal_bearings(
    state: &LibraryState,
    caller: &Caller,
    target: PursuitTarget<'_>,
) -> Result<GoalBearings, GoalError> {
    state
        .run_read(caller, "get_goal_bearings", target.into(), async |handle| {
            let (row, space) = resolve(handle, caller, target).await?;
            let goal = render((handle.transaction(), state, caller), row, &space, None).await?;
            bearings((handle.transaction(), state, caller), &goal).await
        })
        .await
}

/// Reads all the goal's dead ends, newest first, in bounded parts.
pub async fn get_goal_dead_ends(
    state: &LibraryState,
    caller: &Caller,
    target: PursuitTarget<'_>,
    part: Option<i64>,
) -> Result<GoalDeadEnds, GoalError> {
    state
        .run_read(
            caller,
            "get_goal_dead_ends",
            target.into(),
            async |handle| {
                let (row, space) = resolve(handle, caller, target).await?;
                let goal = render((handle.transaction(), state, caller), row, &space, None).await?;
                let lines = dead_ends(handle.transaction(), goal.id).await?;
                let pages = parts(&lines, &goal.key);
                let part = part.unwrap_or(1);
                let count = pages.len() as i64;
                let text = usize::try_from(part.saturating_sub(1))
                    .ok()
                    .and_then(|i| pages.get(i))
                    .filter(|_| part > 0)
                    .ok_or_else(|| {
                        invalid(
                            "part",
                            message!(
                                messages,
                                "goal-dead-ends-part",
                                parts = MessageValue::Count(count)
                            ),
                        )
                    })?;
                Ok(GoalDeadEnds {
                    id: goal.id,
                    key: goal.key,
                    short_link: goal.short_link,
                    part,
                    parts: count,
                    text: text.clone(),
                })
            },
        )
        .await
}

/// Reads a done condition from the goal's current terms.
pub async fn get_goal_done_condition(
    state: &LibraryState,
    caller: &Caller,
    target: PursuitTarget<'_>,
) -> Result<GoalDoneCondition, GoalError> {
    state
        .run_read(
            caller,
            "get_goal_done_condition",
            target.into(),
            async |handle| {
                let (row, space) = resolve(handle, caller, target).await?;
                let goal = render((handle.transaction(), state, caller), row, &space, None).await?;
                let header = format!(
                    "{} in {}, terms v{}:",
                    goal.key, goal.space.slug, goal.terms.version
                );
                let checks = goal.terms.checks.iter().map(done_check).collect::<Vec<_>>();
                let with_needs = checks
                    .iter()
                    .zip(&goal.terms.checks)
                    .map(|(line, check)| {
                        check
                            .evidence_needed
                            .as_ref()
                            .map(plain)
                            .filter(|s| !s.is_empty())
                            .map_or_else(
                                || line.clone(),
                                |needs| format!("{line} · needs: {needs}"),
                            )
                    })
                    .collect::<Vec<_>>();
                let instruction = Some("Done when, by your own check, every check below holds and you have recorded that on the goal with its evidence: a pass, or a reading that meets the target. For a check someone else decides, your recorded pass is enough. Confirmation by others comes later and is not part of this:");
                let mut text = fit_checks(&goal, &header, &with_needs, usize::MAX, instruction);
                if text.chars().count() > CONTEXT_CAP {
                    text = fit_checks(&goal, &header, &checks, CONTEXT_CAP, instruction);
                }
                Ok(GoalDoneCondition {
                    id: goal.id,
                    key: goal.key,
                    short_link: goal.short_link,
                    terms_version: goal.terms.version,
                    text,
                })
            },
        )
        .await
}

pub(super) async fn resolve(
    handle: OperationHandle<'_>,
    caller: &Caller,
    target: PursuitTarget<'_>,
) -> Result<(space_goal::Model, AuthorizedSpace), GoalError> {
    let repo = GoalRepository::builder()
        .connection(handle.transaction())
        .build();
    if let Some(space) = target.path_space {
        let space = check_space(OperationAccess::Read(handle), caller, space, READ_ROLES).await?;
        let row = repo
            .by_space_and_number(space.space.id, target.goal_id)
            .await?
            .ok_or(GoalError::NotFound)?;
        return Ok((row, space));
    }
    readable_goal(handle, caller, target.goal_id).await
}

pub(super) async fn bearings(
    (tx, state, caller): (&DatabaseTransaction, &LibraryState, &Caller),
    goal: &Goal,
) -> Result<GoalBearings, GoalError> {
    Ok(bearings_with_cache((tx, state, caller), None, goal)
        .await?
        .0)
}

pub(super) async fn bearings_with_cache(
    (tx, state, caller): (&DatabaseTransaction, &LibraryState, &Caller),
    cache: Option<&super::cache::GoalCache>,
    goal: &Goal,
) -> Result<(GoalBearings, Vec<String>), GoalError> {
    let decisions = decision_lines(tx, goal.id).await?;
    let ends = dead_ends(tx, goal.id).await?;
    let requests = requests((tx, state, caller), cache, goal).await?;
    let states: Vec<(i64, chrono::DateTime<chrono::FixedOffset>)> = match cache {
        Some(cache) => states_at_from_cache(cache, goal),
        None => {
            let bounds = super::periods::finding_bounds(tx, &[goal.id], state.read_time()).await?;
            GoalFindingRepository::builder()
                .connection(tx)
                .build()
                .states_at(&[(goal.id, goal.terms.version)], &bounds)
                .await?
                .into_iter()
                .map(|s| (s.number, s.at))
                .collect()
        }
    };
    let checks = goal
        .terms
        .checks
        .iter()
        .map(|check| {
            bearing_check(
                check,
                states
                    .iter()
                    .find(|(number, _)| format_key(KeyKind::Check, *number) == check.key)
                    .map(|(_, at)| format_month_day(*at)),
            )
        })
        .collect();
    let built = fit_bearings(goal, decisions, ends.clone(), requests, checks)?;
    Ok((built, ends))
}

fn states_at_from_cache(
    cache: &super::cache::GoalCache,
    goal: &Goal,
) -> Vec<(i64, chrono::DateTime<chrono::FixedOffset>)> {
    let bound = cache.finding_bound_at(cache.read_time);
    let check_numbers: HashMap<Uuid, i64> =
        cache.identities.iter().map(|c| (c.id, c.number)).collect();
    let mut rows = Vec::new();
    for tc in cache
        .term_checks
        .iter()
        .filter(|c| c.version == goal.terms.version)
    {
        let Some(&number) = check_numbers.get(&tc.check_id) else {
            continue;
        };
        let Some(latest) = cache
            .findings
            .iter()
            .filter(|f| {
                f.check_id == tc.check_id
                    && f.wording_version == tc.wording_version
                    && bound.is_none_or(|(from, through)| (from..=through).contains(&f.created_at))
            })
            .max_by_key(|f| f.number)
        else {
            continue;
        };
        let Some(setter) = latest
            .state_finding_id
            .and_then(|id| cache.findings.iter().find(|f| f.id == id))
        else {
            continue;
        };
        rows.push((number, setter.created_at));
    }
    rows.sort_by_key(|(number, _)| *number);
    rows
}

fn fit_bearings(
    goal: &Goal,
    (mut decisions, latest_round): (Vec<String>, i64),
    mut ends: Vec<String>,
    (mut requests, compact): (Option<String>, Option<String>),
    checks: Vec<String>,
) -> Result<GoalBearings, GoalError> {
    let header = format!("{} · terms v{} ·", goal.key, goal.terms.version);
    let head_chars = format!(
        "{header} {}\n{}",
        plain(&goal.terms.outcome),
        checks.join("\n")
    )
    .trim_end()
    .chars()
    .count();
    let mut history_chars = decisions
        .iter()
        .chain(&ends)
        .map(|line| line.chars().count() + 1)
        .sum::<usize>();
    let mut earlier = 0;
    let mut more = 0;
    loop {
        let notice = context_tail(goal, (&[], earlier), (&[], more), &requests);
        let total =
            head_chars + history_chars + notice.chars().count() + usize::from(!notice.is_empty());
        if total <= CONTEXT_CAP || (requests == compact && decisions.len() <= 1 && ends.is_empty())
        {
            let suffix = context_tail(goal, (&decisions, earlier), (&ends, more), &requests);
            let budget = CONTEXT_CAP
                .saturating_sub(suffix.chars().count() + usize::from(!suffix.is_empty()));
            let text = format!(
                "{}\n{suffix}",
                fit_checks(goal, &header, &checks, budget, None)
            )
            .trim_end()
            .to_owned();
            if text.chars().count() <= CONTEXT_CAP {
                return Ok(context(goal, text));
            }
            if let Some(line) = decisions.first_mut() {
                history_chars -= line.chars().count();
                shorten_decision(line, latest_round, text.chars().count() - CONTEXT_CAP)?;
                history_chars += line.chars().count();
            }
        } else if requests != compact {
            requests = compact.clone();
        } else if decisions.len() > 1
            && let Some(line) = decisions.pop()
        {
            history_chars -= line.chars().count() + 1;
            earlier += 1;
        } else if let Some(line) = ends.pop() {
            history_chars -= line.chars().count() + 1;
            more += 1;
        }
    }
}

fn context(goal: &Goal, text: String) -> GoalBearings {
    GoalBearings {
        id: goal.id,
        key: goal.key.clone(),
        short_link: goal.short_link.clone(),
        terms_version: goal.terms.version,
        text,
    }
}

pub(super) async fn dead_ends(
    tx: &DatabaseTransaction,
    goal: Uuid,
) -> Result<Vec<String>, GoalError> {
    let rows = GoalRoundDecisionRepository::builder()
        .connection(tx)
        .build()
        .dead_ends(goal)
        .await?;
    Ok(rows
        .iter()
        .flat_map(|d| {
            d.dead_ends
                .as_deref()
                .unwrap_or_default()
                .lines()
                .filter(|l| !l.trim().is_empty())
                .map(|l| {
                    format!(
                        "Ruled out: {} · {}",
                        l.trim(),
                        format_key(KeyKind::Decision, d.number)
                    )
                })
        })
        .collect())
}

async fn load_goal_requests(
    (tx, state, caller): (&DatabaseTransaction, &LibraryState, &Caller),
    cache: Option<&super::cache::GoalCache>,
    goal: &Goal,
) -> Result<Option<(usize, bool, Vec<space_person_request::Model>)>, GoalError> {
    let person = || require_stored_id(caller.person_id());
    if let Some(cache) = cache {
        let open: Vec<_> = cache
            .effective_requests
            .iter()
            .filter(|r| {
                r.goal_id == Some(goal.id) && r.from_task_id.is_none() && r.status == "pending"
            })
            .collect();
        if open.is_empty() {
            return Ok(None);
        }
        let shared = cache.request_audience == RequestAudience::SharedChannel;
        let mut own = if shared {
            Vec::new()
        } else {
            let person = person()?;
            open.iter()
                .filter(|r| r.waits_on == Some(person))
                .copied()
                .cloned()
                .collect()
        };
        own.sort_by_key(|r| r.number);
        return Ok(Some((open.len(), shared, own)));
    }
    let repo = PersonRequestRepository::builder().connection(tx).build();
    let now = live_database_now(tx).await?;
    let reopened = super::reopened_gates(tx, super::GateScope::Goals(&[goal.id]), now).await?;
    let open = repo.open_on_goal(goal.id, now, &reopened).await?;
    if open.is_empty() {
        return Ok(None);
    }
    let audience = state.request_audience(tx, caller).await.map_err(|error| {
        error
            .downcast::<CallerError>()
            .map_or_else(GoalError::Internal, GoalError::Caller)
    })?;
    let shared = audience == RequestAudience::SharedChannel;
    let own = if shared {
        Vec::new()
    } else {
        repo.waiting_on_goal(goal.id, person()?, now, &reopened)
            .await?
    };
    Ok(Some((open.len(), shared, own)))
}

async fn requests(
    context @ (tx, state, caller): (&DatabaseTransaction, &LibraryState, &Caller),
    cache: Option<&super::cache::GoalCache>,
    goal: &Goal,
) -> Result<(Option<String>, Option<String>), GoalError> {
    let allowed = match cache {
        Some(cache) => cache.can_get_request,
        None => {
            read_operation_allowed(
                tx,
                state,
                caller,
                CallTarget::Space(&goal.space.id.to_string()),
                "get_request",
            )
            .await?
        }
    };
    if !allowed {
        return Ok((None, None));
    }
    let Some((total, shared, own)) = load_goal_requests(context, cache, goal).await? else {
        return Ok((None, None));
    };
    let base = format!("{total} requests on {} wait on people", goal.key);
    if shared || own.is_empty() {
        return Ok((Some(base.clone()), Some(base)));
    }
    let person = require_stored_id(caller.person_id())?;
    let name = match cache {
        Some(cache) => cache
            .people_names(tx, &caller.tenant_id, &[person.to_string()])
            .await?
            .remove(&person.to_string())
            .ok_or_else(|| anyhow::anyhow!("Missing request reader"))?,
        None => people_names(tx, &caller.tenant_id, &[person.to_string()])
            .await?
            .remove(&person.to_string())
            .ok_or_else(|| anyhow::anyhow!("Missing request reader"))?,
    };
    let keys = own
        .iter()
        .filter_map(|r| r.number)
        .map(|n| format_key(KeyKind::Request, n))
        .collect::<Vec<_>>()
        .join(", ");
    Ok((
        Some(format!("{base}; {keys} waits on {name}")),
        Some(format!("{base}, {} on {name}", own.len())),
    ))
}

pub(super) fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(super) fn plain(text: &GoalText) -> String {
    one_line(
        &text
            .parts
            .iter()
            .map(|part| match part {
                GoalTextPart::Quoted { quoted, .. } => quoted.as_str(),
                GoalTextPart::Inferred { inferred } => inferred.as_str(),
            })
            .collect::<Vec<_>>()
            .join(""),
    )
}

pub(super) fn bearing_check(check: &GoalCheck, day: Option<String>) -> String {
    let state = one_line(&check.state_line);
    let mut line = format!("{} {} · {state}", check.key, plain(&check.wording));
    if let Some(day) = day
        && !state.ends_with(&format!(" · {day}"))
        && !state.contains(&format!(" · {day} · "))
    {
        line.push_str(&format!(" · {day}"));
    }
    line
}

fn done_check(check: &GoalCheck) -> String {
    let condition = match check.kind {
        GoalCheckKind::PassFail => "evidence: a link".into(),
        GoalCheckKind::Judgment => check
            .decider
            .as_ref()
            .map(|d| {
                d.in_place.as_ref().map_or_else(
                    || format!("{} decides", d.name),
                    |replacement| format!("{} decides in {}'s place", replacement.by.name, d.name),
                )
            })
            .unwrap_or_default(),
        GoalCheckKind::Target => check
            .target
            .as_ref()
            .map(|t| {
                format!(
                    "{} {} {} · baseline {} {} · a reading in {}",
                    if t.direction == GoalDirection::AtMost {
                        "at most"
                    } else {
                        "at least"
                    },
                    t.target,
                    t.unit,
                    t.baseline,
                    t.unit,
                    t.unit
                )
            })
            .unwrap_or_default(),
    };
    format!(
        "{} {} · {}",
        check.key,
        plain(&check.wording),
        one_line(&condition)
    )
}

fn fit_checks(
    goal: &Goal,
    header: &str,
    checks: &[String],
    cap: usize,
    instruction: Option<&str>,
) -> String {
    let mut outcome = plain(&goal.terms.outcome);
    let mut kept = checks.len();
    loop {
        let first = if outcome.is_empty() {
            header.trim_end_matches(" ·").to_owned()
        } else {
            format!("{header} {outcome}")
        };
        let mut lines = vec![first];
        lines.extend(instruction.map(str::to_owned));
        lines.extend(checks[..kept].iter().cloned());
        if kept < checks.len() {
            lines.push(format!(
                "{} more checks at {}",
                checks.len() - kept,
                goal.short_link
            ));
        } else if instruction.is_some() {
            lines.push(goal.short_link.clone());
        }
        let text = lines.join("\n");
        let excess = text.chars().count().saturating_sub(cap);
        if excess == 0 {
            return text;
        }
        if !outcome.is_empty() {
            outcome = outcome
                .chars()
                .take(outcome.chars().count().saturating_sub(excess))
                .collect();
        } else if kept > 0 {
            kept -= 1;
        } else {
            return text;
        }
    }
}

fn parts(lines: &[String], key: &str) -> Vec<String> {
    let mut pages = Vec::new();
    let mut page = String::new();
    for line in lines {
        let mut rest = line.as_str();
        loop {
            let follow = format!("\nask for {key}'s dead ends, part {}", pages.len() + 2);
            let available = DEAD_ENDS_CAP - follow.chars().count();
            if page.chars().count() + usize::from(!page.is_empty()) + rest.chars().count()
                <= available
            {
                if !page.is_empty() {
                    page.push('\n');
                }
                page.push_str(rest);
                break;
            }
            if !page.is_empty() {
                page.push_str(&follow);
                pages.push(take(&mut page));
                continue;
            }
            let end = rest
                .char_indices()
                .nth(available)
                .map_or(rest.len(), |(i, _)| i);
            let split = rest[..end]
                .rfind(' ')
                .filter(|i| *i >= end.saturating_sub(80))
                .map_or(end, |i| i + 1);
            page.push_str(&rest[..split]);
            page.push_str(&follow);
            pages.push(take(&mut page));
            rest = &rest[split..];
        }
    }
    pages.push(page);
    pages
}

async fn decision_lines(
    tx: &DatabaseTransaction,
    goal: Uuid,
) -> Result<(Vec<String>, i64), GoalError> {
    let repo = GoalRoundDecisionRepository::builder()
        .connection(tx)
        .build();
    let rows = repo.latest(goal).await?;
    let latest_round = rows
        .first()
        .and_then(|(_, r)| r.as_ref())
        .map_or(1, |r| r.number);
    Ok((
        rows.into_iter()
            .map(|(d, round)| {
                let date = round
                    .map(|r| format!(" · {}", format_month_day(r.created_at)))
                    .unwrap_or_default();
                format!(
                    "{} {}{date}",
                    format_key(KeyKind::Decision, d.number),
                    one_line(&d.choice)
                )
            })
            .collect::<Vec<_>>(),
        latest_round,
    ))
}

fn shorten_decision(line: &mut String, round: i64, excess: usize) -> Result<(), GoalError> {
    let notice = format!("Decision text cut · ask for round {round} for the whole decision");
    let overflow = excess + notice.chars().count() + 1;

    let (key, rest) = line
        .split_once(' ')
        .ok_or_else(|| anyhow::anyhow!("Missing decision key"))?;
    let (choice, date) = rest
        .rsplit_once(" · ")
        .ok_or_else(|| anyhow::anyhow!("Missing decision date"))?;
    let choice = choice
        .chars()
        .take(choice.chars().count().saturating_sub(overflow + 1))
        .collect::<String>();
    *line = format!("{key} {choice}… · {date}\n{notice}");
    Ok(())
}

fn context_tail(
    goal: &Goal,
    (decisions, earlier): (&[String], usize),
    (ends, more): (&[String], usize),
    requests: &Option<String>,
) -> String {
    let mut tail = decisions.to_vec();
    if earlier > 0 {
        tail.push(format!(
            "{earlier} earlier decisions · ask for {}'s outline",
            goal.key
        ));
    }
    tail.extend(ends.to_vec());
    if more > 0 {
        tail.push(format!(
            "{more} more dead ends · ask for {}'s dead ends",
            goal.key
        ));
    }
    tail.extend(requests.clone());
    tail.join("\n")
}
