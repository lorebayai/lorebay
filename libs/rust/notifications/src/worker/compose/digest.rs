use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::Range;

use chrono::{DateTime, NaiveDate, Utc};
use lorebay_core::{InboxTask, ProposalFacts};
use lorebay_database::Database;
use lorebay_messages::{Message, TimeStyle, Value as MessageValue, message};
use lorebay_storage::restore_released_at;
use url::Url;
use uuid::Uuid;

use crate::card::{Button, Checks, Heading};
use crate::delivery::event_key;
use crate::email::{DigestBody, DigestRow, DigestSection, WaitingSubject, is_local_target};
use crate::entity::digest_setting;
use crate::entity::notification_delivery::Model;
use crate::repository::digest_setting::DigestSettingRows;
use crate::repository::notification::{DigestPage, NotificationRows, StoredUpdate};
use crate::repository::notification_delivery::DeliveryRows;
use crate::repository::notification_relay_item::RelayItemRows;
use crate::zone::{long_month_day, previous_day, same_day, time_in, weekday_long_date};
use crate::{
    ANSWER_NOT_SENT_KEY, Action, CommentNoticeFacts, CurrentNotification, DeliveryWorker,
    DigestAsk, DigestContributions, DigestGoal, DigestRequest, DigestResult, DigestUpdateLine,
    DigestUpdates, Fields, Link, NotificationCandidate, NotificationFacts, NotificationReadKind,
    NotificationReader, NotificationSource, RenderContext, RenderedText, SPACES_ADDED,
    SPACES_FORMER_OWNER_RETURNED, SPACES_REMOVED, TaskNames, UpdateKind, added_to, addition,
    delivered_result, email_quote, failed_task, format_email_quote, is_erased, large_words,
    messages, open_label, readable_fields, result_agent, with_moment_facts,
};

use super::{Content, Reason, Resolution, WAITING_PATH, named, reader, unrenderable};

impl DeliveryWorker {
    pub(super) async fn compose_digest(
        &self,
        database: &Database,
        row: &Model,
        context: &RenderContext,
        restarted: Option<DateTime<Utc>>,
    ) -> Result<Content, Resolution> {
        let scope = reader(row);
        let (Some(tenant), Some(person)) = (scope.tenant_id, scope.person_id) else {
            return Err(unrenderable());
        };
        let namespace = named(&context.names, tenant)?;
        let window = self.digest_window(database, row, restarted).await?;
        let Gathering {
            updates, left_out, ..
        } = self
            .digest_updates(database, &scope, &window, context)
            .await?;
        let ask = DigestAsk {
            account_id: scope.account_id,
            tenant_id: tenant,
            person_id: person,
            zone: context.zone.clone(),
            window,
            updates,
        };
        let contributions = self
            .settings
            .sections
            .sections(&ask)
            .await
            .map_err(|_| Resolution::unavailable())?;
        let week_end = if same_day(ask.window.start, ask.window.end, &ask.zone) {
            ask.window.end
        } else {
            previous_day(ask.window.end, &ask.zone)
        };
        let digest = Digest {
            tenant,
            namespace,
            personal: self.is_personal(scope.account_id, tenant).await?,
            cadence: Cadence::from_source(&row.source_key)?,
            date: weekday_long_date(ask.window.end, &ask.zone),
            from_date: long_month_day(ask.window.start, &ask.zone),
            week_end: long_month_day(week_end, &ask.zone),
            same_day: same_day(ask.window.start, week_end, &ask.zone),
            daily_requests: self.settings.emails.daily_requests,
        };
        let setting = DigestSettingRows::new(database.connection())
            .find(scope.account_id)
            .await
            .map_err(|_| Resolution::unavailable())?
            .ok_or_else(Resolution::unavailable)?;
        let quiet = is_quiet(&ask.updates, &contributions);
        // News the reader has, or can't have, is never followed by mail that says nothing is new.
        if quiet && (setting.skip_quiet || left_out) {
            return Err(Resolution::Skipped(Reason::QuietDay));
        }
        let schedule = digest
            .cadence
            .schedule(&setting, &ask)
            .ok_or_else(unrenderable)?;
        Ok(digest.content(context, (&ask.updates, &contributions), schedule, quiet))
    }

    async fn is_personal(&self, account: Uuid, tenant: Uuid) -> Result<bool, Resolution> {
        let personal = self
            .settings
            .directory
            .personal_namespaces(&[account])
            .await
            .map_err(|_| Resolution::unavailable())?;
        Ok(personal.get(&account).is_some_and(|&(id, _)| id == tenant))
    }

    async fn digest_window(
        &self,
        database: &Database,
        row: &Model,
        restarted: Option<DateTime<Utc>>,
    ) -> Result<Range<DateTime<Utc>>, Resolution> {
        let (Some(floor), Some(slot)) = (row.digest_period_started_at, row.slot_at) else {
            return Err(unrenderable());
        };
        let end = slot.to_utc();
        if let Some(saved) = row.digest_window_started_at {
            return Ok(saved.to_utc()..end);
        }
        let now = self.now().fixed_offset();
        let saved = database
            .write(async |tx| {
                let rows = DeliveryRows::new(tx);
                let start = rows
                    .prior_digest_slot(row, floor, slot)
                    .await?
                    .unwrap_or(floor);
                let start = restarted.map_or(start, |at| start.max(at.fixed_offset()));
                let released = restore_released_at(tx).await?;
                let start = released.map_or(start, |at| start.max(at));
                let owned = rows.freeze_digest_start(row, start, now).await?;
                Ok::<_, sea_orm::DbErr>(owned.then_some(start))
            })
            .await
            .map_err(|_| Resolution::unavailable())?;
        let start = saved.ok_or(Resolution::Discarded)?;
        Ok(start.to_utc()..end)
    }

    async fn digest_updates<'a>(
        &self,
        database: &'a Database,
        scope: &'a NotificationReader,
        window: &Range<DateTime<Utc>>,
        context: &'a RenderContext,
    ) -> Result<Gathering<'a>, Resolution> {
        let (Some(tenant), Some(person)) = (scope.tenant_id, scope.person_id) else {
            return Err(unrenderable());
        };
        let rows = NotificationRows::new(database.connection());
        let mut query = DigestPage {
            account: scope.account_id,
            tenant,
            person,
            start: window.start.fixed_offset(),
            end: window.end.fixed_offset(),
            before: None,
        };
        let mut gathering = Gathering {
            database,
            scope,
            context,
            person,
            lines: self.settings.emails.digest_lines,
            updates: DigestUpdates::default(),
            left_out: false,
            erased: Vec::new(),
            additions: None,
        };
        loop {
            let page = rows
                .unread_in_window(&query, self.settings.emails.emails_batch)
                .await
                .map_err(|_| Resolution::unavailable())?;
            let Some(last) = page.last() else {
                gathering.list_erased();
                return Ok(gathering);
            };
            query.before = Some((last.row.occurred_at, last.row.id));
            self.digest_page(&mut gathering, page).await?;
        }
    }

    /// Leaves out what was already mailed on its own, of the updates the reader may see.
    async fn unmailed<'a>(
        &self,
        gathering: &mut Gathering<'_>,
        mut readable: Vec<(StoredUpdate, &'a NotificationFacts)>,
    ) -> Result<Vec<(StoredUpdate, &'a NotificationFacts)>, Resolution> {
        let events = readable
            .iter()
            .map(|(update, _)| event_key(update.row.event_id));
        let sent = DeliveryRows::new(gathering.database.connection())
            .sent_notices(gathering.scope.account_id, events.collect())
            .await
            .map_err(|_| Resolution::unavailable())?;
        let events: Vec<_> = readable
            .iter()
            .map(|(update, _)| update.row.event_id)
            .collect();
        let copied = RelayItemRows::new(gathering.database.connection())
            .sent_events(gathering.scope.account_id, &events)
            .await
            .map_err(|_| Resolution::unavailable())?;
        let found = readable.len();
        readable.retain(|(update, _)| {
            !sent.contains(&(event_key(update.row.event_id), update.row.type_key.clone()))
                && !copied.contains(&update.row.event_id)
        });
        gathering.left_out |= readable.len() < found;
        Ok(readable)
    }

    async fn digest_page(
        &self,
        gathering: &mut Gathering<'_>,
        page: Vec<StoredUpdate>,
    ) -> Result<(), Resolution> {
        let pairs = page
            .into_iter()
            .filter_map(|update| {
                self.digest_candidate(&update)
                    .map(|result| result.map(|candidate| (update, candidate)))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let (page, candidates): (Vec<_>, Vec<_>) = pairs.into_iter().unzip();
        if candidates.is_empty() {
            return Ok(());
        }
        let directory = &self.settings.directory;
        let current = directory
            .read_notifications(gathering.scope, &candidates)
            .await
            .map_err(|_| Resolution::unavailable())?;
        let space_paths = self.space_paths(&page, &candidates, &current).await?;
        let readable = readable(page, &candidates, &current)?;
        let readable = self.unmailed(gathering, readable).await?;
        let events = BTreeSet::from_iter(readable.iter().map(|(update, _)| update.row.event_id));
        let events = Vec::from_iter(events);
        let kept = directory
            .moment_facts(gathering.scope, &events)
            .await
            .map_err(|_| Resolution::unavailable())?;
        let records: Vec<_> = readable
            .iter()
            .filter_map(|(update, _)| update.row.record_id)
            .collect();
        let named = directory
            .read_digest_tasks(gathering.scope, &records)
            .await
            .map_err(|_| Resolution::unavailable())?;
        self.gather_readable(
            gathering,
            readable,
            &PageFacts {
                space_paths: &space_paths,
                kept: &kept,
                named: &named,
            },
        );
        Ok(())
    }

    fn gather_readable(
        &self,
        gathering: &mut Gathering<'_>,
        readable: Vec<(StoredUpdate, &NotificationFacts)>,
        page: &PageFacts<'_>,
    ) {
        let limit = gathering.context.quote.text;
        for (update, facts) in readable {
            let task = update.row.record_id.and_then(|id| page.named.get(&id));
            if listed_as_waiting(&update, task) {
                continue;
            }
            let kept = page.kept.get(&update.row.event_id);
            let context = RenderContext {
                cut_title: None,
                comment: digest_comment(facts, limit),
                decision: facts.decision.clone(),
                goal: facts.goal.clone(),
                space_paths: row_paths(page.space_paths, &update, facts),
                names: with_moment_facts(&update.row.type_key, facts.names.clone(), kept),
                proposal: digest_proposal(facts.proposal.as_ref(), limit),
                task_names: TaskNames::Titles(task.map(|task| task.title.clone())),
                agent_person: facts.agent_person(Some(gathering.person)),
                ..gathering.context.clone()
            };
            if let Some((fields, text)) = self.digest_text(&update, facts, &context) {
                let title = task.map(|task| task.title.as_str());
                gathering.list_update(&update, (&fields, title), &context, text);
            }
        }
    }

    fn digest_text(
        &self,
        update: &StoredUpdate,
        facts: &NotificationFacts,
        context: &RenderContext,
    ) -> Option<(Fields, RenderedText)> {
        let fields = serde_json::from_value::<Fields>(update.row.fields.clone()).ok()?;
        let row = (&*update.row.type_key, update.row.record_id);
        let fields = readable_fields(row, fields, &facts.names);
        let ctx = RenderContext {
            recipient_person_id: update.row.person_id,
            ..context.clone()
        };
        let text = self.registry.render(&update.row.type_key, &fields, &ctx)?;
        Some((fields, text))
    }

    async fn space_paths(
        &self,
        page: &[StoredUpdate],
        candidates: &[NotificationCandidate],
        current: &HashMap<Uuid, CurrentNotification>,
    ) -> Result<BTreeMap<Uuid, String>, Resolution> {
        let spaces: BTreeSet<_> = page
            .iter()
            .zip(candidates)
            .filter_map(|(update, candidate)| match current.get(&candidate.id)? {
                CurrentNotification::Ready(facts) => linkable_space(update, facts),
                _ => None,
            })
            .collect();
        self.settings
            .directory
            .space_paths(&spaces.into_iter().collect::<Vec<_>>())
            .await
            .map_err(|_| Resolution::unavailable())
    }

    fn digest_candidate(
        &self,
        update: &StoredUpdate,
    ) -> Option<Result<NotificationCandidate, Resolution>> {
        if !self.eligible_inbox(update) {
            return None;
        }
        let row = &update.row;
        let refs = serde_json::from_value(row.object_refs.clone()).map_err(|_| unrenderable());
        Some(refs.map(|refs| NotificationCandidate {
            id: row.id,
            source: NotificationSource::Event {
                id: row.event_id,
                kind: None,
                schema_version: None,
            },
            type_key: row.type_key.clone(),
            kind: NotificationReadKind::DigestUpdate,
            refs,
            space_id: row.space_id,
            agent_id: row.agent_id,
        }))
    }

    fn eligible_inbox(&self, update: &StoredUpdate) -> bool {
        !matches!(
            update.row.type_key.as_str(),
            ANSWER_NOT_SENT_KEY | SPACES_FORMER_OWNER_RETURNED
        ) && self
            .registry
            .get(&update.row.type_key)
            .is_some_and(|notice| {
                notice
                    .surface
                    .is_none_or(|feature| (self.settings.released)(feature))
            })
    }
}

struct PageFacts<'a> {
    space_paths: &'a BTreeMap<Uuid, String>,
    kept: &'a HashMap<Uuid, BTreeMap<Uuid, MessageValue>>,
    named: &'a HashMap<Uuid, InboxTask>,
}

/// One digest's unread updates, as its pages are read.
struct Gathering<'a> {
    database: &'a Database,
    scope: &'a NotificationReader,
    context: &'a RenderContext,
    person: Uuid,
    /// The updates listed before the rest are only counted.
    lines: usize,
    updates: DigestUpdates,
    /// Whether an unread update is left out of the count: mailed on its own, or erased.
    left_out: bool,
    erased: Vec<DigestUpdateLine>,
    additions: Option<Additions>,
}

/// The line that names every space the reader was added to.
struct Additions {
    line: usize,
    spaces: Vec<(Uuid, MessageValue)>,
    /// Who added them, where one person added them to all.
    actor: Option<(Uuid, MessageValue)>,
}

impl Additions {
    fn sentence(&self, tenant: Option<Uuid>, context: &RenderContext) -> RenderedText {
        let spaces = self.spaces.iter().map(|(_, name)| name.clone()).collect();
        let by = self.actor.as_ref().map(|(_, name)| name.clone());
        let org = tenant.and_then(|tenant| {
            let label = open_label(context.name_value(Some(tenant))?);
            context.namespace_page(tenant, label)
        });
        let action = Action::button(org.or_else(|| context.home_link()));
        RenderedText::sentence(added_to(spaces, by), action)
    }
}

impl Gathering<'_> {
    fn list_update(
        &mut self,
        update: &StoredUpdate,
        (fields, task_title): (&Fields, Option<&str>),
        context: &RenderContext,
        text: RenderedText,
    ) {
        let occurred_at = update.row.occurred_at.to_utc();
        if is_erased(fields) {
            self.left_out = true;
            return self.erased.push(DigestUpdateLine { text, occurred_at });
        }
        self.count_kind(
            &UpdateEntry {
                update,
                fields,
                task_title,
                text: &text,
            },
            context,
        );
        let added = update.row.type_key == SPACES_ADDED;
        let Some((space, actor)) = added.then(|| addition(fields, context)).flatten() else {
            return self.list(text, occurred_at);
        };
        let Some(additions) = &mut self.additions else {
            let line = self.updates.lines.len();
            if line < self.lines {
                self.additions = Some(Additions {
                    line,
                    spaces: vec![space],
                    actor,
                });
            }
            return self.list(text, occurred_at);
        };
        self.updates.total += 1;
        self.updates.listed += 1;
        // Added again after leaving within one digest, a space is still named once.
        if additions.spaces.iter().all(|(id, _)| *id != space.0) {
            additions.spaces.push(space);
        }
        let actor = actor.map(|(id, _)| id);
        let one_actor = additions.actor.is_some();
        additions.actor = additions.actor.take().filter(|one| Some(one.0) == actor);
        let several = additions.spaces.len() > 1;
        if (several || one_actor != additions.actor.is_some())
            && let Some(line) = self.updates.lines.get_mut(additions.line)
        {
            let mut text = additions.sentence(update.row.tenant_id, context);
            // A line about one space still opens that space.
            if !several {
                text.action = line.text.action.take();
            }
            line.text = text;
        }
    }

    fn count_kind(&mut self, entry: &UpdateEntry<'_>, context: &RenderContext) {
        let row = &entry.update.row;
        if delivered_result(&row.type_key, &row.fields) {
            self.updates.results += 1;
            if let Some(id) = row.record_id {
                *self.updates.counted_results.entry(id).or_default() += 1;
            }
            if self.updates.result_rows.len() < self.lines
                && let Some(title) = entry.task_title.filter(|title| !title.trim().is_empty())
            {
                let maker = result_agent(entry.fields).map(|id| {
                    message!(
                        messages,
                        "notifications-digest-result-maker",
                        agent = context.agent_name(id)
                    )
                });
                let url = entry
                    .text
                    .action
                    .as_ref()
                    .and_then(|action| action.link.as_ref())
                    .map(|link| link.url.clone());
                self.updates.result_rows.push(DigestResult {
                    name: message!(
                        messages,
                        "notifications-digest-result-name",
                        title = MessageValue::Text(large_words(title, context.quote.line))
                    ),
                    maker,
                    url,
                });
            }
        } else if failed_task(&row.type_key, &row.fields) {
            self.updates.failed_tasks += 1;
            if let Some(id) = row.record_id {
                *self.updates.counted_failed.entry(id).or_default() += 1;
            }
        } else if row.kind.as_deref() == Some(UpdateKind::Goal.key()) {
            self.updates.goal_events += 1;
            if row
                .record_id
                .is_none_or(|id| self.updates.goal_ids.insert(id))
            {
                self.updates.changed_goals += 1;
            }
        }
    }

    /// Says an erased notice beside other news, in the room the counted ones leave.
    fn list_erased(&mut self) {
        if self.updates.total > 0 {
            let room = self.lines.saturating_sub(self.updates.lines.len());
            self.updates.lines.extend(self.erased.drain(..).take(room));
        }
    }

    fn list(&mut self, text: RenderedText, occurred_at: DateTime<Utc>) {
        self.updates.total += 1;
        if self.updates.lines.len() < self.lines {
            self.updates.listed += 1;
            self.updates
                .lines
                .push(DigestUpdateLine { text, occurred_at });
        }
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Cadence {
    Daily,
    Weekly,
}

impl Cadence {
    fn from_source(key: &str) -> Result<Self, Resolution> {
        match key.split(':').nth(3) {
            Some("daily") => Ok(Self::Daily),
            Some("weekly") => Ok(Self::Weekly),
            _ => Err(unrenderable()),
        }
    }

    fn quiet_line(self) -> Message {
        match self {
            Self::Daily => message!(messages, "notifications-digest-quiet-daily"),
            Self::Weekly => message!(messages, "notifications-digest-quiet-weekly"),
        }
    }

    fn schedule(self, setting: &digest_setting::Model, ask: &DigestAsk) -> Option<Message> {
        let hour = u32::try_from(setting.hour).ok()?;
        // A fixed day in no zone words the chosen hour, which a daylight-saving gap can't move.
        let at = NaiveDate::default().and_hms_opt(hour, 0, 0)?.and_utc();
        let time = MessageValue::Time {
            at,
            zone: None,
            style: TimeStyle::Time,
        };
        let zone = time_in(ask.window.end, &ask.zone, TimeStyle::Zone);
        Some(match (self, hour < 12, setting.skip_quiet) {
            (Self::Daily, true, true) => message!(
                messages,
                "notifications-digest-daily-morning-news",
                time = time,
                zone = zone,
            ),
            (Self::Daily, true, false) => message!(
                messages,
                "notifications-digest-daily-morning",
                time = time,
                zone = zone,
            ),
            (Self::Daily, false, true) => message!(
                messages,
                "notifications-digest-daily-news",
                time = time,
                zone = zone,
            ),
            (Self::Daily, false, false) => message!(
                messages,
                "notifications-digest-daily",
                time = time,
                zone = zone
            ),
            (Self::Weekly, _, true) => message!(
                messages,
                "notifications-digest-weekly-news",
                time = time,
                zone = zone,
            ),
            (Self::Weekly, _, false) => message!(
                messages,
                "notifications-digest-weekly",
                time = time,
                zone = zone
            ),
        })
    }
}

/// What a digest's words depend on besides its contents.
struct Digest {
    tenant: Uuid,
    namespace: MessageValue,
    personal: bool,
    cadence: Cadence,
    date: MessageValue,
    from_date: MessageValue,
    week_end: MessageValue,
    same_day: bool,
    /// The waiting requests listed on the daily email before linking the rest.
    daily_requests: usize,
}

#[derive(Clone, Copy)]
struct DigestCounts {
    results: u64,
    failed_tasks: u64,
    changed_goals: u64,
    other_updates: u64,
}

impl DigestCounts {
    fn from(updates: &DigestUpdates, contributions: &DigestContributions) -> Self {
        let goal_changes: u64 = contributions
            .goals
            .iter()
            .map(|space| (space.goals.len() + space.more_count) as u64)
            .sum();
        let outside_done: u64 = contributions
            .goals
            .iter()
            .map(|space| u64::try_from(space.done.max(0)).unwrap_or(0))
            .sum();
        let outside_failed: u64 = contributions
            .goals
            .iter()
            .map(|space| u64::try_from(space.failed.max(0)).unwrap_or(0))
            .sum();
        let outside_uncounted: u64 = contributions
            .goals
            .iter()
            .filter(|space| space.outside.is_some() && space.done <= 0 && space.failed <= 0)
            .count() as u64;
        let goal_events = updates.goal_events.max(updates.changed_goals);
        let counted = updates
            .results
            .saturating_add(updates.failed_tasks)
            .saturating_add(goal_events);
        Self {
            results: updates.results.saturating_add(outside_done),
            failed_tasks: updates.failed_tasks.saturating_add(outside_failed),
            changed_goals: updates.changed_goals.max(goal_changes),
            other_updates: updates
                .total
                .saturating_sub(counted)
                .saturating_add(outside_uncounted),
        }
    }
}

struct RankedGoal<'a> {
    goal: &'a DigestGoal,
    goals_url: Option<&'a Url>,
    order: usize,
}

struct UpdateEntry<'a> {
    update: &'a StoredUpdate,
    fields: &'a Fields,
    task_title: Option<&'a str>,
    text: &'a RenderedText,
}

impl Digest {
    fn content(
        &self,
        context: &RenderContext,
        (updates, contributions): (&DigestUpdates, &DigestContributions),
        schedule: Message,
        quiet: bool,
    ) -> Content {
        let has_goals = contributions
            .goals
            .iter()
            .any(|space| !space.goals.is_empty());
        let (subject, preheader, body) = if quiet {
            self.quiet_content(context, schedule)
        } else if self.cadence == Cadence::Weekly && has_goals {
            self.weekly_content(context, updates, contributions, schedule)
        } else if !contributions.requests.is_empty() {
            let counts = DigestCounts::from(updates, contributions);
            self.daily_waiting_content(context, &contributions.requests, counts, schedule)
        } else {
            self.daily_clear_content(context, updates, contributions, schedule)
        };
        let text = RenderedText {
            subject,
            preheader: Some(preheader),
            lines: Vec::new(),
            action: None,
        };
        Content {
            digest: Some(body),
            ..Content::from(text)
        }
    }

    fn kicker(&self) -> Message {
        if self.personal {
            message!(messages, "notifications-digest-for-you")
        } else {
            message!(
                messages,
                "notifications-card-org",
                org = self.namespace.clone()
            )
        }
    }

    fn daily_meta(&self) -> Message {
        message!(
            messages,
            "notifications-card-time",
            time = self.date.clone()
        )
    }

    fn weekly_meta(&self) -> Message {
        if self.same_day {
            message!(
                messages,
                "notifications-digest-weekly-day",
                date = self.week_end.clone()
            )
        } else {
            message!(
                messages,
                "notifications-digest-weekly-range",
                from = self.from_date.clone(),
                to = self.week_end.clone()
            )
        }
    }

    fn quiet_content(
        &self,
        context: &RenderContext,
        schedule: Message,
    ) -> (Message, Message, DigestBody) {
        let quiet = self.cadence.quiet_line();
        let button = self.quiet_button(context);
        let body = DigestBody {
            kicker: self.kicker(),
            meta: self.daily_meta(),
            heading: Heading::Words(quiet.clone()),
            button,
            primary: Vec::new(),
            more_link: None,
            counts: Vec::new(),
            note: None,
            sections: Vec::new(),
            schedule,
            preheader_chars: context.quote.line,
            waiting_subject: None,
        };
        (self.subject_nothing(), quiet, body)
    }

    fn daily_waiting_content(
        &self,
        context: &RenderContext,
        requests: &[DigestRequest],
        counts: DigestCounts,
        schedule: Message,
    ) -> (Message, Message, DigestBody) {
        let inbox = self.waiting_url(context);
        let primary: Vec<_> = requests
            .iter()
            .take(self.daily_requests)
            .map(|request| waiting_row(request, inbox.as_ref()))
            .collect();
        let remaining = requests.len().saturating_sub(self.daily_requests);
        let more_link = (remaining > 0).then_some(remaining).and_then(|count| {
            Some(Link {
                label: message!(
                    messages,
                    "notifications-digest-more-updates",
                    count = count_value(count as u64)
                ),
                url: inbox.clone()?,
            })
        });
        let waiting = requests.len() as u64;
        let waiting_count = count_value(waiting);
        let first = requests.first();
        let (subject, waiting_subject) =
            self.waiting_subjects(waiting, waiting_count.clone(), first);
        let preheader = first.map_or_else(|| self.cadence.quiet_line(), request_preheader);
        let button = inbox.map(|url| {
            Button::builder()
                .label(message!(messages, "notifications-digest-answer-now"))
                .url(url)
                .build()
        });
        let filter = CountFilter {
            shown_results: 0,
            omit: None,
        };
        let body = DigestBody {
            kicker: self.kicker(),
            meta: self.daily_meta(),
            heading: Heading::Count {
                count: waiting_count.clone(),
                words: message!(
                    messages,
                    "notifications-digest-waiting-words",
                    count = waiting_count
                ),
            },
            button,
            primary,
            more_link,
            counts: self.count_links(context, counts, filter),
            note: None,
            sections: Vec::new(),
            schedule,
            preheader_chars: context.quote.line,
            waiting_subject,
        };
        (subject, preheader, body)
    }

    fn waiting_subjects(
        &self,
        waiting: u64,
        waiting_count: MessageValue,
        first: Option<&DigestRequest>,
    ) -> (Message, Option<WaitingSubject>) {
        let Some(first) = first else {
            return (self.subject_waiting(waiting, None), None);
        };
        if let Some(excerpt) = first.subject_question.clone() {
            return (self.subject_waiting(waiting, Some(excerpt)), None);
        }
        let title = request_title(first);
        let subject = self.subject_waiting(waiting, Some(title.clone()));
        let waiting_subject = Some(WaitingSubject {
            personal: self.personal,
            org: self.namespace.clone(),
            waiting: waiting_count,
            first: title,
        });
        (subject, waiting_subject)
    }

    fn daily_clear_content(
        &self,
        context: &RenderContext,
        updates: &DigestUpdates,
        contributions: &DigestContributions,
        schedule: Message,
    ) -> (Message, Message, DigestBody) {
        let counts = DigestCounts::from(updates, contributions);
        let primary = clear_primary(counts, updates);
        let (kind, subject, heading) = self.clear_heading(counts);
        let filter = CountFilter {
            shown_results: primary.len() as u64,
            omit: primary.is_empty().then_some(kind),
        };
        let sections = if primary.is_empty() {
            clear_sections(
                updates,
                contributions,
                self.all_updates(context).map(|link| link.url),
            )
        } else {
            Vec::new()
        };
        let preheader = clear_preheader(&primary, updates, contributions)
            .unwrap_or_else(|| self.cadence.quiet_line());
        let button_count = match &heading {
            Heading::Count { count, .. } => count.clone(),
            Heading::Words(_) => count_value(1),
        };
        let button = self.all_updates(context).map(|link| {
            Button::builder()
                .label(message!(
                    messages,
                    "notifications-digest-see-them",
                    count = button_count
                ))
                .url(link.url)
                .build()
        });
        let body = DigestBody {
            kicker: self.kicker(),
            meta: self.daily_meta(),
            heading,
            button,
            primary,
            more_link: None,
            counts: self.count_links(context, counts, filter),
            note: Some(message!(messages, "notifications-digest-nothing-waiting")),
            sections,
            schedule,
            preheader_chars: context.quote.line,
            waiting_subject: None,
        };
        (subject, preheader, body)
    }

    fn weekly_content(
        &self,
        context: &RenderContext,
        updates: &DigestUpdates,
        contributions: &DigestContributions,
        schedule: Message,
    ) -> (Message, Message, DigestBody) {
        let mut ranked = ranked_goals(contributions);
        ranked.sort_by_key(|entry| {
            (
                goal_health_rank(entry.goal.state.as_deref(), entry.goal.health.as_deref()),
                entry.order,
            )
        });
        let health = weekly_health_totals(contributions, &ranked);
        let (subject, heading) = self.weekly_heading(health);
        let button = self.weekly_button(context, &ranked, health.off_track);
        let mut primary: Vec<_> = ranked.iter().map(|entry| goal_row(entry.goal)).collect();
        primary.extend(
            contributions
                .goals
                .iter()
                .filter_map(|space| space.more.as_ref())
                .map(contribution_row),
        );
        let inbox = self.waiting_url(context);
        // Weekly counts cover only Inbox news; outside-goal work prints per space below.
        let inbox_counts = DigestCounts {
            results: updates.results,
            failed_tasks: updates.failed_tasks,
            changed_goals: 0,
            other_updates: 0,
        };
        let filter = CountFilter {
            shown_results: 0,
            omit: Some(ClearKind::Goals),
        };
        let weekly_links = self.count_links(context, inbox_counts, filter);
        let sections = weekly_sections(contributions, inbox, self.daily_requests, weekly_links);
        let preheader = ranked
            .first()
            .map(|entry| entry.goal.name.clone())
            .unwrap_or_else(|| self.cadence.quiet_line());
        let body = DigestBody {
            kicker: self.kicker(),
            meta: self.weekly_meta(),
            heading,
            button,
            primary,
            more_link: None,
            counts: Vec::new(),
            note: None,
            sections,
            schedule,
            preheader_chars: context.quote.line,
            waiting_subject: None,
        };
        (subject, preheader, body)
    }

    fn weekly_heading(&self, health: GoalHealthCounts) -> (Message, Heading) {
        if health.off_track > 0 {
            let off = count_value(health.off_track);
            let subject = self.weekly_off_track_subject(off.clone(), health.on_track);
            let heading = Heading::Count {
                count: off.clone(),
                words: message!(messages, "notifications-digest-off-track", count = off),
            };
            return (subject, heading);
        }
        if health.at_risk > 0 {
            let risk = count_value(health.at_risk);
            let subject = self.weekly_at_risk_subject(risk.clone(), health.on_track);
            let heading = Heading::Count {
                count: risk.clone(),
                words: message!(messages, "notifications-digest-at-risk", count = risk),
            };
            return (subject, heading);
        }
        let count = count_value(health.total);
        if health.total > 0 && health.on_track == health.total {
            let subject = self.weekly_count_subject(true, count.clone());
            let heading = Heading::Count {
                count: count.clone(),
                words: message!(messages, "notifications-digest-on-track", count = count),
            };
            return (subject, heading);
        }
        let subject = self.weekly_count_subject(false, count.clone());
        let heading = Heading::Count {
            count: count.clone(),
            words: message!(
                messages,
                "notifications-digest-changed-goals",
                count = count
            ),
        };
        (subject, heading)
    }

    fn weekly_off_track_subject(&self, off: MessageValue, on_track: u64) -> Message {
        let org = self.namespace.clone();
        match (self.personal, on_track > 0) {
            (false, true) => message!(
                messages,
                "notifications-digest-weekly-off-and-on-subject",
                org = org,
                off = off,
                on = count_value(on_track)
            ),
            (false, false) => message!(
                messages,
                "notifications-digest-weekly-off-track-subject",
                org = org,
                off = off
            ),
            (true, true) => message!(
                messages,
                "notifications-digest-weekly-off-and-on-subject-personal",
                off = off,
                on = count_value(on_track)
            ),
            (true, false) => message!(
                messages,
                "notifications-digest-weekly-off-track-subject-personal",
                off = off
            ),
        }
    }

    fn weekly_at_risk_subject(&self, risk: MessageValue, on_track: u64) -> Message {
        let org = self.namespace.clone();
        match (self.personal, on_track > 0) {
            (false, true) => message!(
                messages,
                "notifications-digest-weekly-at-risk-and-on-subject",
                org = org,
                risk = risk,
                on = count_value(on_track)
            ),
            (false, false) => message!(
                messages,
                "notifications-digest-weekly-at-risk-subject",
                org = org,
                risk = risk
            ),
            (true, true) => message!(
                messages,
                "notifications-digest-weekly-at-risk-and-on-subject-personal",
                risk = risk,
                on = count_value(on_track)
            ),
            (true, false) => message!(
                messages,
                "notifications-digest-weekly-at-risk-subject-personal",
                risk = risk
            ),
        }
    }

    fn weekly_count_subject(&self, on_track: bool, count: MessageValue) -> Message {
        let org = self.namespace.clone();
        match (on_track, self.personal) {
            (true, false) => message!(
                messages,
                "notifications-digest-weekly-on-track-subject",
                org = org,
                count = count
            ),
            (true, true) => message!(
                messages,
                "notifications-digest-weekly-on-track-subject-personal",
                count = count
            ),
            (false, false) => message!(
                messages,
                "notifications-digest-weekly-changed-subject",
                org = org,
                count = count
            ),
            (false, true) => message!(
                messages,
                "notifications-digest-weekly-changed-subject-personal",
                count = count
            ),
        }
    }

    fn weekly_button(
        &self,
        context: &RenderContext,
        ranked: &[RankedGoal<'_>],
        off_track: u64,
    ) -> Option<Button> {
        let local = |url: Option<&Url>| {
            let url = url?;
            context
                .web_base
                .as_ref()
                .is_some_and(|base| is_local_target(url, base))
                .then(|| url.clone())
        };
        let all = || self.all_updates(context).map(|link| link.url);
        let (label, url) = if off_track > 0 {
            let first = ranked.iter().find(|entry| {
                !is_finished(entry.goal.state.as_deref())
                    && entry.goal.health.as_deref() == Some("off_track")
            });
            let url = first
                .and_then(|entry| local(entry.goal.url.as_ref()).or_else(|| local(entry.goals_url)))
                .or_else(all);
            (message!(messages, "notifications-digest-see-wrong"), url)
        } else {
            let unique_space = ranked
                .iter()
                .map(|entry| entry.goals_url)
                .collect::<Vec<_>>();
            let one_url = unique_space
                .first()
                .copied()
                .filter(|first| first.is_some() && unique_space.iter().all(|other| other == first))
                .flatten();
            let url = local(one_url).or_else(all);
            (message!(messages, "notifications-digest-see-goals"), url)
        };
        url.map(|url| Button::builder().label(label).url(url).build())
    }

    fn clear_heading(&self, counts: DigestCounts) -> (ClearKind, Message, Heading) {
        let (kind, raw) = if counts.results > 0 {
            (ClearKind::Results, counts.results)
        } else if counts.failed_tasks > 0 {
            (ClearKind::Failed, counts.failed_tasks)
        } else if counts.changed_goals > 0 {
            (ClearKind::Goals, counts.changed_goals)
        } else {
            (ClearKind::Updates, counts.other_updates.max(1))
        };
        let count = count_value(raw);
        let subject = self.clear_subject(kind, count.clone());
        let words = clear_words(kind, count.clone());
        (kind, subject, Heading::Count { count, words })
    }

    fn clear_subject(&self, kind: ClearKind, count: MessageValue) -> Message {
        let (org, date) = (self.namespace.clone(), self.date.clone());
        match (kind, self.personal) {
            (ClearKind::Results, true) => message!(
                messages,
                "notifications-digest-clear-subject-results-personal",
                count = count,
                date = date
            ),
            (ClearKind::Results, false) => message!(
                messages,
                "notifications-digest-clear-subject-results",
                org = org,
                count = count,
                date = date
            ),
            (ClearKind::Failed, true) => message!(
                messages,
                "notifications-digest-clear-subject-failed-personal",
                count = count,
                date = date
            ),
            (ClearKind::Failed, false) => message!(
                messages,
                "notifications-digest-clear-subject-failed",
                org = org,
                count = count,
                date = date
            ),
            (ClearKind::Goals, true) => message!(
                messages,
                "notifications-digest-clear-subject-goals-personal",
                count = count,
                date = date
            ),
            (ClearKind::Goals, false) => message!(
                messages,
                "notifications-digest-clear-subject-goals",
                org = org,
                count = count,
                date = date
            ),
            (ClearKind::Updates, true) => message!(
                messages,
                "notifications-digest-updates-personal",
                count = count,
                date = date
            ),
            (ClearKind::Updates, false) => message!(
                messages,
                "notifications-digest-updates",
                org = org,
                count = count,
                date = date
            ),
        }
    }

    fn count_links(
        &self,
        context: &RenderContext,
        counts: DigestCounts,
        filter: CountFilter,
    ) -> Vec<Link> {
        let mut links = Vec::new();
        let remaining_results = counts.results.saturating_sub(filter.shown_results);
        if filter.omit != Some(ClearKind::Results) && remaining_results > 0 {
            let count = count_value(remaining_results);
            let label = message!(
                messages,
                "notifications-digest-count-results",
                count = count
            );
            links.extend(self.kind_link(context, "results_and_tasks", label));
        }
        if filter.omit != Some(ClearKind::Failed) && counts.failed_tasks > 0 {
            let count = count_value(counts.failed_tasks);
            let label = message!(messages, "notifications-digest-count-failed", count = count);
            links.extend(self.kind_link(context, "results_and_tasks", label));
        }
        if filter.omit != Some(ClearKind::Goals) && counts.changed_goals > 0 {
            let count = count_value(counts.changed_goals);
            let label = message!(messages, "notifications-digest-count-goals", count = count);
            links.extend(self.kind_link(context, "goals", label));
        }
        links
    }

    fn kind_link(&self, context: &RenderContext, kind: &str, label: Message) -> Option<Link> {
        self.kind_url(context, kind).map(|url| Link { label, url })
    }

    fn subject_nothing(&self) -> Message {
        let (org, date) = (self.namespace.clone(), self.date.clone());
        if self.personal {
            message!(
                messages,
                "notifications-digest-nothing-personal",
                date = date
            )
        } else {
            message!(
                messages,
                "notifications-digest-nothing",
                org = org,
                date = date
            )
        }
    }

    fn subject_waiting(&self, waiting: u64, first: Option<Message>) -> Message {
        let waiting_count = count_value(waiting);
        match (self.personal, first) {
            (false, Some(first)) => message!(
                messages,
                "notifications-digest-waiting-first",
                org = self.namespace.clone(),
                waiting = waiting_count,
                first = MessageValue::Message(first)
            ),
            (true, Some(first)) => message!(
                messages,
                "notifications-digest-waiting-first-personal",
                waiting = waiting_count,
                first = MessageValue::Message(first)
            ),
            (false, None) => message!(
                messages,
                "notifications-digest-waiting",
                org = self.namespace.clone(),
                waiting = waiting_count,
                date = self.date.clone()
            ),
            (true, None) => message!(
                messages,
                "notifications-digest-waiting-personal",
                waiting = waiting_count,
                date = self.date.clone()
            ),
        }
    }

    fn waiting_url(&self, context: &RenderContext) -> Option<Url> {
        let open = message!(messages, "notifications-open-your-inbox");
        context
            .namespace_link(self.tenant, WAITING_PATH, open)
            .map(|link| link.url)
    }

    /// The Inbox's All view; its default view shows only what waits on the reader.
    fn all_updates(&self, context: &RenderContext) -> Option<Link> {
        let open = message!(messages, "notifications-open-your-inbox");
        let mut link = context.namespace_link(self.tenant, WAITING_PATH, open)?;
        link.url.query_pairs_mut().append_pair("view", "all");
        Some(link)
    }

    fn kind_url(&self, context: &RenderContext, kind: &str) -> Option<Url> {
        let mut link = self.all_updates(context)?;
        link.url.query_pairs_mut().append_pair("kind", kind);
        Some(link.url)
    }

    fn quiet_button(&self, context: &RenderContext) -> Option<Button> {
        let link = if self.personal {
            context
                .namespace_link(self.tenant, "/", context.start_label())
                .or_else(|| context.home_link())
        } else {
            context.namespace_page(self.tenant, open_label(self.namespace.clone()))
        }?;
        Some(Button::builder().label(link.label).url(link.url).build())
    }
}

#[derive(Clone, Copy)]
struct GoalHealthCounts {
    off_track: u64,
    at_risk: u64,
    on_track: u64,
    total: u64,
}

fn weekly_health_totals(
    contributions: &DigestContributions,
    ranked: &[RankedGoal<'_>],
) -> GoalHealthCounts {
    let total_goals: usize = contributions.goals.iter().map(|s| s.total_goals).sum();
    if total_goals > 0 {
        let off: usize = contributions.goals.iter().map(|s| s.off_track_count).sum();
        let risk: usize = contributions.goals.iter().map(|s| s.at_risk_count).sum();
        let on: usize = contributions.goals.iter().map(|s| s.on_track_count).sum();
        return GoalHealthCounts {
            off_track: off as u64,
            at_risk: risk as u64,
            on_track: on as u64,
            total: total_goals as u64,
        };
    }
    let count_health = |target: &str| {
        ranked
            .iter()
            .filter(|e| {
                !is_finished(e.goal.state.as_deref()) && e.goal.health.as_deref() == Some(target)
            })
            .count() as u64
    };
    GoalHealthCounts {
        off_track: count_health("off_track"),
        at_risk: count_health("at_risk"),
        on_track: count_health("on_track"),
        total: ranked.len() as u64,
    }
}

fn ranked_goals(contributions: &DigestContributions) -> Vec<RankedGoal<'_>> {
    let mut order = 0;
    let mut ranked = Vec::new();
    for space in &contributions.goals {
        for goal in &space.goals {
            ranked.push(RankedGoal {
                goal,
                goals_url: space.goals_url.as_ref(),
                order,
            });
            order += 1;
        }
    }
    ranked
}

fn is_finished(state: Option<&str>) -> bool {
    matches!(state, Some("achieved" | "dropped"))
}

fn goal_health_rank(state: Option<&str>, health: Option<&str>) -> i32 {
    if state == Some("proposed") {
        return 5;
    }
    if is_finished(state) {
        return 6;
    }
    match health {
        Some("off_track") => 0,
        Some("blocked_goal") => 1,
        Some("at_risk") => 2,
        Some("update_missing") => 3,
        Some("proposed") => 5,
        _ => 4,
    }
}

fn clear_primary(counts: DigestCounts, updates: &DigestUpdates) -> Vec<DigestRow> {
    if counts.results == 0 {
        return Vec::new();
    }
    updates
        .result_rows
        .iter()
        .map(|row| DigestRow {
            title: row.name.clone(),
            subtitle: row.maker.clone(),
            status_lead: None,
            status_danger: false,
            checks: None,
            is_goal: false,
            details: Vec::new(),
            url: row.url.clone(),
        })
        .collect()
}

fn is_quiet(updates: &DigestUpdates, contributions: &DigestContributions) -> bool {
    contributions.requests.is_empty()
        && updates.total == 0
        && contributions
            .goals
            .iter()
            .all(|space| space.goals.is_empty() && space.outside.is_none())
}

#[derive(Clone, Copy)]
struct CountFilter {
    shown_results: u64,
    omit: Option<ClearKind>,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum ClearKind {
    Failed,
    Goals,
    Results,
    Updates,
}

fn clear_words(kind: ClearKind, count: MessageValue) -> Message {
    match kind {
        ClearKind::Results => {
            message!(
                messages,
                "notifications-digest-clear-results",
                count = count
            )
        }
        ClearKind::Failed => message!(messages, "notifications-digest-clear-failed", count = count),
        ClearKind::Goals => message!(messages, "notifications-digest-clear-goals", count = count),
        ClearKind::Updates => {
            message!(
                messages,
                "notifications-digest-clear-updates",
                count = count
            )
        }
    }
}

fn request_preheader(request: &DigestRequest) -> Message {
    request
        .text
        .preheader
        .clone()
        .unwrap_or_else(|| request_title(request))
}

fn request_title(request: &DigestRequest) -> Message {
    request
        .question
        .clone()
        .unwrap_or_else(|| request.text.subject.clone())
}

fn waiting_row(request: &DigestRequest, inbox: Option<&Url>) -> DigestRow {
    let url = request
        .text
        .action
        .as_ref()
        .and_then(|action| action.link.as_ref())
        .map(|link| link.url.clone())
        .or_else(|| inbox.cloned());
    DigestRow {
        title: request_title(request),
        subtitle: request
            .asker
            .clone()
            .or_else(|| request.text.lines.first().cloned()),
        status_lead: None,
        status_danger: false,
        checks: None,
        is_goal: false,
        details: Vec::new(),
        url,
    }
}

fn goal_row(goal: &DigestGoal) -> DigestRow {
    let checks = match (goal.checks_passed, goal.checks_total) {
        (Some(passed), Some(total)) if total > 0 => {
            Some(Checks::builder().passed(passed).total(total).build())
        }
        _ => None,
    };
    DigestRow {
        title: goal.name.clone(),
        subtitle: goal.note.clone(),
        status_lead: goal.status_lead.clone(),
        status_danger: goal.status_danger,
        checks,
        is_goal: true,
        details: Vec::new(),
        url: goal.url.clone(),
    }
}

fn clear_preheader(
    primary: &[DigestRow],
    updates: &DigestUpdates,
    contributions: &DigestContributions,
) -> Option<Message> {
    primary
        .first()
        .map(|row| row.title.clone())
        .or_else(|| {
            updates.lines.first().map(|line| {
                line.text
                    .preheader
                    .clone()
                    .unwrap_or_else(|| line.text.subject.clone())
            })
        })
        .or_else(|| {
            contributions
                .goals
                .iter()
                .flat_map(|space| &space.goals)
                .next()
                .map(|goal| goal.name.clone())
        })
        .or_else(|| {
            contributions
                .goals
                .iter()
                .find_map(|space| space.outside.as_ref().map(|text| text.subject.clone()))
        })
}

fn clear_sections(
    updates: &DigestUpdates,
    contributions: &DigestContributions,
    all: Option<Url>,
) -> Vec<DigestSection> {
    let mut sections = Vec::new();
    if let Some(section) = updates_section(updates, all) {
        sections.push(section);
    }
    for space in &contributions.goals {
        let rows: Vec<_> = space
            .goals
            .iter()
            .map(goal_row)
            .chain(
                space
                    .more
                    .iter()
                    .chain(space.outside.iter())
                    .map(contribution_row),
            )
            .collect();
        if !rows.is_empty() {
            sections.push(DigestSection {
                heading: (!space.goals.is_empty()).then(|| {
                    message!(
                        messages,
                        "notifications-digest-space-heading",
                        space = MessageValue::Text(space.name.clone())
                    )
                }),
                rows,
                links: Vec::new(),
                ruled: false,
                more_link: None,
            });
        }
    }
    sections
}

fn weekly_sections(
    contributions: &DigestContributions,
    waiting: Option<Url>,
    daily_requests: usize,
    links: Vec<Link>,
) -> Vec<DigestSection> {
    let mut sections = Vec::new();
    if let Some(section) = waiting_section(&contributions.requests, waiting, daily_requests) {
        sections.push(section);
    }
    if !links.is_empty() {
        sections.push(DigestSection {
            heading: None,
            rows: Vec::new(),
            links,
            ruled: false,
            more_link: None,
        });
    }
    let rows: Vec<_> = contributions
        .goals
        .iter()
        .filter_map(|space| space.outside.as_ref())
        .map(contribution_row)
        .collect();
    if !rows.is_empty() {
        sections.push(DigestSection {
            heading: None,
            rows,
            links: Vec::new(),
            ruled: false,
            more_link: None,
        });
    }
    sections
}

fn waiting_section(
    requests: &[DigestRequest],
    inbox: Option<Url>,
    limit: usize,
) -> Option<DigestSection> {
    if requests.is_empty() {
        return None;
    }
    let rows: Vec<_> = requests
        .iter()
        .take(limit)
        .map(|request| waiting_row(request, inbox.as_ref()))
        .collect();
    let remaining = requests.len().saturating_sub(limit);
    let more_link = (remaining > 0).then_some(remaining).and_then(|count| {
        Some(Link {
            label: message!(
                messages,
                "notifications-digest-more-updates",
                count = count_value(count as u64)
            ),
            url: inbox?,
        })
    });
    Some(DigestSection {
        heading: Some(message!(messages, "notifications-digest-waiting-heading")),
        rows,
        links: Vec::new(),
        ruled: true,
        more_link,
    })
}

/// A count a message can pick a plural form by.
fn count_value(count: u64) -> MessageValue {
    MessageValue::Count(i64::try_from(count).unwrap_or(i64::MAX))
}

fn updates_section(updates: &DigestUpdates, inbox: Option<Url>) -> Option<DigestSection> {
    if updates.total == 0 {
        return None;
    }
    let mut rows: Vec<_> = updates
        .lines
        .iter()
        .map(|line| {
            digest_row(
                &line.text,
                line.text.lines.iter().skip(1).cloned().collect(),
            )
        })
        .collect();
    let remaining = updates.total.saturating_sub(updates.listed);
    if remaining > 0 {
        let count = count_value(remaining);
        let more = message!(messages, "notifications-digest-more-updates", count = count);
        rows.push(DigestRow {
            url: inbox,
            ..DigestRow::plain(more)
        });
    }
    Some(DigestSection {
        heading: Some(message!(messages, "notifications-digest-updates-heading")),
        rows,
        links: Vec::new(),
        ruled: false,
        more_link: None,
    })
}

/// The updates the reader may see now, each with its current facts.
fn readable<'a>(
    page: Vec<StoredUpdate>,
    candidates: &[NotificationCandidate],
    current: &'a HashMap<Uuid, CurrentNotification>,
) -> Result<Vec<(StoredUpdate, &'a NotificationFacts)>, Resolution> {
    let mut readable = Vec::new();
    for (update, candidate) in page.into_iter().zip(candidates) {
        match current.get(&candidate.id) {
            Some(CurrentNotification::Denied) => {}
            Some(CurrentNotification::Ready(facts)) => readable.push((update, facts)),
            _ => return Err(Resolution::unavailable()),
        }
    }
    Ok(readable)
}

/// The space a row may link: the read names it only for a reader who may see it now.
fn linkable_space(update: &StoredUpdate, facts: &NotificationFacts) -> Option<Uuid> {
    update.row.space_id.filter(|space| {
        (update.row.type_key != SPACES_REMOVED
            || update.row.kind.as_deref() == Some(UpdateKind::Org.key()))
            && facts.names.contains_key(space)
    })
}

fn row_paths(
    paths: &BTreeMap<Uuid, String>,
    update: &StoredUpdate,
    facts: &NotificationFacts,
) -> BTreeMap<Uuid, String> {
    linkable_space(update, facts)
        .and_then(|space| Some((space, paths.get(&space)?.clone())))
        .into_iter()
        .collect()
}

/// "Waiting on you" already lists a result under review, so it is no news besides.
fn listed_as_waiting(update: &StoredUpdate, task: Option<&InboxTask>) -> bool {
    task.is_some_and(|task| task.result_waits)
        && delivered_result(&update.row.type_key, &update.row.fields)
}

fn digest_comment(facts: &NotificationFacts, limit: usize) -> Option<Box<CommentNoticeFacts>> {
    let mut comment = facts.comment.clone()?;
    comment.quote = comment.quote.map(|quote| format_email_quote(&quote, limit));
    Some(comment)
}

/// A digest quotes why a proposal was declined on one line, cut like its other quotes.
fn digest_proposal(proposal: Option<&ProposalFacts>, limit: usize) -> Option<ProposalFacts> {
    match proposal? {
        ProposalFacts::Declined { why } => {
            email_quote(why, limit).map(|why| ProposalFacts::Declined { why })
        }
        facts @ (ProposalFacts::Approved { .. } | ProposalFacts::TakenBack) => Some(facts.clone()),
    }
}

fn contribution_row(text: &RenderedText) -> DigestRow {
    digest_row(text, text.lines.clone())
}

fn digest_row(text: &RenderedText, details: Vec<Message>) -> DigestRow {
    let url = text
        .action
        .as_ref()
        .and_then(|action| action.link.as_ref())
        .map(|link| link.url.clone());
    DigestRow {
        url,
        details,
        ..DigestRow::plain(text.subject.clone())
    }
}
