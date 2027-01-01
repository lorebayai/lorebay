use std::collections::BTreeMap;
use std::sync::Arc;

use chrono::{DateTime, SecondsFormat, Utc};
use lorebay_core::Event;
use lorebay_messages::{Message, TimeStyle, Value as MessageValue, message};
use serde_json::{Value, json};
use typed_builder::TypedBuilder;

use super::{
    Action, EmailPace, EmailRule, Fields, Link, NotificationClass, NotificationType, RenderContext,
    RenderedText, SIGN_IN_SECURITY, TypeHandler, UpdateKind, WEBHOOKS,
};
use crate::card::{Button, Card, Heading, Who};
use crate::email::action_url;
use crate::messages;
use crate::zone::{time_in, zoned_time};

pub const ACCOUNT_CONTENT_ERASED_TYPE_KEY: &str = "account.content_erased";
pub const ACCOUNT_EXPORTED_TYPE_KEY: &str = "account.exported";
const OPERATOR_ACT: &str = "operator_act";
const NEW_BROWSER_SIGN_IN_KEY: &str = "account.new_browser_sign_in";

pub(super) fn types() -> Vec<NotificationType> {
    use AccountEvent::{
        EmailChanged, NewBrowserSignIn, PasskeyAdded, PasskeyRemoved, PasswordChanged,
        SignInLinked, SignInUnlinked,
    };

    let mut types: Vec<_> = [
        (
            NEW_BROWSER_SIGN_IN_KEY,
            "account.signed_in",
            NewBrowserSignIn,
        ),
        (
            "account.password_changed",
            "account.password_changed",
            PasswordChanged,
        ),
        (
            "account.email_changed",
            "account.email_changed",
            EmailChanged,
        ),
        (
            "account.sign_in_linked",
            "account.identity_linked",
            SignInLinked,
        ),
        (
            "account.sign_in_unlinked",
            "account.identity_unlinked",
            SignInUnlinked,
        ),
        (
            "account.passkey_added",
            "account.passkey_added",
            PasskeyAdded,
        ),
        (
            "account.passkey_removed",
            "account.passkey_removed",
            PasskeyRemoved,
        ),
    ]
    .into_iter()
    .map(|(key, moment, event)| security_type(key, moment, event))
    .collect();
    types.push(exported_type(ACCOUNT_EXPORTED_TYPE_KEY));
    types.push(exported_type(ACCOUNT_CONTENT_ERASED_TYPE_KEY));
    types
}

/// The card of the new-browser email; `None` for any other type.
pub(super) fn card(type_key: &str, fields: &Fields, context: &RenderContext) -> Option<Card> {
    if type_key != NEW_BROWSER_SIGN_IN_KEY {
        return None;
    }
    let fields = &fields.0;
    let at = fields.get("at")?.as_str()?.parse::<DateTime<Utc>>().ok()?;
    let (system, _) = detail(fields.get("system"), SYSTEMS).unzip();
    let device = system.map(|system| {
        let system = MessageValue::Text(system.into());
        message!(messages, "notifications-card-device", system = system)
    });
    let browser =
        label(fields.get("browser"), BROWSERS).map(|name| MessageValue::Text(name.into()));
    let mut lines: Vec<_> = match (browser, device.clone()) {
        (Some(browser), Some(device)) => Some(message!(
            messages,
            "notifications-card-browser-on-device",
            browser = browser,
            device = MessageValue::Message(device),
        )),
        (Some(browser), None) => Some(message!(
            messages,
            "notifications-card-browser",
            browser = browser
        )),
        (None, Some(device)) => Some(message!(
            messages,
            "notifications-card-on-device",
            device = MessageValue::Message(device)
        )),
        (None, None) => None,
    }
    .into_iter()
    .collect();
    let time = time_in(at, &context.zone, TimeStyle::DateClock);
    lines.push(message!(messages, "notifications-card-time", time = time));
    let (button, doubt) = secure_button(context);
    let subject = device.map(|device| {
        let device = MessageValue::Message(device);
        message!(messages, "notifications-card-sign-in-on", device = device)
    });
    let who = Who::builder()
        .name(message!(messages, "notifications-card-your-account"))
        .build();
    Some(
        Card::builder()
            .subject(subject)
            .who(who)
            .heading(Heading::Words(message!(
                messages,
                "notifications-card-new-sign-in"
            )))
            .lines(lines)
            .button(button)
            .under(vec![
                doubt,
                message!(messages, "notifications-card-was-you"),
            ])
            .build(),
    )
}

fn security_type(key: &'static str, moment: &'static str, event: AccountEvent) -> NotificationType {
    NotificationType::builder()
        .key(key)
        .class(NotificationClass::Security)
        .update_kind(Some(UpdateKind::Security))
        .email(EmailRule::Always {
            footer: message!(messages, "notifications-always-security"),
            listed: None,
            pace: EmailPace::AtOnce,
        })
        .moments(BTreeMap::from([(moment.into(), vec![1])]))
        .handler(Arc::new(AccountNotice { event }))
        .build()
}

fn exported_type(key: &'static str) -> NotificationType {
    NotificationType::builder()
        .key(key)
        .class(NotificationClass::Transactional)
        .update_kind(Some(UpdateKind::Security))
        .email(EmailRule::Never)
        .moments(BTreeMap::from([(key.into(), vec![1])]))
        .handler(Arc::new(AccountExported { key }))
        .build()
}

struct AccountExported {
    key: &'static str,
}

impl TypeHandler for AccountExported {
    fn fields(&self, event: &Event) -> Option<Fields> {
        let act = event
            .metadata
            .get(OPERATOR_ACT)?
            .as_str()?
            .parse::<uuid::Uuid>()
            .ok()?;
        Some(Fields(BTreeMap::from([(OPERATOR_ACT.into(), json!(act))])))
    }

    fn record_id(&self, _event: &Event) -> Option<uuid::Uuid> {
        None
    }

    fn render(&self, fields: &Fields, context: &RenderContext) -> Option<RenderedText> {
        fields.uuid(OPERATOR_ACT)?;
        let reason = context.operator_reason.as_deref()?;
        let words = if self.key == ACCOUNT_CONTENT_ERASED_TYPE_KEY {
            message!(
                messages,
                "notifications-account-content-erased",
                reason = MessageValue::Text(reason.to_owned())
            )
        } else {
            message!(
                messages,
                "notifications-account-exported",
                reason = MessageValue::Text(reason.to_owned()),
            )
        };
        Some(RenderedText::sentence(
            words,
            Action::button(context.home_link()),
        ))
    }
}

const SIGN_IN_SECURITY_PATH: &str = "/settings/security";
const FORGOT_PASSWORD_PATH: &str = "/forgot-password";
const OTHER: &str = "other";

const BROWSERS: &[(&str, &str)] = &[
    ("chrome", "Chrome"),
    ("edge", "Edge"),
    ("firefox", "Firefox"),
    ("safari", "Safari"),
];
const SYSTEMS: &[(&str, &str)] = &[
    ("android", "Android"),
    ("chromeos", "ChromeOS"),
    ("ios", "iOS"),
    ("linux", "Linux"),
    ("macos", "macOS"),
    ("windows", "Windows"),
];
const PROVIDERS: &[(&str, &str)] = &[
    ("github", "GitHub"),
    ("gitlab", "GitLab"),
    ("google", "Google"),
    ("microsoft", "Microsoft"),
    ("oidc", "OpenID Connect"),
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum AccountEvent {
    EmailChanged,
    NewBrowserSignIn,
    PasskeyAdded,
    PasskeyRemoved,
    PasswordChanged,
    SignInLinked,
    SignInUnlinked,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct AccountNotice {
    event: AccountEvent,
}

impl TypeHandler for AccountNotice {
    fn fields(&self, event: &Event) -> Option<Fields> {
        let metadata = &event.metadata;
        if self.event == AccountEvent::NewBrowserSignIn
            && (metadata.get("new_browser").and_then(Value::as_bool) != Some(true)
                || metadata.get("first_sign_in").and_then(Value::as_bool) == Some(true))
        {
            return None;
        }

        let at = event
            .occurred_at
            .to_rfc3339_opts(SecondsFormat::AutoSi, true);
        let mut fields = BTreeMap::from([
            ("at".into(), json!(at)),
            ("browser".into(), code(metadata.get("browser"), BROWSERS)),
            ("system".into(), code(metadata.get("system"), SYSTEMS)),
        ]);
        if self.event.has_provider() {
            fields.insert("provider".into(), code(metadata.get("provider"), PROVIDERS));
        }
        if self.event == AccountEvent::PasswordChanged {
            let after_recovery = metadata.get("via").and_then(Value::as_str) == Some("recovery");
            fields.insert("after_recovery".into(), json!(after_recovery));
        }
        Some(Fields(fields))
    }

    fn render(&self, fields: &Fields, context: &RenderContext) -> Option<RenderedText> {
        let fields = &fields.0;
        let at = fields.get("at")?.as_str()?.parse::<DateTime<Utc>>().ok()?;
        let subject = self.event.subject();
        let mut lines = vec![subject.clone(), time_and_device(at, fields, context)];
        if self.event.has_provider()
            && let Some(provider) = label(fields.get("provider"), PROVIDERS)
        {
            lines.push(message!(
                messages,
                "notifications-account-provider",
                provider = MessageValue::Text(provider.into())
            ));
        }
        if self.event == AccountEvent::PasswordChanged
            && fields.get("after_recovery").and_then(Value::as_bool) == Some(true)
        {
            lines.push(recovery_effects(context));
        }
        Some(RenderedText {
            subject,
            preheader: None,
            lines,
            action: Some(account_action(context)),
        })
    }
}

/// The "Not me" button where a page can act on it, and the line for a reader it wasn't.
fn secure_button(context: &RenderContext) -> (Option<Button>, Message) {
    let path = if (context.released)(SIGN_IN_SECURITY) {
        SIGN_IN_SECURITY_PATH
    } else if context.offers_email {
        FORGOT_PASSWORD_PATH
    } else {
        return (None, message!(messages, "notifications-account-ask-admin"));
    };
    let button = context
        .web_base
        .as_ref()
        .and_then(|base| action_url(base, path))
        .map(|url| {
            Button::builder()
                .label(message!(messages, "notifications-card-not-me"))
                .url(url)
                .quiet(true)
                .build()
        });
    (button, message!(messages, "notifications-card-secure"))
}

impl AccountEvent {
    fn has_provider(self) -> bool {
        matches!(self, Self::SignInLinked | Self::SignInUnlinked)
    }

    fn subject(self) -> Message {
        match self {
            Self::EmailChanged => message!(messages, "notifications-account-email-changed"),
            Self::NewBrowserSignIn => message!(messages, "notifications-account-new-sign-in"),
            Self::PasskeyAdded => message!(messages, "notifications-account-passkey-added"),
            Self::PasskeyRemoved => message!(messages, "notifications-account-passkey-removed"),
            Self::PasswordChanged => message!(messages, "notifications-account-password-changed"),
            Self::SignInLinked => message!(messages, "notifications-account-sign-in-linked"),
            Self::SignInUnlinked => message!(messages, "notifications-account-sign-in-unlinked"),
        }
    }
}

fn code(value: Option<&Value>, choices: &'static [(&str, &str)]) -> Value {
    json!(detail(value, choices).map_or(OTHER, |(code, _)| code))
}

fn label(value: Option<&Value>, choices: &'static [(&str, &str)]) -> Option<&'static str> {
    detail(value, choices).map(|(_, label)| label)
}

fn detail(
    value: Option<&Value>,
    choices: &'static [(&str, &str)],
) -> Option<(&'static str, &'static str)> {
    let value = value?.as_str()?;
    choices.iter().copied().find(|(code, _)| *code == value)
}

fn time_and_device(
    at: DateTime<Utc>,
    fields: &BTreeMap<String, Value>,
    context: &RenderContext,
) -> Message {
    let time = zoned_time(at, &context.zone);
    let name = |label: &str| MessageValue::Text(label.into());
    let browser = label(fields.get("browser"), BROWSERS);
    let system = label(fields.get("system"), SYSTEMS);
    match (browser, system) {
        (Some(browser), Some(system)) => message!(
            messages,
            "notifications-account-from-browser-on-system",
            time = time,
            browser = name(browser),
            system = name(system)
        ),
        (Some(browser), None) => message!(
            messages,
            "notifications-account-from-browser",
            time = time,
            browser = name(browser)
        ),
        (None, Some(system)) => message!(
            messages,
            "notifications-account-on-system",
            time = time,
            system = name(system)
        ),
        (None, None) => message!(messages, "notifications-account-at", time = time),
    }
}

fn recovery_effects(context: &RenderContext) -> Message {
    if (context.released)(WEBHOOKS) {
        message!(messages, "notifications-account-recovery-webhooks")
    } else {
        message!(messages, "notifications-account-recovery")
    }
}

fn account_action(context: &RenderContext) -> Action {
    let (sentence, target) = if (context.released)(SIGN_IN_SECURITY) {
        let page = message!(messages, "notifications-account-security-page");
        (
            message!(messages, "notifications-account-review"),
            Some((page, SIGN_IN_SECURITY_PATH)),
        )
    } else if context.offers_email {
        let page = message!(messages, "notifications-account-forgot-password");
        (
            message!(messages, "notifications-account-reset"),
            Some((page, FORGOT_PASSWORD_PATH)),
        )
    } else {
        (message!(messages, "notifications-account-ask-admin"), None)
    };

    let link = target.and_then(|(label, path)| {
        let url = action_url(context.web_base.as_ref()?, path)?;
        Some(Link { label, url })
    });
    Action {
        sentence: Some(sentence),
        link,
    }
}
