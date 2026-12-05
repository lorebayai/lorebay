use std::collections::BTreeMap;
use std::sync::Arc;

use chrono::{DateTime, SecondsFormat, Utc};
use lorebay_core::Event;
use serde_json::{Value, json};
use typed_builder::TypedBuilder;
use url::Url;

use super::{
    Action, EmailPace, EmailRule, Fields, Link, NotificationClass, NotificationType, RenderContext,
    RenderedText, SIGN_IN_SECURITY, TypeHandler, UpdateKind, WEBHOOKS,
};
use crate::zone::zoned_time;

pub(super) fn types() -> Vec<NotificationType> {
    use AccountEvent::{
        EmailChanged, NewBrowserSignIn, PasskeyAdded, PasskeyRemoved, PasswordChanged,
        SignInLinked, SignInUnlinked,
    };

    [
        (
            "account.new_browser_sign_in",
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
    .map(|(key, moment, event)| {
        NotificationType::builder()
            .key(key)
            .class(NotificationClass::Security)
            .update_kind(Some(UpdateKind::Security))
            .email(EmailRule::Always {
                phrase: "security emails".into(),
                pace: EmailPace::AtOnce,
            })
            .moments(BTreeMap::from([(moment.into(), vec![1])]))
            .handler(Arc::new(AccountNotice { event }))
            .build()
    })
    .collect()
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
        let mut lines = vec![subject.into(), time_and_device(at, fields, context)];
        if self.event.has_provider()
            && let Some(provider) = label(fields.get("provider"), PROVIDERS)
        {
            lines.push(format!("The sign-in provider was {provider}."));
        }
        if self.event == AccountEvent::PasswordChanged
            && fields.get("after_recovery").and_then(Value::as_bool) == Some(true)
        {
            lines.push(recovery_effects(context).into());
        }
        Some(RenderedText {
            subject: subject.into(),
            lines,
            action: Some(account_action(context)),
        })
    }
}

impl AccountEvent {
    fn has_provider(self) -> bool {
        matches!(self, Self::SignInLinked | Self::SignInUnlinked)
    }

    fn subject(self) -> &'static str {
        match self {
            Self::EmailChanged => "Your Lorebay email address changed",
            Self::NewBrowserSignIn => "New sign-in to your Lorebay account",
            Self::PasskeyAdded => "A passkey was added to your Lorebay account",
            Self::PasskeyRemoved => "A passkey was removed from your Lorebay account",
            Self::PasswordChanged => "Your Lorebay password changed",
            Self::SignInLinked => "A way to sign in was linked to your Lorebay account",
            Self::SignInUnlinked => "A way to sign in was unlinked from your Lorebay account",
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
) -> String {
    let time = zoned_time(at, &context.zone);
    let browser = label(fields.get("browser"), BROWSERS);
    let system = label(fields.get("system"), SYSTEMS);
    match (browser, system) {
        (Some(browser), Some(system)) => format!("{time} from {browser} on {system}."),
        (Some(browser), None) => format!("{time} from {browser}."),
        (None, Some(system)) => format!("{time} on {system}."),
        (None, None) => format!("{time}."),
    }
}

fn recovery_effects(context: &RenderContext) -> &'static str {
    if (context.released)(WEBHOOKS) {
        "Every other browser was signed out, your CLI sign-ins and personal tokens ended, and your webhooks were paused."
    } else {
        "Every other browser was signed out, and your CLI sign-ins and personal tokens ended."
    }
}

fn account_action(context: &RenderContext) -> Action {
    let (sentence, target) = if (context.released)(SIGN_IN_SECURITY) {
        (
            "If this wasn't you, review your sign-in and security settings now.",
            Some(("Sign-in & security", SIGN_IN_SECURITY_PATH)),
        )
    } else if context.offers_email {
        (
            "If this wasn't you, reset your password from Forgot password; that signs out every other browser.",
            Some(("Forgot password", FORGOT_PASSWORD_PATH)),
        )
    } else {
        (
            "If this wasn't you, ask a Server admin for a new setup link.",
            None,
        )
    };

    let link = target.and_then(|(label, path)| {
        let url = action_url(context.web_base.as_ref()?, path)?;
        Some(Link {
            label: label.into(),
            url,
        })
    });
    Action {
        sentence: sentence.into(),
        link,
    }
}

fn action_url(base: &Url, path: &str) -> Option<Url> {
    let web_scheme =
        base.scheme() == "https" || base.scheme() == "http" && base.host_str() == Some("localhost");
    if !web_scheme
        || !base.has_host()
        || !base.username().is_empty()
        || base.password().is_some()
        || base.query().is_some()
        || base.fragment().is_some()
    {
        return None;
    }
    let mut url = base.clone();
    url.path_segments_mut()
        .ok()?
        .pop_if_empty()
        .extend(path.trim_start_matches('/').split('/'));
    Some(url)
}
