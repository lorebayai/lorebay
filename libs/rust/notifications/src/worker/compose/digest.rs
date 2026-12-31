use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::Range;

use chrono::{DateTime, NaiveDate, TimeDelta, Utc};
use lorebay_core::{InboxTask, ProposalFacts};
use lorebay_database::Database;
use lorebay_messages::{Message, TimeStyle, Value as MessageValue, message};
use lorebay_storage::restore_released_at;
use url::Url;
use uuid::Uuid;

use crate::delivery::event_key;
use crate::email::{DigestBody, DigestRow, DigestSection};
use crate::entity::digest_setting;
use crate::entity::notification_delivery::Model;
use crate::repository::digest_setting::DigestSettingRows;
use crate::repository::notification::{DigestPage, NotificationRows, StoredUpdate};
use crate::repository::notification_delivery::DeliveryRows;
use crate::repository::notification_relay_item::RelayItemRows;
use crate::zone::{short_date, time_in};
use crate::{
    ANSWER_NOT_SENT_KEY, Action, CommentNoticeFacts, CurrentNotification, DeliveryWorker,
    DigestAsk, DigestContributions, DigestRequest, DigestUpdateLine, DigestUpdates, Fields, Link,
    NotificationCandidate, NotificationFacts, NotificationReadKind, NotificationReader,
    NotificationSource, RenderContext, RenderedText, SPACES_ADDED, SPACES_FORMER_OWNER_RETURNED,
    SPACES_REMOVED, TaskNames, UpdateKind, added_to, addition, delivered_result, email_quote,
    format_email_quote, is_erased, messages, open_label, readable_fields, with_moment_facts,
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
        let digest = Digest {
            tenant,
            namespace,
            personal: self.is_personal(scope.account_id, tenant).await?,
            cadence: Cadence::from_source(&row.source_key)?,
            date: short_date(ask.window.end, &ask.zone),
            now: self.now(),
            lines: self.settings.emails.digest_lines,
        };
        let setting = DigestSettingRows::new(database.connection())
            .find(scope.account_id)
            .await
            .map_err(|_| Resolution::unavailable())?
            .ok_or_else(Resolution::unavailable)?;
        let waiting = contributions.requests.len();
        let quiet = waiting == 0
            && ask.updates.total == 0
            && contributions
                .goals
                .iter()
                .all(|space| space.goals.is_empty() && space.outside.is_none());
        // News the reader has, or can't have, is never followed by mail that says nothing is new.
        if quiet && (setting.skip_quiet || left_out) {
            return Err(Resolution::Skipped(Reason::QuietDay));
        }
        let schedule = digest
            .cadence
            .schedule(&setting, &ask)
            .ok_or_else(unrenderable)?;
        Ok(digest.content(context, &ask.updates, &contributions, schedule))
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
        let limit = gathering.context.quote.text;
        for (update, facts) in readable {
            let task = update.row.record_id.and_then(|id| named.get(&id));
            if listed_as_waiting(&update, task) {
                continue;
            }
            let kept = kept.get(&update.row.event_id);
            let context = RenderContext {
                cut_title: None,
                comment: digest_comment(facts, limit),
                decision: facts.decision.clone(),
                goal: facts.goal.clone(),
                space_paths: row_paths(&space_paths, &update, facts),
                names: with_moment_facts(&update.row.type_key, facts.names.clone(), kept),
                proposal: digest_proposal(facts.proposal.as_ref(), limit),
                task_names: TaskNames::Titles(task.map(|task| task.title.clone())),
                agent_person: facts.agent_person(Some(gathering.person)),
                ..gathering.context.clone()
            };
            if let Some((fields, text)) = self.digest_text(&update, facts, &context) {
                gathering.list_update(&update, &fields, &context, text);
            }
        }
        Ok(())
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
        fields: &Fields,
        context: &RenderContext,
        text: RenderedText,
    ) {
        let occurred_at = update.row.occurred_at.to_utc();
        if is_erased(fields) {
            self.left_out = true;
            return self.erased.push(DigestUpdateLine { text, occurred_at });
        }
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

#[derive(Clone, Copy)]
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
        Some(match (self, setting.skip_quiet) {
            (Self::Daily, true) => message!(
                messages,
                "notifications-digest-daily-news",
                time = time,
                zone = zone,
            ),
            (Self::Daily, false) => message!(
                messages,
                "notifications-digest-daily",
                time = time,
                zone = zone
            ),
            (Self::Weekly, true) => message!(
                messages,
                "notifications-digest-weekly-news",
                time = time,
                zone = zone,
            ),
            (Self::Weekly, false) => message!(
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
    now: DateTime<Utc>,
    /// The requests listed before the rest are only counted.
    lines: usize,
}

impl Digest {
    fn content(
        &self,
        context: &RenderContext,
        updates: &DigestUpdates,
        contributions: &DigestContributions,
        schedule: Message,
    ) -> Content {
        let requests = &contributions.requests;
        let goals = || contributions.goals.iter().flat_map(|space| &space.goals);
        let open = message!(messages, "notifications-open-your-inbox");
        let waiting = context.namespace_link(self.tenant, WAITING_PATH, open);
        let mut sections = digest_sections(
            contributions,
            (waiting.map(|link| link.url), self.now, self.lines),
            updates,
            self.all_updates(context).map(|link| link.url),
        );
        if sections.is_empty() {
            sections.push(DigestSection {
                heading: None,
                rows: vec![DigestRow::plain(self.cadence.quiet_line())],
            });
        }
        let first = requests
            .first()
            .map(|request| &request.text)
            .or_else(|| updates.lines.first().map(|line| &line.text))
            .or_else(|| goals().next())
            .or_else(|| {
                contributions
                    .goals
                    .iter()
                    .find_map(|space| space.outside.as_ref())
            });
        let outside = contributions
            .goals
            .iter()
            .filter(|space| space.outside.is_some())
            .count();
        let changed = updates
            .total
            .saturating_add((goals().count() + outside) as u64);
        let text = RenderedText {
            subject: self.subject(requests.len(), changed),
            preheader: Some(first.map_or_else(
                || self.cadence.quiet_line(),
                |text| text.preheader.as_ref().unwrap_or(&text.subject).clone(),
            )),
            lines: Vec::new(),
            action: Some(self.button(context, requests.len(), updates.total)),
        };
        Content {
            digest: Some(DigestBody {
                title: self.title(),
                sections,
                schedule,
                preheader_chars: context.quote.line,
            }),
            ..Content::from(text)
        }
    }

    fn title(&self) -> Message {
        let date = self.date.clone();
        if self.personal {
            return message!(messages, "notifications-digest-title-personal", date = date);
        }
        let namespace = self.namespace.clone();
        message!(
            messages,
            "notifications-digest-title",
            namespace = namespace,
            date = date
        )
    }

    fn subject(&self, waiting: usize, updates: u64) -> Message {
        let (org, date) = (self.namespace.clone(), self.date.clone());
        let count = count_value(updates);
        let waiting_count = count_value(waiting as u64);
        match (self.personal, waiting, updates) {
            (false, 0, 0) => message!(
                messages,
                "notifications-digest-nothing",
                org = org,
                date = date
            ),
            (false, 0, _) => message!(
                messages,
                "notifications-digest-updates",
                org = org,
                count = count,
                date = date,
            ),
            (false, _, 0) => message!(
                messages,
                "notifications-digest-waiting",
                org = org,
                waiting = waiting_count,
                date = date,
            ),
            (false, ..) => message!(
                messages,
                "notifications-digest-waiting-updates",
                org = org,
                waiting = waiting_count,
                count = count,
                date = date,
            ),
            (true, 0, 0) => message!(
                messages,
                "notifications-digest-nothing-personal",
                date = date
            ),
            (true, 0, _) => message!(
                messages,
                "notifications-digest-updates-personal",
                count = count,
                date = date,
            ),
            (true, _, 0) => message!(
                messages,
                "notifications-digest-waiting-personal",
                waiting = waiting_count,
                date = date,
            ),
            (true, ..) => message!(
                messages,
                "notifications-digest-waiting-updates-personal",
                waiting = waiting_count,
                count = count,
                date = date,
            ),
        }
    }

    /// The Inbox's All view; its default view shows only what waits on the reader.
    fn all_updates(&self, context: &RenderContext) -> Option<Link> {
        let open = message!(messages, "notifications-open-your-inbox");
        let mut link = context.namespace_link(self.tenant, WAITING_PATH, open)?;
        link.url.query_pairs_mut().append_pair("view", "all");
        Some(link)
    }

    fn button(&self, context: &RenderContext, waiting: usize, updates: u64) -> Action {
        let link = if waiting > 0 {
            let answer = message!(messages, "notifications-digest-answer");
            context.namespace_link(self.tenant, WAITING_PATH, answer)
        } else if updates > 0 {
            self.all_updates(context)
        } else if self.personal {
            context
                .namespace_link(self.tenant, "/", context.start_label())
                .or_else(|| context.home_link())
        } else {
            context.namespace_page(self.tenant, open_label(self.namespace.clone()))
        };
        Action {
            sentence: None,
            link,
        }
    }
}

fn digest_sections(
    contributions: &DigestContributions,
    (waiting, now, lines): (Option<Url>, DateTime<Utc>, usize),
    updates: &DigestUpdates,
    all: Option<Url>,
) -> Vec<DigestSection> {
    let requests = waiting_section(&contributions.requests, waiting, now, lines);
    let spaces = contributions
        .goals
        .iter()
        .filter(|space| !space.goals.is_empty() || space.outside.is_some())
        .map(|space| {
            let name = MessageValue::Text(space.name.clone());
            DigestSection {
                heading: Some(message!(
                    messages,
                    "notifications-digest-space-heading",
                    space = name
                )),
                rows: space
                    .goals
                    .iter()
                    .chain(space.more.iter())
                    .chain(space.outside.iter())
                    .map(contribution_row)
                    .collect(),
            }
        });
    requests
        .into_iter()
        .chain(updates_section(updates, all))
        .chain(spaces)
        .collect()
}

fn waiting_section(
    requests: &[DigestRequest],
    inbox: Option<Url>,
    now: DateTime<Utc>,
    lines: usize,
) -> Option<DigestSection> {
    if requests.is_empty() {
        return None;
    }
    let mut rows: Vec<_> = requests
        .iter()
        .take(lines)
        .map(|request| {
            let row = contribution_row(&request.text);
            let blocking = || message!(messages, "notifications-digest-blocking");
            DigestRow {
                chip: request.blocking.then(blocking),
                aside: Some(wait_words(now - request.waiting_since)),
                url: row.url.or_else(|| inbox.clone()),
                ..row
            }
        })
        .collect();
    let remaining = requests.len().saturating_sub(lines);
    if remaining > 0 {
        let count = count_value(remaining as u64);
        let more = message!(messages, "notifications-digest-more-waiting", count = count);
        rows.push(DigestRow {
            url: inbox,
            ..DigestRow::plain(more)
        });
    }
    let count = count_value(requests.len() as u64);
    Some(DigestSection {
        heading: Some(message!(
            messages,
            "notifications-digest-waiting-heading",
            count = count
        )),
        rows,
    })
}

/// A count a message can pick a plural form by.
fn count_value(count: u64) -> MessageValue {
    MessageValue::Count(i64::try_from(count).unwrap_or(i64::MAX))
}

/// A wait in its largest whole unit, as the pages write it.
fn wait_words(waited: TimeDelta) -> Message {
    if waited.num_days() > 0 {
        let count = MessageValue::Count(waited.num_days());
        message!(messages, "notifications-digest-wait-days", count = count)
    } else if waited.num_hours() > 0 {
        let count = MessageValue::Count(waited.num_hours());
        message!(messages, "notifications-digest-wait-hours", count = count)
    } else {
        let count = MessageValue::Count(waited.num_minutes().max(1));
        message!(messages, "notifications-digest-wait-minutes", count = count)
    }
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
    let count = count_value(updates.total);
    Some(DigestSection {
        heading: Some(message!(
            messages,
            "notifications-digest-updates-heading",
            count = count
        )),
        rows,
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
