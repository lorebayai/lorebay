use std::collections::BTreeSet;
use std::ops::Range;

use chrono::{DateTime, Utc};
use jiff::Timestamp;
use lorebay_database::Database;
use uuid::Uuid;

use crate::email::DigestRow;
use crate::entity::notification_delivery::Model;
use crate::repository::digest_setting::DigestSettingRows;
use crate::repository::notification::{DigestPage, NotificationRows, StoredUpdate};
use crate::repository::notification_delivery::DeliveryRows;
use crate::{
    Action, CommentNoticeFacts, CurrentNotification, DeliveryWorker, DigestAsk,
    DigestContributions, DigestUpdateLine, DigestUpdates, Fields, Link, NotificationCandidate,
    NotificationFacts, NotificationReadKind, NotificationReader, NotificationSource, RenderContext,
    RenderedText, format_email_quote, with_moment_facts,
};

use super::{
    Content, Reason, Resolution, WAITING_ACTION, WAITING_PATH, named, reader, unrenderable,
};

impl DeliveryWorker {
    pub(super) async fn compose_digest(
        &self,
        database: &Database,
        row: &Model,
        context: &RenderContext,
    ) -> Result<Content, Resolution> {
        let scope = reader(row);
        let (Some(tenant), Some(person)) = (scope.tenant_id, scope.person_id) else {
            return Err(unrenderable());
        };
        let namespace = named(&context.names, tenant)?;
        let window = self.digest_window(database, row).await?;
        let updates = self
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
        let quiet = contributions.requests.is_empty()
            && ask.updates.total == 0
            && contributions.goals.is_empty();
        let cadence = Cadence::from_source(&row.source_key)?;
        let rows = if quiet {
            let skip = DigestSettingRows::new(database.connection())
                .skip_quiet(scope.account_id)
                .await
                .map_err(|_| Resolution::unavailable())?
                .ok_or_else(Resolution::unavailable)?;
            if skip {
                return Err(Resolution::Skipped(Reason::QuietDay));
            }
            vec![DigestRow::plain(cadence.quiet_line())]
        } else {
            digest_rows(&ask.updates, &contributions)
        };
        let action = digest_action(context, tenant, !contributions.requests.is_empty());
        digest_content(action, &ask, namespace, cadence, rows)
    }

    async fn digest_window(
        &self,
        database: &Database,
        row: &Model,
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
                let owned = rows.freeze_digest_start(row, start, now).await?;
                Ok::<_, sea_orm::DbErr>(owned.then_some(start))
            })
            .await
            .map_err(|_| Resolution::unavailable())?;
        let start = saved.ok_or(Resolution::Discarded)?;
        Ok(start.to_utc()..end)
    }

    async fn digest_updates(
        &self,
        database: &Database,
        scope: &NotificationReader,
        window: &Range<DateTime<Utc>>,
        context: &RenderContext,
    ) -> Result<DigestUpdates, Resolution> {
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
        let mut updates = DigestUpdates::default();
        loop {
            let page = rows
                .unread_in_window(&query, PAGE_SIZE)
                .await
                .map_err(|_| Resolution::unavailable())?;
            let Some(last) = page.last() else {
                return Ok(updates);
            };
            query.before = Some((last.row.occurred_at, last.row.id));
            self.digest_page(scope, context, &mut updates, page).await?;
        }
    }

    async fn digest_page(
        &self,
        scope: &NotificationReader,
        context: &RenderContext,
        updates: &mut DigestUpdates,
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
            .read_notifications(scope, &candidates)
            .await
            .map_err(|_| Resolution::unavailable())?;
        let events: Vec<_> = page
            .iter()
            .map(|update| update.row.event_id)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let kept = directory
            .moment_facts(scope, &events)
            .await
            .map_err(|_| Resolution::unavailable())?;
        for (update, candidate) in page.into_iter().zip(candidates) {
            let facts = match current.get(&candidate.id) {
                Some(CurrentNotification::Denied) => continue,
                Some(CurrentNotification::Ready(facts)) => facts,
                _ => return Err(Resolution::unavailable()),
            };
            let Ok(fields) = serde_json::from_value::<Fields>(update.row.fields.clone()) else {
                continue;
            };
            let context = RenderContext {
                comment: digest_comment(facts),
                names: with_moment_facts(
                    &update.row.type_key,
                    facts.names.clone(),
                    kept.get(&update.row.event_id),
                ),
                ..context.clone()
            };
            if let Some(text) = self.registry.render(&candidate.type_key, &fields, &context) {
                updates.total += 1;
                if updates.lines.len() < INBOX_LINES {
                    updates.lines.push(DigestUpdateLine {
                        text,
                        occurred_at: update.row.occurred_at.to_utc(),
                    });
                }
            }
        }
        Ok(())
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
        self.registry
            .get(&update.row.type_key)
            .is_some_and(|notice| {
                notice
                    .surface
                    .is_none_or(|feature| (self.settings.released)(feature))
            })
    }
}

const INBOX_LINES: usize = 5;
const PAGE_SIZE: u64 = 100;
const REQUEST_LINES: usize = 5;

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

    fn quiet_line(self) -> &'static str {
        match self {
            Self::Daily => "Nothing new since yesterday",
            Self::Weekly => "Nothing new since last Monday",
        }
    }

    fn title(self, tenant: &str, date: &str) -> String {
        match self {
            Self::Daily => format!("Your {tenant} digest for {date}"),
            Self::Weekly => format!("Your weekly {tenant} digest for {date}"),
        }
    }
}

fn digest_rows(updates: &DigestUpdates, contributions: &DigestContributions) -> Vec<DigestRow> {
    let mut rows = Vec::new();
    let requests = &contributions.requests;
    if !requests.is_empty() {
        rows.push(DigestRow::plain(format!(
            "Waiting on you ({})",
            requests.len()
        )));
        rows.extend(requests.iter().take(REQUEST_LINES).map(contribution_row));
        let remaining = requests.len().saturating_sub(REQUEST_LINES);
        if remaining > 0 {
            rows.push(DigestRow::plain(format!(
                "+{remaining} more waiting on you"
            )));
        }
    }
    if updates.total > 0 {
        rows.push(DigestRow::plain("Also for you"));
        rows.extend(updates.lines.iter().map(|line| {
            digest_row(
                &line.text,
                line.text.lines.iter().skip(1).cloned().collect(),
            )
        }));
        let remaining = updates.total.saturating_sub(updates.lines.len() as u64);
        if remaining > 0 {
            rows.push(DigestRow::plain(format!("+{remaining} more in your Inbox")));
        }
    }
    rows.extend(contributions.goals.iter().map(contribution_row));
    rows
}

fn digest_comment(facts: &NotificationFacts) -> Option<Box<CommentNoticeFacts>> {
    let mut comment = facts.comment.clone()?;
    comment.quote = comment.quote.map(|quote| format_email_quote(&quote, 300));
    Some(comment)
}

fn contribution_row(text: &RenderedText) -> DigestRow {
    digest_row(text, text.lines.clone())
}

fn digest_row(text: &RenderedText, details: Vec<String>) -> DigestRow {
    let url = text
        .action
        .as_ref()
        .and_then(|action| action.link.as_ref())
        .map(|link| link.url.clone());
    DigestRow {
        title: text.subject.clone(),
        details,
        url,
    }
}

fn digest_content(
    action: Action,
    ask: &DigestAsk,
    tenant: &str,
    cadence: Cadence,
    digest_rows: Vec<DigestRow>,
) -> Result<Content, Resolution> {
    let stamp = Timestamp::from_microsecond(ask.window.end.timestamp_micros())
        .map_err(|_| unrenderable())?;
    let date = stamp
        .to_zoned_datetime(ask.zone.clone())
        .strftime("%b %-d")
        .to_string();
    Ok(Content {
        request_why: None,
        text: RenderedText {
            subject: cadence.title(tenant, &date),
            preheader: None,
            lines: Vec::new(),
            action: Some(action),
        },
        entries: Vec::new(),
        digest_rows,
    })
}

fn digest_action(context: &RenderContext, tenant_id: Uuid, has_requests: bool) -> Action {
    if has_requests {
        return Action {
            sentence: WAITING_ACTION.into(),
            link: context.namespace_link(tenant_id, WAITING_PATH, "Answer what waits on you"),
        };
    }
    Action {
        sentence: "Open Home to catch up.".into(),
        link: context.web_base.clone().map(|url| Link {
            label: "Open Home".into(),
            url,
        }),
    }
}
