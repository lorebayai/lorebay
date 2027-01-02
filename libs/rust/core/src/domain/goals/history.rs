use std::collections::HashMap;

use lorebay_http::ApiTime;
use lorebay_messages::message;
use lorebay_types::SortKey;
use sea_orm::DatabaseTransaction;
use serde::Serialize;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::chapters::{Chapter, chapters};
use super::input::invalid;
use super::words::api_time;
use super::{GoalAmount, GoalError, PursuitTarget, bearings, update_reads};
use crate::domain::agent_names::stored_agent_names;
use crate::domain::pagination::{cursor_binding, decode_keyset, encode_keyset};
use crate::domain::people::people_names;
use crate::entity::{space_goal, space_goal_period, space_goal_terms};
use crate::repository::{GoalPeriodRepository, GoalTermsRepository};
use crate::{Caller, LibraryState, PageArgument, PageOptions, messages};

mod events;
pub(super) use events::Records;

#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(default = None, setter(into)))]
pub struct GoalHistoryInput {
    pub chapter: Option<PageArgument>,
    pub limit: Option<PageArgument>,
    pub cursor: Option<PageArgument>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalHistory {
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    pub key: String,
    /// Newest chapter first; events within each chapter are oldest first.
    pub items: Vec<GoalHistoryChapter>,
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalHistoryChapter {
    #[serde(flatten)]
    pub heading: GoalChapterHeading,
    pub events: Vec<GoalChapterEvent>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalChapterHeading {
    pub number: i64,
    pub name: String,
    /// `live` or `closed`.
    pub state: String,
    /// Period dates in the zone stored with each period.
    pub dates: String,
    pub starts_at: ApiTime,
    pub due_at: ApiTime,
    pub ended_at: Option<ApiTime>,
    pub plan_change: String,
    /// Settled result of a closed standing period (`held`, `failed`, `update_missing`, or `skipped`), omitted when live, finite, or unset.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub period_result: Option<String>,
    /// Per-period spending on a standing goal, or figures known at a finite chapter's close.
    pub spend: Vec<GoalAmount>,
    /// Whether reported split spend in the standing period's budget unit exceeds its budget, omitted when unavailable or finite.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub over_budget: Option<bool>,
    pub has_failure: bool,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalChapterEvent {
    pub kind: String,
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    pub chapter: i64,
    pub at: ApiTime,
    pub by: String,
    pub words: String,
    /// Independent-pass checks at the time of an update event; omitted for other kinds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub checks_passed: Option<usize>,
    /// Total checks in force at the time of an update event; omitted for other kinds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub checks_total: Option<usize>,
}

/// Refuses an unreadable goal before checking any chapter or paging argument.
pub async fn get_goal_history(
    state: &LibraryState,
    caller: &Caller,
    target: PursuitTarget<'_>,
    input: GoalHistoryInput,
) -> Result<GoalHistory, GoalError> {
    state
        .run_read(caller, "get_goal_history", target.into(), async |handle| {
            let (goal, _) = bearings::resolve(handle, caller, target).await?;
            let binding = cursor_binding(
                format!("goal_history:{}:{}", goal.tenant_id, goal.id),
                1,
                caller,
            );
            let (chapter, page) = arguments(&input, state)?;
            let position = decode_keyset(&binding, page.cursor.as_deref(), bad_cursor())?
                .map(|p| match p.sort_key {
                    SortKey::Text(value) if p.id == goal.id => {
                        value.parse::<i64>().map_err(|_| bad_cursor())
                    }
                    _ => Err(bad_cursor()),
                })
                .transpose()?;
            let tx = handle.transaction();
            let (mut rows, terms) = load_chapters(tx, state, &goal).await?;
            if chapter.is_some_and(|n| !rows.iter().any(|c| c.number == n)) {
                return Err(bad_chapter());
            }
            rows.reverse();
            rows.retain(|c| {
                chapter.is_none_or(|n| c.number == n) && position.is_none_or(|n| c.number < n)
            });
            let limit = usize::try_from(page.page_size).map_err(anyhow::Error::from)?;
            let more = rows.len() > limit && chapter.is_none();
            if chapter.is_none() {
                rows.truncate(limit);
            }
            let next_cursor = more
                .then(|| rows.last())
                .flatten()
                .map(|c| encode_keyset(&binding, SortKey::Text(c.number.to_string()), goal.id));
            let records = Records::load(tx, (&goal, terms), &rows, state.read_time()).await?;
            let names = Names::load(tx, &goal, (&records, &rows)).await?;
            let words = super::read::request_words((state, tx), caller).await?;
            let catalogs = &state.settings().catalogs;
            let items = rows
                .iter()
                .map(|chapter| {
                    let heading = heading(chapter, &records)?;
                    let events = records.events(chapter, &goal, &names, (catalogs, words.as_ref()));
                    Ok(GoalHistoryChapter { heading, events })
                })
                .collect::<Result<_, GoalError>>()?;
            Ok(GoalHistory {
                id: goal.id,
                key: format!("G-{}", goal.number),
                items,
                next_cursor,
            })
        })
        .await
}

fn arguments(
    input: &GoalHistoryInput,
    state: &LibraryState,
) -> Result<(Option<i64>, PageOptions), GoalError> {
    let chapter = input
        .chapter
        .as_ref()
        .map(|v| integer(v).filter(|n| *n > 0).ok_or_else(bad_chapter))
        .transpose()?;
    if chapter.is_some() && input.cursor.is_some() {
        return Err(bad_chapter());
    }
    let pages = state.settings().core.pages;
    let limit = input
        .limit
        .as_ref()
        .map(|v| {
            integer(v)
                .and_then(|n| u64::try_from(n).ok())
                .ok_or_else(|| {
                    invalid(
                        "limit",
                        message!(messages, "request-invalid-query-invalid-page-size"),
                    )
                })
        })
        .transpose()?;
    let cursor = input
        .cursor
        .as_ref()
        .map(|v| {
            match v {
                PageArgument::Text(v) => Some(v.clone()),
                PageArgument::Json(v) => v.as_str().map(str::to_owned),
            }
            .ok_or_else(bad_cursor)
        })
        .transpose()?;
    let page = PageOptions::new(limit.or(Some(pages.list.into())), cursor, pages)
        .map_err(|e| invalid("limit", e.message()))?;
    Ok((chapter, page))
}

fn integer(value: &PageArgument) -> Option<i64> {
    match value {
        PageArgument::Text(v) => v.parse().ok(),
        PageArgument::Json(v) => v.as_i64(),
    }
}

fn bad_chapter() -> GoalError {
    invalid(
        "chapter",
        message!(messages, "goal-history-invalid-chapter"),
    )
}

fn bad_cursor() -> GoalError {
    invalid("cursor", message!(lorebay_http, "validation-failed-cursor"))
}

pub(super) async fn load_chapters(
    tx: &DatabaseTransaction,
    state: &LibraryState,
    goal: &space_goal::Model,
) -> Result<(Vec<Chapter>, Vec<space_goal_terms::Model>), GoalError> {
    let periods = GoalPeriodRepository::builder()
        .connection(tx)
        .build()
        .for_goals(&[goal.id])
        .await?;
    let terms = GoalTermsRepository::builder()
        .connection(tx)
        .build()
        .history_through(goal.tenant_id, goal.id, None)
        .await?;
    let zone = state
        .person_time_zone(tx, goal.tenant_id, goal.owner_person_id)
        .await?;
    let chapters = chapters_from_parts(goal, &periods, &terms, zone.as_deref(), state.read_time())?;
    Ok((chapters, terms))
}

pub(super) fn chapters_from_parts(
    goal: &space_goal::Model,
    periods: &[space_goal_period::Model],
    terms: &[space_goal_terms::Model],
    zone: Option<&str>,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<Vec<Chapter>, GoalError> {
    let current = terms
        .iter()
        .find(|t| t.version == goal.terms_version)
        .ok_or(GoalError::NotFound)?;
    let zone = zone.unwrap_or("UTC");
    let standing_first = terms
        .iter()
        .filter(|t| t.period.is_some())
        .min_by_key(|t| t.version)
        .and_then(|t| {
            periods.iter().find(|p| {
                if t.version == 1 {
                    p.starts_at >= t.made_at
                } else {
                    p.starts_at > t.made_at
                }
            })
        })
        .map(|p| p.number);
    chapters(goal, periods, current, zone, (now, standing_first))
}

pub(super) fn heading(
    chapter: &Chapter,
    records: &Records,
) -> Result<GoalChapterHeading, GoalError> {
    let first = chapter
        .periods
        .first()
        .ok_or_else(|| anyhow::anyhow!("Empty goal chapter"))?;
    let last = chapter
        .periods
        .last()
        .ok_or_else(|| anyhow::anyhow!("Empty goal chapter"))?;
    let name = match last.outcome.as_deref() {
        Some("closed") => records.closing_headline(last).unwrap_or_default(),
        Some("missing") => message!(messages, "goal-history-missing").english(),
        _ => records
            .rounds
            .iter()
            .filter(|r| chapter.contains(r.created_at))
            .max_by_key(|r| r.number)
            .map_or_else(
                || message!(messages, "goal-history-no-round").english(),
                |r| r.headline.clone(),
            ),
    };
    let spend = records.spend(chapter);
    Ok(GoalChapterHeading {
        number: chapter.number,
        name,
        state: if chapter.end.is_some() {
            "closed"
        } else {
            "live"
        }
        .into(),
        dates: update_reads::period_dates(first, last),
        starts_at: api_time(first.starts_at),
        due_at: api_time(last.due_at),
        ended_at: chapter.end.map(api_time),
        plan_change: records.plan_change(chapter),
        period_result: records.period_result(chapter),
        over_budget: records.over_budget(chapter, &spend),
        spend,
        has_failure: records.has_failure(chapter),
    })
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct Names {
    people: HashMap<String, String>,
    agents: HashMap<Uuid, String>,
}

impl Names {
    pub(super) async fn load(
        tx: &DatabaseTransaction,
        goal: &space_goal::Model,
        (records, chapters): (&Records, &[Chapter]),
    ) -> Result<Self, GoalError> {
        let people = Self::person_ids(records, chapters);
        let tenant = goal.tenant_id.to_string();
        Ok(Self {
            people: people_names(tx, &tenant, &people).await?,
            agents: stored_agent_names(tx, &tenant, &[goal.space_id]).await?,
        })
    }

    pub(super) async fn load_with_cache(
        tx: &DatabaseTransaction,
        goal: &space_goal::Model,
        (records, chapters): (&Records, &[Chapter]),
        cache: &super::cache::GoalCache,
    ) -> Result<Self, GoalError> {
        let people = Self::person_ids(records, chapters);
        let tenant = goal.tenant_id.to_string();
        Ok(Self {
            people: cache.people_names(tx, &tenant, &people).await?,
            agents: cache.agent_names_for(""),
        })
    }

    fn person_ids(records: &Records, chapters: &[Chapter]) -> Vec<String> {
        records
            .people()
            .into_iter()
            .chain(chapters.iter().flat_map(|c| {
                c.periods
                    .iter()
                    .filter_map(|p| p.finished_by_person_id)
                    .map(|id| id.to_string())
            }))
            .collect()
    }

    fn person(&self, person: Uuid) -> String {
        self.people
            .get(&person.to_string())
            .cloned()
            .unwrap_or_else(|| person.to_string())
    }

    pub(super) fn actor(&self, person: Uuid, agent: Option<Uuid>) -> String {
        agent
            .and_then(|id| self.agents.get(&id))
            .cloned()
            .unwrap_or_else(|| self.person(person))
    }
}
