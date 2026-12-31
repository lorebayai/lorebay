use crate::domain::outline_text::fit::omitted_line;
use crate::domain::task_outline::cursor::invalid;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use typed_builder::TypedBuilder;

use super::super::{
    GoalChapterEvent, GoalError, GoalFinding, GoalPlanCheckRef, GoalPlanItem, NewGoalUpdate,
    NewRoundFound, bearings, spend_words,
};
use super::text::{Loaded, Query};
use super::{GoalOutlineChapter, GoalOutlineContent as Content, GoalOutlineRound, Position, Read};
use crate::domain::key::{KeyKind, format_key};
use crate::domain::notification_reads::format_month_day;
use crate::domain::outline_text::marked::Marked;
use crate::domain::outline_text::render::{
    AgentForms, BOUNDED_NAME_CHARS, BOUNDED_TITLE_CHARS, cap_one_line,
    format_asked_request_line_capped, format_outcome_line_capped, format_waiting_request_whole,
    format_waiting_suggestion_whole, truncate_chars,
};
use crate::domain::person_request_list::RequestWords;
use crate::domain::stored::stored_id;
use crate::{
    AgentFileRole, OpenNoteKind, PersonRequestStatus, RequestRead, ResultDeliverable,
    SUGGESTIONS_SURFACE, TaskResult, TaskState, TaskVerdict,
};

#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct Cuts {
    pub tasks: bool,
    pub rounds: usize,
    pub objects: usize,
    pub dead_ends: usize,
    pub checks: usize,
    pub check_words: bool,
    pub free: Option<usize>,
    pub fold: bool,
}

fn cap(text: &str, max: usize) -> String {
    truncate_chars(text, max)
}
fn bounded(text: &str, ordinary: usize, cuts: &Cuts) -> String {
    cap(text, cuts.free.unwrap_or(ordinary).min(ordinary))
}

fn health_words(text: &str, data: &Loaded, cuts: &Cuts) -> String {
    let mut fields = data
        .agents
        .values()
        .map(|s| (s.as_str(), 100))
        .collect::<Vec<_>>();
    fields.push((&data.header.goal.goal.owner.name, 100));
    fields.extend(
        data.header
            .requests
            .iter()
            .filter_map(|r| r.details.waits_on.as_ref())
            .map(|p| (p.name.as_str(), 100)),
    );
    fields.extend(
        data.header
            .requests
            .iter()
            .filter_map(|r| match r.details.words.as_ref() {
                Some(RequestWords::BlockedGoal { needs }) => {
                    Some((needs.as_str(), BOUNDED_TITLE_CHARS))
                }
                _ => None,
            }),
    );
    fields.extend(data.objects.values().filter_map(|o| match o {
        Content::Event(e) => Some((e.by.as_str(), 100)),
        _ => None,
    }));
    fields.extend(
        data.records
            .updates
            .iter()
            .map(|u| (u.headline.as_str(), 200)),
    );
    fields.extend(data.records.terms.iter().map(|t| (t.title.as_str(), 200)));
    fields.extend(
        data.periods
            .iter()
            .flat_map(|c| c.periods.iter())
            .filter_map(|p| p.finish_reason.as_deref())
            .map(|s| (s, usize::MAX)),
    );
    fields.sort_by_key(|(s, max)| (Reverse(s.len()), *max));
    fields.dedup_by_key(|(s, _)| *s);
    fields
        .into_iter()
        .filter(|(s, _)| !s.is_empty())
        .fold(text.to_owned(), |line, (field, max)| {
            line.replace(field, &bounded(field, max, cuts))
        })
}

fn health_name(value: &impl serde::Serialize) -> String {
    serde_json::to_value(value)
        .ok()
        .and_then(|v| v.as_str().map(|s| s.replace('_', " ")))
        .unwrap_or_else(|| "New".into())
}

pub(super) fn goal_line(data: &Loaded, forms: AgentForms<'_>, cuts: &Cuts) -> Marked {
    let goal = &data.header.goal.goal;
    let pursued = goal
        .pursuer
        .as_ref()
        .map(|p| {
            Marked::from(" · pursued by ")
                .then(bounded(&p.agent.name, BOUNDED_NAME_CHARS, cuts))
                .then(Marked::mark(
                    "",
                    " (you)",
                    forms.is_viewer(&p.agent.id.to_string()),
                ))
        })
        .unwrap_or_default();
    Marked::from(format!(
        "{}: {} · {:?}",
        goal.key,
        bounded(&goal.title, BOUNDED_TITLE_CHARS, cuts),
        goal.state
    ))
    .then(pursued)
    .then(format!(
        " · owner {}",
        bounded(&goal.owner.name, BOUNDED_NAME_CHARS, cuts)
    ))
    .truncated(498)
}

pub(super) fn waiting(data: &Loaded, forms: AgentForms<'_>, newest: bool) -> Vec<Marked> {
    let mut requests = data.header.requests.iter().collect::<Vec<_>>();
    requests.sort_by_key(|r| (r.details.created_at, &r.details.id));
    if newest {
        requests.reverse();
    }
    let mut lines = requests
        .into_iter()
        .map(|r| {
            let prefix = r
                .from_task_key
                .as_ref()
                .map(|key| format!("On {key}:\n"))
                .unwrap_or_default();
            Marked::from(prefix).then(format_waiting_request_whole(r, forms))
        })
        .collect::<Vec<_>>();
    let mut notices = data
        .header
        .request_links
        .iter()
        .map(|s| Marked::from(s.as_str()))
        .collect::<Vec<_>>();
    if newest {
        notices.reverse();
    }
    lines.extend(notices);
    let mut suggestions = data.suggestions.iter().collect::<Vec<_>>();
    suggestions.sort_by_key(|s| (s.sent_at, s.id));
    if newest {
        suggestions.reverse();
    }
    lines.extend(suggestions.into_iter().map(|s| match &s.item {
        RequestRead::Waiting { say, .. } => Marked::from(say.as_str()),
        RequestRead::Full(suggestion) => {
            format_waiting_suggestion_whole(suggestion, s.recipient_agent_id, s.picked_up_at, forms)
        }
    }));
    lines
}

pub(super) fn chapter_name(data: &Loaded, ch: &GoalOutlineChapter, max: usize) -> String {
    let mut decisions = 0;
    let mut results = 0;
    for (_, content) in data
        .objects
        .iter()
        .filter(|(k, _)| k.0 == ch.heading.number)
    {
        match content {
            Content::Round(r) => decisions += r.decisions.len(),
            Content::Result { .. } => results += 1,
            _ => {}
        }
    }
    let failed = ch
        .checks
        .iter()
        .filter(|c| c.state == super::super::check_state::FAILED)
        .count();
    format!(
        "{}: {}, {}, {}",
        cap(&ch.heading.name, max),
        plural(decisions, "decision", "decisions"),
        plural(failed, "failed check", "failed checks"),
        plural(results, "result", "results"),
    )
}

fn plural(count: usize, singular: &str, plural: &str) -> String {
    if count == 1 {
        format!("{count} {singular}")
    } else {
        format!("{count} {plural}")
    }
}

pub(super) fn chapter_heading(data: &Loaded, ch: &GoalOutlineChapter, max: usize) -> String {
    format!(
        "Chapter {} · {} · {}",
        ch.heading.number,
        ch.heading.dates,
        chapter_name(data, ch, max)
    )
}

fn checks(ch: &GoalOutlineChapter, include_wording: bool) -> Vec<Marked> {
    ch.checks
        .iter()
        .map(|c| {
            let day = c
                .findings
                .first()
                .map(|f| format_month_day(f.recorded_at.0.fixed_offset()));
            if include_wording {
                return bearings::bearing_check(c, day).into();
            }
            let state = bearings::one_line(&c.state_line);
            let mut line = format!("{} · {state}", c.key);
            if let Some(day) = day
                && !state.ends_with(&format!(" · {day}"))
                && !state.contains(&format!(" · {day} · "))
            {
                line.push_str(&format!(" · {day}"));
            }
            line.into()
        })
        .collect()
}

pub(super) fn selected(
    data: &Loaded,
    query: &Query,
    forms: AgentForms<'_>,
) -> Result<Vec<Marked>, GoalError> {
    if let Some(number) = query.round {
        return selected_round(data, number);
    }
    let Some(number) = query.chapter else {
        return Ok(Vec::new());
    };
    let ch = data
        .chapters
        .get(&number)
        .ok_or_else(|| super::from_task(invalid("chapter")))?;
    let mut lines = chapter(data, ch, forms, query, &Cuts::default());
    if ch.heading.state == "live" {
        if let Some(plan) = &data.header.plan {
            lines.push(format!("Plan rev {}:", plan.number).into());
            lines.extend(plan.items.iter().map(|i| plan_item(data, i, forms)));
        }
        lines.extend(data.objects.values().filter_map(|o| {
            match o {
                Content::Task(t)
                    if data
                        .header
                        .plan
                        .as_ref()
                        .is_none_or(|p| !p.items.iter().any(|i| i.key == t.key)) =>
                {
                    Some(
                        format!(
                            "- {}: {} · {:?} · {}",
                            t.key,
                            cap(&t.title, 200),
                            t.state,
                            task_date(data, &t.key)
                        )
                        .into(),
                    )
                }
                _ => None,
            }
        }));
    }
    Ok(lines)
}

pub(super) fn object(
    data: &Loaded,
    content: &Content,
    forms: AgentForms<'_>,
    (round_cap, compact): (Option<usize>, bool),
) -> Marked {
    let request_cap = compact.then_some(BOUNDED_TITLE_CHARS);
    match content {
        Content::Round(r) => round_excerpt(r, round_cap),
        Content::Event(e) => event_line(e, request_cap),
        Content::Finding(f) if !compact => full_finding(data, f),
        Content::Finding(f) => finding_line(data, f),
        Content::Request(r) if !compact && r.details.status == PersonRequestStatus::Pending => {
            format_waiting_request_whole(r, forms)
        }
        Content::Request(r) => format_asked_request_line_capped(r, forms, request_cap),
        Content::Outcome(r) => format_outcome_line_capped(r, forms, request_cap),
        Content::RequestLink(line) => line.as_str().into(),
        Content::PlanRevision {
            number,
            diff,
            reason,
            ..
        } => format!("Plan rev {number} · {} · {reason}", diff.words).into(),
        Content::Result {
            task_key,
            by,
            version,
            result,
            verdicts,
            used_at,
            ..
        } => render_result(
            (task_key, by, *version),
            result,
            verdicts,
            *used_at,
            compact,
        ),
        Content::Task(t) => format!("{}: {} · {:?}", t.key, cap(&t.title, 200), t.state).into(),
        Content::Update {
            report,
            by,
            added_after_close,
            ..
        } => format!(
            "Update: {} · {}{}",
            cap(report.headline.as_deref().unwrap_or(""), 200),
            cap(by, 100),
            if *added_after_close {
                " · added after the close"
            } else {
                ""
            }
        )
        .into(),
    }
}

fn event_line(e: &GoalChapterEvent, max_request_words: Option<usize>) -> Marked {
    let date = format_month_day(e.at.0.fixed_offset());
    if matches!(e.kind.as_str(), "request" | "outcome") {
        let words = max_request_words
            .map_or_else(|| e.words.clone(), |max| cap_event_request_words(e, max));
        if e.by.is_empty() {
            format!("{words} · {date}")
        } else {
            format!("{words} · {} · {date}", cap(&e.by, 100))
        }
    } else {
        format!("{} · {date}", e.words)
    }
    .into()
}

fn cap_event_request_words(e: &GoalChapterEvent, max: usize) -> String {
    const WAITING_SUFFIX: &str = " · still waiting when the chapter closed";
    if e.kind == "request"
        && let Some(body) = e.words.strip_suffix(WAITING_SUFFIX)
    {
        return format!("{}{WAITING_SUFFIX}", cap_one_line(body, max));
    }
    cap_one_line(&e.words, max)
}

fn finding_line(data: &Loaded, f: &GoalFinding) -> Marked {
    let key = data
        .records
        .checks
        .get(&f.check)
        .map(|n| format!("{} ", format_key(KeyKind::Check, *n)))
        .unwrap_or_default();
    format!(
        "{key}{} · {} · {}",
        f.verdict,
        cap(&f.source.by.name, 100),
        format_month_day(f.recorded_at.0.fixed_offset())
    )
    .into()
}

fn full_finding(data: &Loaded, f: &GoalFinding) -> Marked {
    let mut lines = vec![finding_line(data, f)];
    if let Some(reading) = &f.reading {
        lines.push(format!("Reading: {} {}", reading.value, reading.unit).into());
    }
    if let Some(evidence) = &f.evidence {
        lines.push(
            format!(
                "Evidence by {} · {}",
                cap(&evidence.by.name, 100),
                format_month_day(evidence.at.0.fixed_offset())
            )
            .into(),
        );
        lines.extend(
            evidence
                .link
                .iter()
                .chain(&evidence.note)
                .map(|s| s.as_str().into()),
        );
        if let Some(file) = &evidence.file {
            lines.push(format!("{}: {}", file.key, file.name).into());
            lines.extend(
                file.removed
                    .as_ref()
                    .or(file.short_link.as_ref())
                    .map(|s| s.as_str().into()),
            );
        }
    }
    Marked::join(lines, "\n")
}

fn round_lines(r: &GoalOutlineRound) -> Vec<String> {
    let mut lines = vec![format!(
        "Round {}: {} · {}",
        r.number,
        r.headline,
        cap(&r.by, 100)
    )];
    lines.extend(r.plan_read_back.iter().cloned());
    for (key, d) in &r.decisions {
        lines.push(format!("{key}: {}", d.choice));
        lines.extend(d.reason.iter().map(|s| format!("Reason: {s}")));
        lines.extend(
            d.alternatives_ruled_out
                .iter()
                .map(|s| format!("Ruled out: {s}")),
        );
        lines.extend(d.dead_ends.iter().map(|s| format!("Dead ends: {s}")));
    }
    lines.extend(r.found.iter().map(format_found));
    lines
}

fn round(r: &GoalOutlineRound) -> Marked {
    round_lines(r).join("\n").into()
}

fn format_found(f: &NewRoundFound) -> String {
    format!(
        "Found: {}{}",
        f.words,
        f.evidence_link
            .as_ref()
            .map(|s| format!(" · {s}"))
            .unwrap_or_default()
    )
}

fn chapter(
    data: &Loaded,
    ch: &GoalOutlineChapter,
    forms: AgentForms<'_>,
    query: &Query,
    cuts: &Cuts,
) -> Vec<Marked> {
    let mut lines = chapter_preface(data, ch);
    let omitted = if query.chapter.is_some() {
        BTreeSet::new()
    } else {
        oldest_objects(data)
            .into_iter()
            .take(cuts.objects)
            .collect()
    };
    let mut rows = data
        .objects
        .iter()
        .filter(|(k, _)| k.0 == ch.heading.number && !omitted.contains(k))
        .collect::<Vec<_>>();
    if query.newest {
        rows.sort_by_key(|(k, _)| (k.1, Reverse((k.2, k.3))));
    }
    let mut rounds = data
        .records
        .rounds
        .iter()
        .filter(|r| {
            data.periods
                .iter()
                .any(|c| c.number == ch.heading.number && c.contains(r.created_at))
        })
        .map(|r| r.number)
        .collect::<Vec<_>>();
    rounds.sort_unstable();
    let oldest_full = rounds
        .into_iter()
        .rev()
        .take(3_usize.saturating_sub(cuts.rounds))
        .min();
    for (label, kind) in [
        ("Asked and decided:", 0),
        ("Checked and found:", 1),
        ("Results:", 2),
    ] {
        let mut group = chapter_group((data, ch), (&rows, oldest_full), (forms, query), kind);
        if kind == 1 {
            group.extend(checks(ch, query.chapter.is_some()));
        }
        if !group.is_empty() {
            lines.push(label.into());
            lines.extend(group);
        }
    }
    lines.extend(chapter_tail(data, ch, &rows, forms, query));
    lines
}

fn chapter_tail(
    data: &Loaded,
    ch: &GoalOutlineChapter,
    rows: &[(&Position, &Content)],
    forms: AgentForms<'_>,
    query: &Query,
) -> Vec<Marked> {
    let mut lines = Vec::new();
    lines.extend(
        rows.iter()
            .filter(|(_, o)| section(o) == 3 && !matches!(o, Content::Task(_)))
            .map(|(_, o)| {
                let line = match o {
                    Content::Update {
                        report,
                        by,
                        added_after_close,
                        ..
                    } if query.chapter.is_some() => {
                        full_update(data, report, by, *added_after_close)
                    }
                    _ => object(data, o, forms, (None, false)),
                };
                match o {
                    Content::PlanRevision { number, .. } => {
                        line.then(plan_mark(data, *number, forms))
                    }
                    _ => line,
                }
            }),
    );
    lines.push(
        format!(
            "Tasks: {} done · {} failed · {} open",
            ch.tasks.done, ch.tasks.failed, ch.tasks.open
        )
        .into(),
    );
    lines
}

fn full_update(data: &Loaded, report: &NewGoalUpdate, by: &str, added_after_close: bool) -> Marked {
    let mut lines = vec![format!(
        "Update: {} · {by}{}",
        report.headline.as_deref().unwrap_or(""),
        if added_after_close {
            " · added after the close"
        } else {
            ""
        },
    )];
    lines.extend(
        report
            .health
            .iter()
            .map(|h| format!("Health: {}", health_name(h))),
    );
    for (label, text) in [
        ("Plan", &report.plan),
        ("Remaining", &report.remaining),
        ("Next", &report.next),
        ("Stopped", &report.stopped),
    ] {
        lines.extend(text.iter().map(|text| format!("{label}: {text}")));
    }
    for verified in &report.verified {
        let key = stored_id(&verified.check)
            .and_then(|id| data.records.checks.get(&id))
            .map(|&number| format_key(KeyKind::Check, number))
            .unwrap_or_else(|| verified.check.clone());
        lines.push(format!("{key}: {}", verified.text));
    }
    for result in &report.results {
        let key = data
            .tasks
            .iter()
            .find(|t| crate::encode_task_id(t.random_id) == result.task)
            .map(|t| format_key(KeyKind::Task, t.number))
            .unwrap_or_else(|| result.task.clone());
        lines.push(format!("Result: {key} v{}", result.version));
    }
    if report.done {
        lines.push("Reported done".into());
    }
    lines.join("\n").into()
}

fn chapter_preface(data: &Loaded, ch: &GoalOutlineChapter) -> Vec<Marked> {
    let mut lines = Vec::new();
    if !ch.heading.plan_change.is_empty() {
        lines.push(ch.heading.plan_change.as_str().into());
    }
    if !ch.heading.spend.is_empty() {
        lines.push(
            format!(
                "Spend: {}",
                ch.heading
                    .spend
                    .iter()
                    .map(|a| spend_words::amount(a.amount, &a.unit))
                    .collect::<Vec<_>>()
                    .join(" · ")
            )
            .into(),
        );
    }
    if let Some(periods) = data.periods.iter().find(|p| p.number == ch.heading.number) {
        lines.extend(
            periods
                .periods
                .iter()
                .filter(|p| p.outcome.as_deref() == Some("skipped"))
                .map(|p| {
                    format!(
                        "Week break · {}",
                        super::super::update_reads::period_dates(p, p)
                    )
                    .into()
                }),
        );
    }
    lines
}

fn section(content: &Content) -> u8 {
    match content {
        Content::Round(_) | Content::Request(_) | Content::Outcome(_) | Content::RequestLink(_) => {
            0
        }
        Content::Event(e) if matches!(e.kind.as_str(), "request" | "outcome") => 0,
        Content::Finding(_) => 1,
        Content::Result { .. } => 2,
        Content::Event(_)
        | Content::PlanRevision { .. }
        | Content::Task(_)
        | Content::Update { .. } => 3,
    }
}

fn cap_round_line(text: &str, number: i64) -> (String, bool) {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() > 200 {
        (
            format!("{} · ask for round {number}", cap(&line, 200)),
            true,
        )
    } else {
        (line, false)
    }
}

fn cap_decision(choice: &str, number: i64) -> String {
    cap_round_line(choice, number).0
}

fn cap_found(f: &NewRoundFound, number: i64) -> String {
    let (line, capped) = cap_round_line(&format_found(f), number);
    if capped {
        line
    } else {
        format!("{line} · Round {number}")
    }
}

pub(super) fn whole(
    (read, data): (&Read<'_>, &Loaded),
    query: &Query,
    forms: AgentForms<'_>,
    cuts: &Cuts,
    waiting: &Marked,
) -> Marked {
    let goal = &data.header.goal.goal;
    let mut out = vec![goal_line(data, forms, cuts)];
    out.push(health_line(data, cuts));
    out.push(goal.checks_passed.as_str().into());
    if waiting.chars() > 0 {
        out.push(waiting.clone());
    }
    if read
        .cursor
        .state
        .settings()
        .released
        .contains(SUGGESTIONS_SURFACE)
        && data.suggestions.is_empty()
    {
        out.push("No suggestions wait.".into());
    }
    let due = goal
        .next_update_due
        .map(|d| {
            data.periods
                .iter()
                .flat_map(|c| &c.periods)
                .find(|p| p.due_at == d.0)
                .and_then(|p| {
                    super::super::update_reads::date_in_zone(d.0.fixed_offset(), &p.zone).ok()
                })
                .unwrap_or_else(|| format_month_day(d.0.fixed_offset()))
        })
        .unwrap_or_else(|| "none".into());
    out.push(format!("Terms v{} · next update due {due}", goal.terms.version).into());
    out.extend(spend_line(data, cuts));
    out.extend(header_checks(data, cuts, forms));
    if let Some(plan) = &data.header.plan {
        out.push(
            Marked::from(format!(
                "Plan rev {} · {} of {} items done",
                plan.number, plan.done_count, plan.total_count
            ))
            .then(plan_mark(data, plan.number, forms)),
        );
    }
    out.extend(unclaimed_tasks(read, data, cuts));
    out.extend(history_tail(data, query, forms, cuts));
    Marked::join(out, "\n")
}

fn health_line(data: &Loaded, cuts: &Cuts) -> Marked {
    let goal = &data.header.goal.goal;
    let health = &goal.health;
    let reason = health_words(&health.reason, data, cuts);
    let first = match health.health {
        Some(value) => {
            let name = health_name(&value);
            if reason.is_empty() {
                format!("Health: {name}")
            } else {
                format!("Health: {name} · {reason}")
            }
        }
        None => {
            if reason.is_empty() {
                "Health: New".into()
            } else {
                format!("Health: {reason}")
            }
        }
    };
    let mut health_lines = vec![first];
    let count = if cuts.fold {
        health.fired.len().min(1)
    } else {
        health.fired.len()
    };
    health_lines.extend(health.fired[..count].iter().map(|r| {
        format!(
            "{}: {}",
            health_name(&r.health),
            health_words(&r.reason, data, cuts)
        )
    }));
    if count < health.fired.len() {
        health_lines.push(format!(
            "+ {} · ask for {}",
            plural(health.fired.len() - count, "more rule", "more rules"),
            goal.key
        ));
    }
    health_lines.join(" · ").into()
}

fn spend_line(data: &Loaded, cuts: &Cuts) -> Option<Marked> {
    let goal = &data.header.goal.goal;
    let mut units = BTreeMap::new();
    for figure in &goal.spend.figures {
        let total = units
            .entry(figure.unit.to_lowercase())
            .or_insert((0.0, figure.as_of.0));
        total.0 += figure.amount;
        total.1 = total.1.max(figure.as_of.0);
    }
    let limit = if cuts.fold { 1 } else { usize::MAX };
    let mut spend = units
        .iter()
        .take(limit)
        .map(|(unit, (amount, at))| {
            format!(
                "{} · {}",
                spend_words::amount(*amount, unit),
                format_month_day(at.fixed_offset())
            )
        })
        .collect::<Vec<_>>();
    if cuts.fold && units.len() > 1 {
        spend.push(format!(
            "+ {} · ask for {}",
            plural(units.len() - 1, "more unit", "more units"),
            goal.key
        ));
    }
    spend.extend(
        goal.spend
            .stopped
            .iter()
            .take(limit)
            .map(|s| format!("{} reports stopped", bounded(&s.agent.name, 100, cuts))),
    );
    if cuts.fold && goal.spend.stopped.len() > 1 {
        spend.push(format!(
            "+ {} more stopped · ask for {}",
            goal.spend.stopped.len() - 1,
            goal.key
        ));
    }
    (!spend.is_empty()).then(|| format!("Spend: {}", spend.join(" · ")).into())
}

fn header_checks(data: &Loaded, cuts: &Cuts, forms: AgentForms<'_>) -> Vec<Marked> {
    let goal = &data.header.goal.goal;
    let mut out = Vec::new();
    let checks = &data.header.goal.checks;
    let kept = checks.len().saturating_sub(cuts.checks);
    out.extend(checks[..kept].iter().map(|c| {
        let line: Marked = if cuts.check_words {
            format!(
                "{} {} · {}",
                c.key,
                cap(&bearings::plain(&c.wording), 200),
                bearings::one_line(&c.state_line)
            )
            .into()
        } else {
            bearings::bearing_check(
                c,
                c.findings
                    .first()
                    .map(|f| format_month_day(f.recorded_at.0.fixed_offset())),
            )
            .into()
        };
        let mine = c
            .findings
            .first()
            .is_some_and(|f| f.verdict == "pass" && forms.is_viewer(&f.source.by.id.to_string()));
        line.then(Marked::mark("", " · you say it passes", mine))
    }));
    if kept < checks.len() {
        out.push(format!("{} more checks at {}", checks.len() - kept, goal.short_link).into());
    }
    out
}

fn unclaimed_tasks(read: &Read<'_>, data: &Loaded, cuts: &Cuts) -> Vec<Marked> {
    let mut out = Vec::new();
    let mut tasks = data
        .objects
        .values()
        .filter_map(|o| match o {
            Content::Task(t) if t.state == TaskState::Planned => Some(t),
            _ => None,
        })
        .collect::<Vec<_>>();
    tasks.sort_by_key(|t| {
        t.key
            .trim_start_matches("T-")
            .parse::<i64>()
            .unwrap_or(i64::MAX)
    });
    let keep = if cuts.tasks {
        tasks.len().min(10)
    } else {
        tasks.len()
    };
    out.extend(tasks[..keep].iter().map(|t| {
        let at = data
            .tasks
            .iter()
            .find(|row| row.number.to_string() == t.key.trim_start_matches("T-"))
            .map(|row| row.state_changed_at);
        let age = at
            .map(|at| super::super::read::doing_now_age(read.cursor.state.read_time(), at))
            .unwrap_or_default();
        let status = if age.is_empty() {
            "unclaimed · planned".to_owned()
        } else {
            format!("unclaimed · planned {age}")
        };
        format!("- {}: {} · {status}", t.key, bounded(&t.title, 200, cuts)).into()
    }));
    let live = data.chapters.values().find(|c| c.heading.state == "live");
    if keep < tasks.len() {
        out.push(
            format!(
                "+ {} unclaimed · ask for chapter {}",
                tasks.len() - keep,
                live.map_or(1, |c| c.heading.number)
            )
            .into(),
        );
    }
    out
}

fn history_tail(data: &Loaded, query: &Query, forms: AgentForms<'_>, cuts: &Cuts) -> Vec<Marked> {
    let goal = &data.header.goal.goal;
    let mut out = Vec::new();
    let kept = data.dead_ends.len().saturating_sub(cuts.dead_ends);
    out.extend(
        data.dead_ends[..kept]
            .iter()
            .map(|s| Marked::from(s.as_str())),
    );
    if cuts.dead_ends > 0 {
        out.push(
            format!(
                "{} more dead ends · ask for {}'s dead ends",
                cuts.dead_ends, goal.key
            )
            .into(),
        );
    }
    if cuts.objects > 0 {
        out.push(
            omitted_line(
                cuts.objects,
                oldest_objects(data)
                    .into_iter()
                    .take(cuts.objects)
                    .map(|k| k.0)
                    .max()
                    .unwrap_or(1),
            )
            .into(),
        );
    }
    let mut chapters = data.chapters.values().rev().take(2).collect::<Vec<_>>();
    if !query.newest {
        chapters.reverse();
    }
    for ch in chapters {
        if cuts.free.is_some() && ch.heading.state != "live" {
            continue;
        }
        out.push(chapter_heading(data, ch, cuts.free.unwrap_or(200)).into());
        if cuts.free.is_none() {
            out.extend(chapter(data, ch, forms, query, cuts));
        }
    }
    out.extend(end_line(data, cuts));
    out
}

fn round_excerpt_cap(
    ch: &GoalOutlineChapter,
    r: &GoalOutlineRound,
    oldest_full: Option<i64>,
    query: &Query,
) -> Option<usize> {
    query.chapter.is_none().then_some(
        if ch.heading.state == "live" && oldest_full.is_some_and(|n| r.number >= n) {
            2_000
        } else {
            0
        },
    )
}

fn chapter_group(
    (data, ch): (&Loaded, &GoalOutlineChapter),
    (rows, oldest_full): (&[(&Position, &Content)], Option<i64>),
    (forms, query): (AgentForms<'_>, &Query),
    kind: u8,
) -> Vec<Marked> {
    let mut group = Vec::new();
    for (_, content) in rows {
        if section(content) == kind {
            let excerpt = match content {
                Content::Round(r) => round_excerpt_cap(ch, r, oldest_full, query),
                _ => None,
            };
            group.push(object(
                data,
                content,
                forms,
                (excerpt, query.chapter.is_none()),
            ));
            if let Content::Round(r) = content
                && excerpt == Some(0)
            {
                group.extend(r.decisions.iter().map(|(key, d)| {
                    format!("{key}: {}", cap_decision(&d.choice, r.number)).into()
                }));
            }
        } else if kind == 1
            && let Content::Round(r) = content
            && round_excerpt_cap(ch, r, oldest_full, query) == Some(0)
        {
            group.extend(r.found.iter().map(|f| cap_found(f, r.number).into()));
        }
    }
    group
}

fn round_excerpt(r: &GoalOutlineRound, round_cap: Option<usize>) -> Marked {
    if round_cap == Some(0) {
        return format!(
            "Round {}: {} · {}",
            r.number,
            cap(&r.headline, 200),
            cap(&r.by, 100)
        )
        .into();
    }
    let full = round(r);
    match round_cap {
        Some(max) if full.chars() > max => full
            .truncated(max.saturating_sub(50))
            .then(format!("… · ask for round {}", r.number)),
        _ => full,
    }
}

fn render_result(
    (task_key, by, version): (&str, &str, i64),
    result: &TaskResult,
    verdicts: &[TaskVerdict],
    used_at: Option<lorebay_http::ApiTime>,
    compact: bool,
) -> Marked {
    if compact {
        return result_line(
            (task_key, by, version),
            result.headline.as_deref(),
            verdicts,
            used_at,
            Some(BOUNDED_TITLE_CHARS),
        );
    }
    full_result((task_key, by, version), result, verdicts, used_at)
}

fn result_line(
    (task_key, by, version): (&str, &str, i64),
    headline: Option<&str>,
    verdicts: &[TaskVerdict],
    used_at: Option<lorebay_http::ApiTime>,
    max_headline: Option<usize>,
) -> Marked {
    let used = used_at
        .map(|at| {
            format!(
                " · used by {} · {}",
                cap(by, 100),
                format_month_day(at.0.fixed_offset())
            )
        })
        .unwrap_or_default();
    let headline = headline.unwrap_or("Result");
    let headline = max_headline.map_or_else(|| headline.to_owned(), |max| cap(headline, max));
    format!(
        "{task_key} result v{version}: {headline} · {}{used}",
        verdicts
            .iter()
            .filter(|v| v.voided_by.is_none())
            .max_by_key(|v| v.sequence)
            .map_or("unreviewed", |v| v.verdict.group_words())
    )
    .into()
}

fn full_result(
    (task_key, by, version): (&str, &str, i64),
    result: &TaskResult,
    verdicts: &[TaskVerdict],
    used_at: Option<lorebay_http::ApiTime>,
) -> Marked {
    let mut lines = vec![result_line(
        (task_key, by, version),
        result.headline.as_deref(),
        verdicts,
        used_at,
        None,
    )];
    lines.extend(result.deliverables.iter().map(result_deliverable));
    push_result_decisions(result, &mut lines);
    push_result_verified(result, &mut lines);
    push_result_open(result, &mut lines);
    if let Some(next) = &result.next {
        lines.push(format!("Next: {next}").into());
    }
    if let Some(confidence) = &result.confidence {
        lines.push(
            format!(
                "Confidence: {} — {}",
                confidence.level.as_str(),
                confidence.reason
            )
            .into(),
        );
    }
    Marked::join(lines, "\n")
}

fn result_deliverable(entry: &ResultDeliverable) -> Marked {
    match entry {
        ResultDeliverable::File(file) => {
            if let Some(link) = &file.file.link {
                let ver = link
                    .version
                    .as_deref()
                    .map(|v| format!(" · {v}"))
                    .unwrap_or_default();
                format!(
                    "Deliverable: {} · link {}{ver} · {}",
                    file.file.key, link.address, file.title
                )
            } else {
                let ver = file
                    .file
                    .version
                    .map(|v| format!(" v{v}"))
                    .unwrap_or_default();
                let role = file
                    .file
                    .role
                    .map(|r| match r {
                        AgentFileRole::Requested => " · requested",
                        AgentFileRole::Supporting => " · supporting",
                    })
                    .unwrap_or_default();
                let link = file
                    .file
                    .short_link
                    .as_deref()
                    .map(|s| format!(" · {s}"))
                    .unwrap_or_default();
                format!(
                    "Deliverable: {}{ver} · {}{role}{link}",
                    file.file.key, file.title
                )
            }
        }
        ResultDeliverable::Tombstone(t) => {
            format!("Deliverable: {}: {} · {}", t.key, t.name, t.tombstone)
        }
    }
    .into()
}

fn push_result_decisions(result: &TaskResult, lines: &mut Vec<Marked>) {
    for d in &result.decisions {
        lines.push(format!("Decision: {}", d.choice).into());
        lines.extend(d.reason.iter().map(|s| format!("Reason: {s}").into()));
        lines.extend(
            d.alternatives_ruled_out
                .iter()
                .map(|s| format!("Ruled out: {s}").into()),
        );
        lines.extend(d.dead_ends.iter().map(|s| format!("Dead ends: {s}").into()));
        lines.extend(
            d.checkpoint
                .iter()
                .map(|s| format!("Checkpoint: {s}").into()),
        );
    }
}

fn push_result_verified(result: &TaskResult, lines: &mut Vec<Marked>) {
    if let Some(count) = &result.verified_count {
        lines.push(format!("Verified: {count}").into());
    }
    for v in &result.verified {
        let evidence = v
            .evidence_tombstone
            .as_ref()
            .map(|t| t.tombstone.as_str())
            .or(v.evidence.as_deref());
        let mut line = format!("Verified {}: {} · {}", v.key, v.what, v.state_line);
        if let Some(evidence) = evidence {
            line.push_str(&format!(" · {evidence}"));
        }
        if let Some(checkpoint) = &v.checkpoint {
            line.push_str(&format!(" · checkpoint: {checkpoint}"));
        }
        lines.push(line.into());
        for o in &v.outcomes {
            let verdict = if o.pass { "pass" } else { "fail" };
            let at = chrono::DateTime::from_timestamp_millis(o.at)
                .unwrap_or_default()
                .fixed_offset();
            let mut outcome = format!(
                "Outcome: {verdict} by {} · {}",
                cap(&o.by.name, 100),
                format_month_day(at)
            );
            if let Some(evidence) = &o.evidence {
                outcome.push_str(&format!(" · {evidence}"));
            }
            if let Some(note) = &o.note {
                outcome.push_str(&format!(" · {note}"));
            }
            lines.push(outcome.into());
        }
    }
}

fn push_result_open(result: &TaskResult, lines: &mut Vec<Marked>) {
    for note in &result.open {
        let kind = match note.kind {
            OpenNoteKind::Note => "Note",
            OpenNoteKind::WatchFor => "Watch for",
        };
        let mut line = format!("{kind}: {}", note.text);
        if let Some(if_happens) = &note.if_happens {
            line.push_str(&format!(" · if happens: {if_happens}"));
        }
        if let Some(passage) = &note.passage {
            line.push_str(&format!(
                " · {} v{} L{}-{}: {}",
                passage.file.key,
                passage.version,
                passage.lines.start,
                passage.lines.end,
                passage.quote
            ));
        }
        if let Some(checkpoint) = &note.checkpoint {
            line.push_str(&format!(" · checkpoint: {checkpoint}"));
        }
        lines.push(line.into());
    }
}

fn end_line(data: &Loaded, cuts: &Cuts) -> Option<Marked> {
    let goal = &data.header.goal.goal;
    let end = data
        .objects
        .values()
        .filter_map(|o| match o {
            Content::Event(e)
                if matches!(
                    e.kind.as_str(),
                    "achieved" | "dropped" | "returned_to_proposed"
                ) =>
            {
                Some(e)
            }
            _ => None,
        })
        .next_back()
        .filter(|_| goal.state != super::super::GoalState::Active)?;
    Some(
        format!(
            "{} · {}",
            health_words(&end.words, data, cuts),
            format_month_day(end.at.0.fixed_offset())
        )
        .into(),
    )
}

fn selected_round(data: &Loaded, number: i64) -> Result<Vec<Marked>, GoalError> {
    let selected = data
        .objects
        .values()
        .find_map(|o| match o {
            Content::Round(r) if r.number == number => Some(r),
            _ => None,
        })
        .ok_or_else(|| super::from_task(invalid("round")))?;
    Ok(round_lines(selected)
        .into_iter()
        .map(Marked::from)
        .collect())
}

fn task_date(data: &Loaded, key: &str) -> String {
    data.tasks
        .iter()
        .find(|t| format!("T-{}", t.number) == key)
        .map(|t| format_month_day(t.state_changed_at))
        .unwrap_or_default()
}

fn plan_mark(data: &Loaded, number: i64, forms: AgentForms<'_>) -> Marked {
    let mine = data
        .records
        .plans
        .iter()
        .find(|p| p.number == number)
        .is_some_and(|p| forms.is_viewer(&p.agent_id.to_string()));
    Marked::mark("", " · yours", mine)
}

pub(super) fn oldest_objects(data: &Loaded) -> Vec<Position> {
    let earliest = data
        .chapters
        .keys()
        .rev()
        .take(2)
        .next_back()
        .copied()
        .unwrap_or(1);
    let mut keys = data
        .objects
        .iter()
        .filter(|(k, v)| k.0 >= earliest && !matches!(v, Content::Task(_)))
        .map(|(k, _)| *k)
        .collect::<Vec<_>>();
    keys.sort_by_key(|k| (k.2, k.3, k.1));
    keys
}

fn plan_item(data: &Loaded, i: &GoalPlanItem, forms: AgentForms<'_>) -> Marked {
    let keys = |checks: &[GoalPlanCheckRef]| {
        checks
            .iter()
            .map(|c| c.key.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    };
    let mut parts = vec![
        format!("- {}: {}", i.key, cap(&i.title, 200)),
        format!("{:?}", i.state),
    ];
    if !i.serves.is_empty() {
        parts.push(format!("serves {}", keys(&i.serves)));
    }
    if !i.verifies.is_empty() {
        parts.push(format!("verifies {}", keys(&i.verifies)));
    }
    parts.push(format!(
        "planned by {}",
        cap(
            forms.name(Some(&i.planned_by.id.to_string()), &i.planned_by.name),
            100
        )
    ));
    let date = task_date(data, &i.key);
    if !date.is_empty() {
        parts.push(date);
    }
    parts.join(" · ").into()
}
