use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use jiff::tz::TimeZone;
use lorebay_database::Database;
use lorebay_messages::{AccountLanguage, Locale, Message, Value as MessageValue, message};
use sea_orm::ActiveEnum;
use url::Url;
use uuid::Uuid;

use crate::delivery::{
    ACCOUNT_RECIPIENT, BATCHED_PURPOSE, DIGEST_PURPOSE, DIGEST_TYPE_KEY, NOTICE_PURPOSE,
    RECORD_RECIPIENT, RELAY_COPY_TYPE_KEY, RELAY_PURPOSE, REMINDER_PURPOSE, REQUEST_PURPOSE,
};
use crate::email::{
    DigestBody, EmailContext, EmailFooter, Envelope, RequestWhy, action_url, footer_lines,
    is_local_target, render_email, retain_local_action, sender, valid_email_url_base,
};
use crate::entity::notification_delivery::Model;
use crate::repository::notification_relay_item::{RelayItemRows, RelayPartition};
use crate::{
    Action, AddressedSend, Category, CurrentNotification, DeliveryWorker, EmailClass, EmailPace,
    EmailRule, EventPolicy, Fields, NotificationCandidate, NotificationClass, NotificationFacts,
    NotificationObject, NotificationReadKind, NotificationRefs, NotificationSource,
    NotificationType, RenderContext, RenderedEmail, RenderedText, TaskNames, is_request_type,
    messages, one_click_unsubscribe, stored_kind, unsubscribe_page, unsubscribe_token,
    with_moment_facts,
};

use super::claim::{Reason, Resolution};
use super::read::{BatchReads, reader, valid_address};

mod digest;

impl DeliveryWorker {
    pub(super) async fn send(
        &self,
        database: &Database,
        row: &Model,
        reads: &BatchReads,
    ) -> Resolution {
        if let Some(outcome) = self.too_late(row) {
            return outcome;
        }
        let email = match self.prepare(database, row, reads).await {
            Ok(email) => email,
            Err(outcome) => return outcome,
        };
        if let Some(outcome) = self.too_late(row) {
            return outcome;
        }
        self.settings.notifier.deliver(&email).await.into()
    }

    async fn prepare(
        &self,
        database: &Database,
        row: &Model,
        reads: &BatchReads,
    ) -> Result<RenderedEmail, Resolution> {
        let restarted = reads.stop(row).await?;
        let policy = self.policy(row)?;
        let class = EmailClass::from(policy.class());
        if class.to_value() != row.class {
            return Err(unrenderable());
        }
        let category = policy.category();
        if let Some(category) = category {
            if row.recipient_kind != ACCOUNT_RECIPIENT {
                return Err(unrenderable());
            }
            reads.category(row.recipient_id, category).await?;
        }
        let (to, zone, facts) = recipient(row, reads).await?;
        let language = match row.recipient_kind.as_str() {
            ACCOUNT_RECIPIENT => Some(reads.language(row.recipient_id).await?),
            _ => None,
        };
        let base = self
            .settings
            .web_base
            .as_ref()
            .filter(|base| valid_email_url_base(base))
            .ok_or_else(|| unconfigured("web_base"))?;
        let identical = facts.identical_open_requests;
        let context = RenderContext {
            agent_person: facts.agent_person(row.person_id),
            space_paths: reads.archive_path(row).await?.into_iter().collect(),
            ..self.render_context(zone, base, facts)
        };
        let mut content = match &policy {
            Policy::Declared(notice, _) => self.notice(row, notice, &context).await?,
            Policy::Digest => {
                self.compose_digest(database, row, &context, restarted)
                    .await?
            }
            Policy::Relay => self.compose_relay(database, row, restarted).await?,
        };
        if row.purpose == REQUEST_PURPOSE && identical > 1 {
            content.text.lines.push(message!(
                messages,
                "notifications-identical-requests",
                count = MessageValue::Count(identical.into()),
            ));
        }
        content.language = language.unwrap_or(content.language);
        content.retain_local_links(base);
        self.envelope(row, &policy, &content, to)
    }

    fn envelope(
        &self,
        row: &Model,
        policy: &Policy<'_>,
        content: &Content,
        to: String,
    ) -> Result<RenderedEmail, Resolution> {
        let class = EmailClass::from(policy.class());
        let from = sender(self.settings.notifier.as_ref(), class)
            .ok_or_else(|| unconfigured("notifier"))?;
        let locale = self.settings.catalogs.pick(&content.language);
        let (mut context, unsubscribe) = self.category_links(row, policy.category(), &locale)?;
        context.home.clone_from(&self.settings.web_base);
        context.relay_entries = &content.entries;
        context.digest = content.digest.as_ref();
        let footer = footer_lines(
            policy.footer(),
            content.request_why.as_ref(),
            context.digest,
        );
        let envelope = Envelope {
            class,
            from,
            to,
            subject: &content.subject,
            unsubscribe,
        };
        render_email(envelope, &content.text, &footer, &context, &locale)
            .map_err(|_| unrenderable())
    }

    fn category_links<'a>(
        &self,
        row: &Model,
        category: Option<Category>,
        locale: &Locale,
    ) -> Result<(EmailContext<'a>, Option<Url>), Resolution> {
        let Some(category) = category else {
            return Ok((EmailContext::default(), None));
        };
        let keys = self
            .settings
            .unsubscribe_keys
            .as_ref()
            .ok_or_else(|| unconfigured("notifications.unsubscribe_keys"))?;
        let base = self
            .settings
            .web_base
            .as_ref()
            .ok_or_else(|| unconfigured("web_base"))?;
        let token =
            unsubscribe_token(keys, row.recipient_id, category).map_err(|_| unrenderable())?;
        let context = EmailContext {
            unsubscribe_page: Some((category, unsubscribe_page(base, &token, locale))),
            settings: action_url(base, "/settings/notifications"),
            ..EmailContext::default()
        };
        Ok((context, Some(one_click_unsubscribe(base, &token))))
    }

    fn render_context(
        &self,
        zone: TimeZone,
        base: &Url,
        facts: NotificationFacts,
    ) -> RenderContext {
        RenderContext {
            zone,
            web_base: Some(base.clone()),
            released: self.settings.released.clone(),
            offers_email: true,
            names: facts.names,
            proposal: facts.proposal,
            space_paths: BTreeMap::new(),
            request: facts.request,
            comment: facts.comment,
            decision: facts.decision,
            task_names: TaskNames::Keys,
            agent_person: None,
            quote: self.settings.emails.quote,
        }
    }

    fn policy(&self, row: &Model) -> Result<Policy<'_>, Resolution> {
        match (row.purpose.as_str(), row.type_key.as_str()) {
            (DIGEST_PURPOSE, DIGEST_TYPE_KEY) => Ok(Policy::Digest),
            (RELAY_PURPOSE, RELAY_COPY_TYPE_KEY) => Ok(Policy::Relay),
            (NOTICE_PURPOSE | REQUEST_PURPOSE | REMINDER_PURPOSE | BATCHED_PURPOSE, key) => {
                let notice = self.registry.get(key).ok_or_else(unrenderable)?;
                let event_policy = if row.purpose == BATCHED_PURPOSE {
                    batched_policy(notice, &row.class)?
                } else {
                    let fields = serde_json::from_value::<Fields>(row.fields.clone())
                        .map_err(|_| unrenderable())?;
                    notice.policy_for(&fields).ok_or_else(unrenderable)?
                };
                if notice
                    .surface
                    .is_some_and(|feature| !(self.settings.released)(feature))
                    || event_policy.email == EmailRule::Never
                {
                    return Err(Resolution::Skipped(Reason::NoAccess));
                }
                Ok(Policy::Declared(notice, event_policy))
            }
            _ => Err(unrenderable()),
        }
    }

    async fn notice(
        &self,
        row: &Model,
        notice: &NotificationType,
        context: &RenderContext,
    ) -> Result<Content, Resolution> {
        if row.purpose == BATCHED_PURPOSE {
            return batch_text(row, context).map(Content::from);
        }
        let mut fields =
            serde_json::from_value::<Fields>(row.fields.clone()).map_err(|_| unrenderable())?;
        let addressed_context;
        let (action, language, context) = if row.recipient_kind == RECORD_RECIPIENT {
            let addressed = addressed_action(row, notice, context).await?;
            fields.0.extend(addressed.fields.0);
            addressed_context = RenderContext {
                names: addressed.names,
                ..context.clone()
            };
            (addressed.action, addressed.language, &addressed_context)
        } else {
            if notice.address.is_some() {
                return Err(unrenderable());
            }
            (None, AccountLanguage::default(), context)
        };
        let subject = self
            .registry
            .render(&row.type_key, &fields, context)
            .ok_or_else(unrenderable)?
            .subject;
        let mut text = self
            .registry
            .email_text(&row.type_key, &fields, context)
            .ok_or_else(unrenderable)?;
        if row.recipient_kind == RECORD_RECIPIENT {
            text.action = action;
        }
        let mut content = Content::from(text);
        content.subject = subject;
        content.language = language;
        content.request_why = request_why(row, &fields, context);
        Ok(content)
    }

    async fn compose_relay(
        &self,
        database: &Database,
        row: &Model,
        restarted: Option<DateTime<Utc>>,
    ) -> Result<Content, Resolution> {
        let (Some(tenant), Some(person)) = (row.tenant_id, row.person_id) else {
            return Err(unrenderable());
        };
        let partition = RelayPartition {
            account: row.recipient_id,
            tenant,
            person,
        };
        let mut items = RelayItemRows::new(database.connection())
            .assigned(row.id, partition)
            .await
            .map_err(|_| Resolution::unavailable())?;
        if items.is_empty() {
            return Err(unrenderable());
        }
        items.retain(|item| restarted.is_none_or(|at| item.decided_at.to_utc() >= at));
        if items.is_empty() {
            return Err(Resolution::Skipped(Reason::AccountStopped));
        }
        let candidates = items
            .into_iter()
            .map(|item| NotificationCandidate {
                id: item.id,
                source: NotificationSource::Event {
                    id: item.event_id,
                    kind: None,
                    schema_version: None,
                },
                type_key: RELAY_COPY_TYPE_KEY.into(),
                kind: NotificationReadKind::RelayDecision {
                    record_id: item.record_id,
                },
                refs: NotificationRefs::default(),
                space_id: None,
                agent_id: None,
            })
            .collect::<Vec<_>>();
        let current = self
            .settings
            .directory
            .read_notifications(&reader(row), &candidates)
            .await
            .map_err(|_| Resolution::unavailable())?;
        let mut relay = RelayContent::default();
        for candidate in candidates {
            match current.get(&candidate.id) {
                Some(CurrentNotification::Denied) => {}
                Some(CurrentNotification::Ready(facts)) => relay.add(facts)?,
                _ => return Err(Resolution::unavailable()),
            }
        }
        relay.finish()
    }

    fn too_late(&self, row: &Model) -> Option<Resolution> {
        let now = self.now();
        if now >= row.expires_at {
            Some(Resolution::failed(Reason::Expired))
        } else if !row
            .next_attempt_at
            .to_utc()
            .signed_duration_since(now)
            .to_std()
            .is_ok_and(|left| left > self.settings.emails.provider_timeout)
        {
            // A send that can outlive its claim could go out again under the next one.
            Some(Resolution::Discarded)
        } else {
            None
        }
    }
}

const WAITING_PATH: &str = "/inbox";

/// What an addressed send answers for one record recipient.
struct Addressed {
    action: Option<Action>,
    fields: Fields,
    names: BTreeMap<Uuid, MessageValue>,
    language: AccountLanguage,
}

struct Content {
    subject: Message,
    /// The reader's; for a recipient with no account, the one the addressed send carries.
    language: AccountLanguage,
    request_why: Option<RequestWhy>,
    text: RenderedText,
    entries: Vec<RenderedText>,
    digest: Option<DigestBody>,
}

impl Content {
    fn retain_local_links(&mut self, base: &Url) {
        retain_local_action(&mut self.text, base);
        for entry in &mut self.entries {
            retain_local_action(entry, base);
        }
        let sections = self
            .digest
            .iter_mut()
            .flat_map(|digest| &mut digest.sections);
        for row in sections.flat_map(|section| &mut section.rows) {
            if row
                .url
                .as_ref()
                .is_some_and(|url| !is_local_target(url, base))
            {
                row.url = None;
            }
        }
    }
}

impl From<RenderedText> for Content {
    fn from(text: RenderedText) -> Self {
        Self {
            subject: text.subject.clone(),
            language: AccountLanguage::default(),
            request_why: None,
            text,
            entries: Vec::new(),
            digest: None,
        }
    }
}

#[derive(Clone)]
enum Policy<'a> {
    Declared(&'a NotificationType, EventPolicy),
    Digest,
    Relay,
}

impl<'a> Policy<'a> {
    fn class(&self) -> NotificationClass {
        match self {
            Self::Declared(_, policy) => policy.class,
            Self::Digest => NotificationClass::Activity {
                category: Some(Category::Digest),
            },
            Self::Relay => NotificationClass::Transactional,
        }
    }

    fn category(&self) -> Option<Category> {
        match self.class() {
            NotificationClass::Activity { category } => category,
            _ => None,
        }
    }

    fn footer(&self) -> EmailFooter<'_> {
        const DIGEST_RULE: EmailRule = EmailRule::ByCategory {
            pace: EmailPace::Gathered,
        };
        let class = self.class();
        match self {
            Self::Declared(notice, policy) => EmailFooter::Notification {
                class,
                rule: &policy.email,
                reason: notice.address.as_ref().and_then(|address| address.reason()),
            },
            Self::Digest => EmailFooter::Notification {
                class,
                rule: &DIGEST_RULE,
                reason: None,
            },
            Self::Relay => EmailFooter::RelayCopy,
        }
    }
}

#[derive(Default)]
struct RelayContent {
    /// Each agent once, ordered by its English name.
    agents: BTreeMap<String, MessageValue>,
    spaces: BTreeMap<String, MessageValue>,
    entries: Vec<RenderedText>,
}

impl RelayContent {
    fn add(&mut self, facts: &NotificationFacts) -> Result<(), Resolution> {
        let decision = facts
            .relay_decision
            .as_deref()
            .ok_or_else(Resolution::unavailable)?;
        let agent = named(&facts.names, decision.agent_id)?;
        let space = named(&facts.names, decision.space_id)?;
        let english = |name: &MessageValue| name.render(&Locale::ENGLISH).unwrap_or_default();
        self.agents.insert(english(&agent), agent.clone());
        self.spaces.insert(english(&space), space.clone());
        let mut entry = decision.text.clone();
        entry.lines.push(message!(
            messages,
            "notifications-relay-entry-place",
            agent = agent,
            space = space,
        ));
        self.entries.push(entry);
        Ok(())
    }

    fn finish(mut self) -> Result<Content, Resolution> {
        let count = self.entries.len();
        // The subject already names a lone agent and space.
        if self.agents.len() == 1 && self.spaces.len() == 1 {
            for entry in &mut self.entries {
                entry.lines.pop();
            }
        }
        let (Some(agents), Some(spaces)) = (listed(self.agents), listed(self.spaces)) else {
            return Err(Resolution::Skipped(Reason::NoAccess));
        };
        let subject = message!(
            messages,
            "notifications-relay-subject",
            count = MessageValue::Count(i64::try_from(count).map_err(|_| unrenderable())?),
            agents = agents,
            spaces = spaces,
        );
        let text = RenderedText {
            subject,
            preheader: None,
            lines: Vec::new(),
            action: None,
        };
        Ok(Content {
            entries: self.entries,
            ..Content::from(text)
        })
    }
}

/// The names as one value, a comma between them; `None` where there are none.
fn listed(names: BTreeMap<String, MessageValue>) -> Option<MessageValue> {
    names.into_values().reduce(|list, next| {
        MessageValue::Message(message!(
            messages,
            "notifications-relay-names",
            list = list,
            next = next,
        ))
    })
}

async fn recipient(
    row: &Model,
    reads: &BatchReads,
) -> Result<(String, TimeZone, NotificationFacts), Resolution> {
    match row.recipient_kind.as_str() {
        ACCOUNT_RECIPIENT => {
            let address = reads.address(row).await?;
            let mut facts = if row.purpose == RELAY_PURPOSE {
                NotificationFacts::default()
            } else {
                reads.facts(row).await?
            };
            if is_request_row(row) && facts.request.is_none() {
                return Err(Resolution::unavailable());
            }
            let zone = reads.zone(row.recipient_id).await?;
            facts.names =
                with_moment_facts(&row.type_key, facts.names, reads.kept(row).await?.as_ref());
            Ok((address, zone, facts))
        }
        RECORD_RECIPIENT if matches!(row.purpose.as_str(), NOTICE_PURPOSE | REQUEST_PURPOSE) => {
            let address = row
                .address
                .as_deref()
                .filter(|address| valid_address(address))
                .ok_or_else(|| Resolution::failed(Reason::NoVerifiedEmail))?;
            // Only account recipients have a Profile. Record renderers omit recipient-zone time.
            Ok((
                address.to_owned(),
                TimeZone::UTC,
                NotificationFacts::default(),
            ))
        }
        _ => Err(unrenderable()),
    }
}

fn is_request_row(row: &Model) -> bool {
    matches!(row.purpose.as_str(), REQUEST_PURPOSE | REMINDER_PURPOSE)
        && is_request_type(&row.type_key)
}

fn request_why(row: &Model, fields: &Fields, context: &RenderContext) -> Option<RequestWhy> {
    if !is_request_row(row) {
        return None;
    }
    let request = context.request.as_deref()?;
    let your_org = message!(messages, "notifications-your-org");
    Some(
        RequestWhy::builder()
            .kind(stored_kind(fields))
            .namespace(context.name_or(row.tenant_id, your_org))
            .has_chat(request.has_chat)
            .build(),
    )
}

async fn addressed_action(
    row: &Model,
    notice: &NotificationType,
    context: &RenderContext,
) -> Result<Addressed, Resolution> {
    let address_read = notice.address.as_ref().ok_or_else(unrenderable)?;
    let record = row
        .object_refs
        .as_ref()
        .cloned()
        .and_then(|refs| serde_json::from_value::<NotificationRefs>(refs).ok())
        .and_then(|refs| refs.record)
        .filter(|NotificationObject { id, .. }| *id == row.recipient_id)
        .ok_or_else(unrenderable)?;
    match address_read
        .send(record.id, context)
        .await
        .map_err(|_| Resolution::unavailable())?
    {
        AddressedSend::Ended => Err(Resolution::Skipped(Reason::Ended)),
        AddressedSend::Owed {
            action,
            fields,
            names,
            language,
        } => Ok(Addressed {
            action,
            fields,
            names,
            language,
        }),
    }
}

fn batch_text(row: &Model, context: &RenderContext) -> Result<RenderedText, Resolution> {
    let (Some(agent), Some(tenant)) = (row.agent_id, row.tenant_id) else {
        return Err(unrenderable());
    };
    let agent = named(&context.names, agent)?;
    let namespace = named(&context.names, tenant)?;
    let open = message!(messages, "notifications-open-waiting");
    Ok(RenderedText {
        subject: message!(messages, "notifications-batched-subject", agent = agent),
        preheader: None,
        lines: vec![message!(
            messages,
            "notifications-batched-line",
            namespace = namespace
        )],
        action: Some(Action::button_or(
            context.namespace_link(tenant, WAITING_PATH, open),
            message!(messages, "notifications-open-waiting-sentence"),
        )),
    })
}

/// The ID's name, which a mail about it can't go without.
fn named(names: &BTreeMap<Uuid, MessageValue>, id: Uuid) -> Result<MessageValue, Resolution> {
    names
        .get(&id)
        .filter(|name| !matches!(name, MessageValue::Text(text) if text.trim().is_empty()))
        .cloned()
        .ok_or_else(Resolution::unavailable)
}

fn unconfigured(key: &'static str) -> Resolution {
    tracing::error!(
        setting = key,
        "notification email configuration is unavailable"
    );
    Resolution::Retry(Reason::ProviderRetry, None, None)
}

const fn unrenderable() -> Resolution {
    Resolution::failed(Reason::Unrenderable)
}

fn batched_policy(notice: &NotificationType, row_class: &str) -> Result<EventPolicy, Resolution> {
    // TypeRegistry rejects conflicting batched Activity categories, so one class lookup resolves a unique category.
    if let Some(policy) = notice.all_policies().find(|policy| {
        policy.email.pace() == Some(EmailPace::Batched)
            && EmailClass::from(policy.class).to_value() == row_class
    }) {
        return Ok(policy);
    }
    if notice
        .all_policies()
        .all(|policy| policy.email == EmailRule::Never)
    {
        Err(Resolution::Skipped(Reason::NoAccess))
    } else {
        Err(unrenderable())
    }
}
