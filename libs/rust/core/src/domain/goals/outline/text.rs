use std::collections::{BTreeMap, HashMap};
use std::iter::once;
use std::slice::from_ref;

use jiff::tz::TimeZone;
use lorebay_messages::TimeStyle;
use lorebay_types::Sha256;
use sea_orm::DatabaseTransaction;
use serde::Serialize;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::super::{
    GoalError, PursuitTarget, bearings, confirmation, health_inputs::RuleInputs, health_reads,
    history, read, update_reads, words,
};
use super::{
    GoalOutlineChapter, GoalOutlineHeader, Objects, Read, Records, from_task, records, work,
};
use crate::domain::agent_names::stored_agent_names;
use crate::domain::outline_text::marked::Marked;
use crate::domain::outline_text::render::{AgentForms, BOUNDED_TITLE_CHARS};
use crate::domain::space_access::AuthorizedSpace;
use crate::domain::suggestions::{OutlineSuggestion, SuggestionOwnerRef, outline_suggestions};
use crate::domain::task_outline::cursor::{CursorRead, Subject, invalid, number, text};
use crate::entity::{space_goal, space_task};
use crate::repository::MemberSuggestionRepository;
use crate::{Caller, LibraryState, OperationHandle, PageArgument, SUGGESTIONS_SURFACE};

#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(default = None, setter(into)))]
pub struct GoalOutlineTextInput {
    pub chapter: Option<PageArgument>,
    pub round: Option<PageArgument>,
    pub part: Option<PageArgument>,
    pub revision: Option<PageArgument>,
    pub order: Option<PageArgument>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalOutlineTextChapter {
    pub number: i64,
    pub name: String,
    pub state: String,
    pub dates: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalOutlineText {
    pub kind: &'static str,
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    pub key: String,
    pub short_link: String,
    /// A content hash for text parts; never an event position for `since`.
    pub revision: String,
    pub part: usize,
    pub parts: usize,
    #[schema(max_length = 8_000)]
    pub text: String,
    pub chapters: Vec<GoalOutlineTextChapter>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct Query {
    pub chapter: Option<i64>,
    pub round: Option<i64>,
    pub part: usize,
    pub revision: Option<String>,
    pub newest: bool,
}

impl Query {
    fn parse(input: &GoalOutlineTextInput) -> Result<Self, GoalError> {
        let num = |value: &Option<PageArgument>, field| {
            number(value.as_ref(), field, i64::MAX as u64).map_err(from_task)
        };
        let chapter = num(&input.chapter, "chapter")?.map(|n| n as i64);
        let round = num(&input.round, "round")?.map(|n| n as i64);
        if chapter.is_some() && round.is_some() {
            return Err(from_task(invalid("round")));
        }
        let part = num(&input.part, "part")?.unwrap_or(1) as usize;
        let revision = text(&input.revision, "revision")
            .map_err(from_task)?
            .map(str::to_owned);
        if part > 1 && revision.is_none() {
            return Err(from_task(invalid("revision")));
        }
        let newest = match text(&input.order, "order").map_err(from_task)? {
            None | Some("oldest") => false,
            Some("newest") => true,
            _ => return Err(from_task(invalid("order"))),
        };
        Ok(Self {
            chapter,
            round,
            part,
            revision,
            newest,
        })
    }
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct Loaded {
    pub header: GoalOutlineHeader,
    pub chapters: BTreeMap<i64, GoalOutlineChapter>,
    pub objects: Objects,
    pub agents: HashMap<Uuid, String>,
    pub tasks: Vec<space_task::Model>,
    pub periods: Vec<super::Chapter>,
    pub records: Records,
    pub suggestions: Vec<OutlineSuggestion>,
    pub dead_ends: Vec<String>,
}

/// Refuses an unreadable goal before checking text arguments, then reads bounded content-pinned parts.
pub async fn read_goal_outline_text(
    state: &LibraryState,
    caller: &Caller,
    target: PursuitTarget<'_>,
    input: GoalOutlineTextInput,
) -> Result<GoalOutlineText, GoalError> {
    state
        .run_read(caller, "get_goal_outline", target.into(), async |handle| {
            let (goal, space) = bearings::resolve(handle, caller, target).await?;
            let query = Query::parse(&input)?;
            read_loaded(handle, state, caller, (&goal, &space), &query).await
        })
        .await
}

pub(in crate::domain::goals) async fn for_pursuit(
    (tx, state, caller): (&DatabaseTransaction, &LibraryState, &Caller),
    goal: &space_goal::Model,
    space: &AuthorizedSpace,
) -> Result<GoalOutlineText, GoalError> {
    let handle = OperationHandle::Read(tx, &state.settings().catalogs);
    let query = Query::parse(&GoalOutlineTextInput::default())?;
    read_loaded(handle, state, caller, (goal, space), &query).await
}

async fn read_loaded(
    handle: OperationHandle<'_>,
    state: &LibraryState,
    caller: &Caller,
    (goal, space): (&space_goal::Model, &AuthorizedSpace),
    query: &Query,
) -> Result<GoalOutlineText, GoalError> {
    let read = Read {
        text: true,
        cursor: CursorRead {
            handle,
            state,
            caller,
            subject: Subject::Goal(goal),
        },
        goal,
        space,
    };
    let loaded = load(&read).await?;
    serve(&read, &loaded, query)
}

async fn load(read: &Read<'_>) -> Result<Loaded, GoalError> {
    let c = &read.cursor;
    let tx = c.handle.transaction();
    let (mut periods, terms) = history::load_chapters(tx, c.state, read.goal).await?;
    periods.reverse();
    let records = Records::load(tx, (read.goal, terms), &periods, c.state.read_time()).await?;
    let (mut objects, mut chapters) = records::load(read, &periods, &records).await?;
    let mut header = super::header(read, None)
        .await?
        .ok_or(GoalError::NotFound)?;
    let tasks = work::records(read, &periods, &mut objects, Some(&mut header)).await?;
    for (number, ch) in &mut chapters {
        ch.count = objects.keys().filter(|key| key.0 == *number).count();
    }
    let agents = stored_agent_names(tx, &c.caller.tenant_id, &[read.goal.space_id]).await?;
    canonical_header(read, &records, &agents, &mut header).await?;
    let readable = header
        .requests
        .iter()
        .filter_map(|r| Uuid::parse_str(&r.details.id).ok())
        .collect();
    work::redact_header_requests(Some(&mut header), &readable, c.state.read_time());
    if let Some(chapter) = chapters.values().next_back() {
        header.goal.checks.clone_from(&chapter.checks);
    }
    let suggestions = load_waiting_suggestions(read).await?;
    Ok(Loaded {
        header,
        chapters,
        objects,
        agents,
        tasks,
        periods,
        records,
        suggestions,
        dead_ends: bearings::dead_ends(tx, read.goal.id).await?,
    })
}

async fn load_waiting_suggestions(read: &Read<'_>) -> Result<Vec<OutlineSuggestion>, GoalError> {
    let c = &read.cursor;
    if !c.state.settings().released.contains(SUGGESTIONS_SURFACE) {
        return Ok(Vec::new());
    }
    let tx = c.handle.transaction();
    let rows: Vec<_> = MemberSuggestionRepository::builder()
        .connection(tx)
        .build()
        .for_goal(read.goal.tenant_id, read.goal.space_id, read.goal.id)
        .await?
        .into_iter()
        .filter(|row| {
            row.withdrawn_at.is_none() && row.addressed_at.is_none() && row.declined_at.is_none()
        })
        .collect();
    Ok(outline_suggestions(
        (c.state, tx),
        c.caller,
        SuggestionOwnerRef::Goal(read.goal),
        rows,
    )
    .await
    .map_err(from_task)?
    .into_iter()
    .filter(|suggestion| suggestion.waiting)
    .collect())
}

fn serve(read: &Read<'_>, loaded: &Loaded, query: &Query) -> Result<GoalOutlineText, GoalError> {
    let neutral = AgentForms {
        names: &loaded.agents,
        viewer: None,
        cut_title: BOUNDED_TITLE_CHARS,
        zone: &TimeZone::UTC,
        time_style: TimeStyle::DateOffset,
    };
    let viewer = read.cursor.caller.agent_id().map(|id| id.to_string());
    let shown = AgentForms {
        viewer: viewer.as_deref(),
        ..neutral
    };
    let echoed = revision(read, loaded, query, neutral)?;
    let fitted = super::fit::fit(read, loaded, query, shown, &echoed)
        .ok_or_else(|| from_task(invalid("part")))?;
    let mut chapters = loaded
        .chapters
        .values()
        .filter(|ch| query.chapter.is_none_or(|n| ch.heading.number == n))
        .map(|ch| GoalOutlineTextChapter {
            number: ch.heading.number,
            name: super::render::chapter_name(loaded, ch, 200),
            state: ch.heading.state.clone(),
            dates: ch.heading.dates.clone(),
        })
        .collect::<Vec<_>>();
    if query.newest {
        chapters.reverse();
    }
    let goal = &loaded.header.goal.goal;
    Ok(GoalOutlineText {
        kind: "goal",
        id: goal.id,
        key: goal.key.clone(),
        short_link: goal.short_link.clone(),
        revision: echoed,
        part: query.part,
        parts: fitted.parts,
        text: fitted.text,
        chapters,
    })
}

fn hash(newest: bool, parts: impl IntoIterator<Item = String>) -> String {
    let mut hash = Sha256::new();
    hash.update(&[u8::from(newest)]);
    for part in parts {
        hash.update(&(part.len() as u64).to_be_bytes());
        hash.update(part.as_bytes());
    }
    hash.finish_hex()[..16].to_owned()
}

async fn canonical_header(
    read: &Read<'_>,
    records: &Records,
    agents: &HashMap<Uuid, String>,
    header: &mut GoalOutlineHeader,
) -> Result<(), GoalError> {
    let c = &read.cursor;
    let tx = c.handle.transaction();
    let goal = &mut header.goal.goal;
    if let Some(p) = &mut goal.pursuer
        && let Some(name) = agents.get(&p.agent.id)
    {
        p.agent.name.clone_from(name);
    }
    let mut names = words::names(
        tx,
        &c.caller.tenant_id,
        (from_ref(read.goal), records.findings.iter()),
        &records.terms,
        &[],
    )
    .await?;
    let answers =
        confirmation::answers(tx, &c.caller.tenant_id, &[read.goal.id], &mut names).await?;
    let request_words = read::request_words((c.state, tx), c.caller).await?;
    let (confirmation, _) = confirmation::view(
        read.goal,
        answers.get(&read.goal.id),
        (&names, ""),
        (request_words.as_ref(), Some(&read.space.slug)),
    )?;
    let instead = match confirmation {
        Some(super::super::GoalConfirmation::Label { label }) => Some(label),
        _ => goal
            .finished
            .as_ref()
            .filter(|_| read.goal.state == "achieved")
            .map(|f| f.words.clone()),
    };
    let inputs = RuleInputs::load((tx, c.state), from_ref(read.goal)).await?;
    let health_reads = health_reads::load_for_text(
        (tx, c.state, c.caller),
        from_ref(read.goal),
        &inputs,
        &records.terms,
        c.state.read_time(),
    )
    .await?;
    let health_read = health_reads.get(&read.goal.id).ok_or(GoalError::NotFound)?;
    rename_spend(&mut goal.spend, agents);
    let health = words::health(
        read.goal,
        goal.pursuer.is_some(),
        instead.clone(),
        health_read,
    )?;
    (goal.health, goal.next_update_due) = update_reads::read_health(
        (tx, c.state),
        read.goal,
        goal.pursuer.as_ref(),
        (health, instead),
    )
    .await?;
    Ok(())
}

fn selected_hash(
    read: &Read<'_>,
    loaded: &Loaded,
    query: &Query,
    neutral: AgentForms<'_>,
) -> Result<String, GoalError> {
    let selected = super::render::selected(loaded, query, neutral)?;
    Ok({
        let chapter = query.chapter.and_then(|n| loaded.chapters.get(&n));
        let mut source = selected.iter().map(Marked::written).collect::<Vec<_>>();
        if let Some(ch) = chapter {
            source.push(format!("{:?}", ch.heading));
            source.extend(ch.checks.iter().map(|c| {
                format!(
                    "{} {:?} {} {:?}",
                    c.key,
                    c.wording,
                    c.state,
                    c.findings
                        .iter()
                        .map(|f| (f.id, &f.verdict, f.recorded_at))
                        .collect::<Vec<_>>()
                )
            }));
        }
        source.push(read.goal.id.to_string());
        hash(query.newest, source)
    })
}

fn whole_hash(
    read: &Read<'_>,
    loaded: &Loaded,
    query: &Query,
    neutral: AgentForms<'_>,
    waiting: &[Marked],
) -> String {
    let goal = &loaded.header.goal.goal;
    let mut source = loaded
        .objects
        .iter()
        .map(|(key, obj)| {
            format!(
                "{key:?} {}",
                super::render::object(loaded, obj, neutral, (None, false)).written()
            )
        })
        .collect::<Vec<_>>();
    source.extend(
        loaded
            .chapters
            .values()
            .map(|ch| format!("{:?}", ch.heading)),
    );
    source.push(format!(
        "{} {} {:?} {:?} {:?} {:?}",
        goal.title,
        goal.owner.name,
        goal.state,
        read.goal.health_rules,
        read.goal.health,
        loaded.records.updates
    ));
    source.extend(loaded.header.plan.iter().map(|p| {
        format!(
            "{} {:?}",
            p.number,
            p.items
                .iter()
                .map(|i| (&i.key, &i.title, &i.state, &i.serves, &i.verifies))
                .collect::<Vec<_>>()
        )
    }));
    source.extend(
        loaded
            .tasks
            .iter()
            .map(|t| format!("{} {:?}", t.id, t.state_changed_at)),
    );
    source.push(read.goal.id.to_string());
    source.extend(waiting.iter().map(Marked::written));
    source.extend(stable_checks(&loaded.header.goal.checks));
    source.push(spend_hash(loaded));
    hash(query.newest, source)
}

fn revision(
    read: &Read<'_>,
    loaded: &Loaded,
    query: &Query,
    neutral: AgentForms<'_>,
) -> Result<String, GoalError> {
    let waiting = super::render::waiting(loaded, neutral, query.newest);
    let waiting_hash = hash(
        query.newest,
        once(read.goal.id.to_string()).chain(waiting.iter().map(Marked::written)),
    );
    let revision = if query.chapter.is_some() || query.round.is_some() {
        selected_hash(read, loaded, query, neutral)?
    } else {
        format!(
            "{waiting_hash}.{}",
            whole_hash(read, loaded, query, neutral, &waiting)
        )
    };
    match &query.revision {
        Some(given)
            if *given == revision
                || (query.chapter.is_none()
                    && query.round.is_none()
                    && query.part > 1
                    && given.split_once('.').is_some_and(|(first, rest)| {
                        first == waiting_hash
                            && rest.len() == 16
                            && rest.bytes().all(|b| b.is_ascii_hexdigit())
                    })) =>
        {
            Ok(given.clone())
        }
        Some(_) => Err(from_task(invalid("revision"))),
        None => Ok(revision),
    }
}

fn rename_spend(spend: &mut super::super::GoalSpend, agents: &HashMap<Uuid, String>) {
    for f in &mut spend.figures {
        if let Some(name) = agents.get(&f.by.id) {
            f.by.name.clone_from(name);
        }
    }
    for stopped in &mut spend.stopped {
        if let Some(name) = agents.get(&stopped.agent.id) {
            stopped.agent.name.clone_from(name);
        }
    }
}

fn spend_hash(loaded: &Loaded) -> String {
    let goal = &loaded.header.goal.goal;
    format!(
        "{:?} {:?} {:?}",
        goal.pursuer
            .as_ref()
            .map(|p| (&p.agent.id, &p.agent.name, &p.sponsor, &p.since)),
        goal.spend
            .figures
            .iter()
            .map(|f| (&f.by, f.amount, &f.unit, f.as_of))
            .collect::<Vec<_>>(),
        goal.spend
            .stopped
            .iter()
            .map(|s| (&s.agent, &s.last))
            .collect::<Vec<_>>()
    )
}

fn stable_checks(checks: &[super::super::GoalCheck]) -> impl Iterator<Item = String> + '_ {
    checks.iter().map(|c| {
        format!(
            "{} {:?} {} {:?} {:?}",
            c.key,
            c.wording,
            c.state,
            c.decider,
            c.findings
                .iter()
                .map(|f| (
                    &f.source,
                    &f.verdict,
                    &f.reading,
                    &f.evidence,
                    f.recorded_at
                ))
                .collect::<Vec<_>>()
        )
    })
}
