use std::fmt::{self, Debug, Formatter};
use std::fs;
use std::mem::take;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use lorebay_auth::{
    MessageCounts, MessageLease, MessageRecipient, MessageRecipientState, StartMessageInput,
    claim_operator_message, mark_operator_message_recipient, operator_act_recipients,
    preview_operator_message, release_operator_message, settle_operator_message_recipient,
    start_operator_message,
};
use lorebay_core::LibraryState;
use lorebay_database::Database;
use lorebay_messages::{AccountLanguage, Catalogs, Message, Value as MessageValue, message};
use lorebay_notifications::{
    Delivery, EmailClass, HostFooter, HostMail, Notifier, RenderedEmail, RenderedText,
    render_host_mail,
};
use lorebay_types::{Clock, sha256_hex};
use typed_builder::TypedBuilder;
use url::Url;
use uuid::Uuid;

use super::{OperatorLimits, validate_text};
use crate::messages;

const MAX_BODY: usize = 100_000;
// The lease must outlast the provider's timeout before another process can send.
const LEASE_MARGIN: Duration = Duration::from_secs(60);

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct MessageCommand {
    pub subject: String,
    pub body: PathBuf,
    pub by: String,
    pub reason: String,
    pub confirm: Option<u64>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PreparedMessage {
    pub subject: String,
    pub body: String,
    pub hash: String,
    pub by: String,
    pub reason: String,
    pub confirm: Option<u64>,
}

#[derive(Clone, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct MessageDeps<'a> {
    pub database: &'a Database,
    pub library: &'a LibraryState,
    pub clock: &'a dyn Clock,
    pub notifier: &'a dyn Notifier,
    pub help_email: &'a str,
    pub provider_timeout: Duration,
    pub web_base: &'a Url,
    pub catalogs: &'a Catalogs,
}

impl Debug for MessageDeps<'_> {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("MessageDeps")
            .field("provider_timeout", &self.provider_timeout)
            .finish_non_exhaustive()
    }
}

pub(crate) fn validate_message_args(
    limits: OperatorLimits,
    cmd: MessageCommand,
) -> Result<PreparedMessage> {
    let by = validate_text("--by", &cmd.by, limits.text_limit)?;
    let reason = validate_text("--reason", &cmd.reason, limits.reason_limit)?;
    ensure!(
        !cmd.subject.chars().any(char::is_control),
        "--subject must contain no control characters"
    );
    let subject = validate_text("--subject", &cmd.subject, limits.text_limit)?;
    let body = fs::read_to_string(&cmd.body).context("--body must name a readable UTF-8 file")?;
    ensure!(!body.trim().is_empty(), "--body must not be empty");
    ensure!(
        body.chars().count() <= MAX_BODY,
        "--body must contain at most {MAX_BODY} characters"
    );
    let hash = sha256_hex(&format!("{subject}\n\0\n{body}"));
    Ok(PreparedMessage {
        subject,
        body,
        hash,
        by,
        reason,
        confirm: cmd.confirm,
    })
}

pub(crate) async fn send_message(deps: MessageDeps<'_>, cmd: PreparedMessage) -> Result<String> {
    let (existing, counts) = preview_operator_message(deps.database, &cmd.hash).await?;
    let Some(confirm) = cmd.confirm else {
        return Ok(existing.map_or_else(
            || format!("recipients={}", counts.total()),
            |act| {
                format!(
                    "act={} recipients={} left={}",
                    act.id,
                    counts.total(),
                    counts.left
                )
            },
        ));
    };
    let act = start_operator_message(
        deps.database,
        deps.library,
        StartMessageInput::builder()
            .message_hash(cmd.hash.clone())
            .confirm(confirm)
            .by_name(cmd.by.clone())
            .reason(cmd.reason.clone())
            .now(deps.clock.now())
            .build(),
    )
    .await?;
    let lease_id = Uuid::now_v7();
    let acquired =
        claim_operator_message(deps.database, deps.library, lease(&deps, act.id, lease_id)).await?;
    let mut lines = Vec::new();
    let result = async {
        lines.extend(
            operator_act_recipients(deps.database, &[act.id])
                .await?
                .into_iter()
                .filter(|(_, _, state)| state == "marked")
                .map(|(_, account, _)| format!("possibly_sent={account}")),
        );
        if acquired {
            send_pending(&deps, &cmd, (act.id, lease_id), &mut lines).await?;
        }
        Ok::<_, anyhow::Error>(())
    }
    .await;
    let released =
        release_operator_message(deps.database, deps.library, lease(&deps, act.id, lease_id)).await;
    result?;
    let counts = released?;
    lines.push(final_line(act.id, counts));
    Ok(lines.join("\n"))
}

fn lease(deps: &MessageDeps<'_>, act_id: Uuid, lease_id: Uuid) -> MessageLease {
    let now = deps.clock.now();
    MessageLease {
        act_id,
        lease_id,
        now,
        until: now + deps.provider_timeout + LEASE_MARGIN,
    }
}

async fn send_pending(
    deps: &MessageDeps<'_>,
    cmd: &PreparedMessage,
    ids: (Uuid, Uuid),
    lines: &mut Vec<String>,
) -> Result<()> {
    let recipients = operator_act_recipients(deps.database, &[ids.0]).await?;
    for (_, account_id, state) in recipients {
        if state != "pending" {
            continue;
        }
        let recipient = mark_operator_message_recipient(
            deps.database,
            deps.library,
            lease(deps, ids.0, ids.1),
            account_id,
        )
        .await?;
        let MessageRecipient::Ready {
            account_id,
            email,
            language,
        } = recipient
        else {
            if let MessageRecipient::Skipped { account_id } = recipient {
                lines.push(format!("skipped={account_id}"));
            }
            continue;
        };
        let rendered = message_mail(deps, cmd, &email, &language)?;
        let delivery = deps.notifier.deliver(&rendered).await;
        let (state, stop) = delivery_state(&delivery);
        settle_operator_message_recipient(
            deps.database,
            deps.library,
            lease(deps, ids.0, ids.1),
            (account_id, state),
        )
        .await?;
        match state {
            MessageRecipientState::Marked => lines.push(format!("possibly_sent={account_id}")),
            MessageRecipientState::Pending => lines.push(format!("not_sent={account_id}")),
            MessageRecipientState::Sent | MessageRecipientState::Skipped => {}
        }
        if stop {
            break;
        }
    }
    Ok(())
}

fn delivery_state(delivery: &Delivery) -> (MessageRecipientState, bool) {
    match delivery {
        Delivery::Sent { .. } => (MessageRecipientState::Sent, false),
        Delivery::Failed {
            status: Some(408), ..
        }
        | Delivery::Retry {
            status: None | Some(500..=599),
            ..
        } => (MessageRecipientState::Marked, false),
        Delivery::Failed { .. } => (MessageRecipientState::Pending, false),
        Delivery::Retry {
            status: Some(401 | 403 | 404 | 429 | 420),
            ..
        } => (MessageRecipientState::Pending, true),
        Delivery::Retry { .. } => (MessageRecipientState::Marked, false),
    }
}

fn message_mail(
    deps: &MessageDeps<'_>,
    cmd: &PreparedMessage,
    address: &str,
    language: &AccountLanguage,
) -> Result<RenderedEmail> {
    let text = RenderedText::builder()
        .subject(operator_text(cmd.subject.clone()))
        .lines(paragraphs(&cmd.body))
        .build();
    let mail = HostMail::builder()
        .class(EmailClass::Transactional)
        .to(address)
        .text(text)
        .footer(HostFooter::OperatorMessage)
        .reply_to(Some(deps.help_email.to_owned()))
        .build();
    Ok(render_host_mail(
        &mail,
        deps.notifier,
        deps.web_base,
        &deps.catalogs.pick(language),
    )?)
}

fn paragraphs(body: &str) -> Vec<Message> {
    let mut paragraphs = Vec::new();
    let mut paragraph = String::new();
    for line in body.lines() {
        if line.trim().is_empty() {
            if !paragraph.is_empty() {
                // The shared plain-text layout joins body lines with one newline.
                paragraphs.push(operator_text(format!("{}\n", take(&mut paragraph))));
            }
        } else {
            if !paragraph.is_empty() {
                paragraph.push('\n');
            }
            paragraph.push_str(line);
        }
    }
    if !paragraph.is_empty() {
        paragraphs.push(operator_text(paragraph));
    }
    paragraphs
}

fn final_line(act_id: Uuid, counts: MessageCounts) -> String {
    format!(
        "act={act_id} sent={} possibly_sent={} skipped={} left={}",
        counts.sent, counts.possibly_sent, counts.skipped, counts.left
    )
}

fn operator_text(text: String) -> Message {
    message!(
        messages,
        "server-operator-message-text",
        text = MessageValue::Quote(text)
    )
}
