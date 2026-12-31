use std::sync::Arc;

use anyhow::{Context, Result};
use lorebay_auth::{
    AccountFeature, AccountFlow, AccountStore, BotCheck, FlowMode, SignInKind, SignInMethod,
    SignUpMode, SignUpPolicy,
};
use lorebay_core::Entitlements;
use lorebay_notifications::{Channel, Notifier};
use lorebay_renderer::{PreviewKind, PreviewRenderer};
use lorebay_types::{Parts, Released};
use serde_json::{Value, json};
use typed_builder::TypedBuilder;

use crate::{Capability, HostRoute};

pub(crate) fn read(parts: &Parts, routes: &[HostRoute], released: &Released) -> Result<Value> {
    let readers = Readers::builder()
        .parts(parts)
        .routes(routes)
        .released(released)
        .build();
    let mut answer = json!({"org_join_prompt":parts.get::<lorebay_core::ServerWords>().is_some_and(|words| words.offers_message(lorebay_core::PersonWordPlace::AccountJoinPrompt, released)), "search_ranking":false});
    for (name, reader) in READERS {
        answer[name] = reader(&readers)?;
    }
    Ok(answer)
}

const READERS: &[(&str, Reader)] = &[
    ("sign_up", |readers| readers.sign_up()),
    ("account", |readers| readers.account()),
    ("flow_modes", |readers| readers.flow_modes()),
    ("sign_in_methods", |readers| readers.sign_in_methods()),
    ("bot_check", |readers| readers.bot_check()),
    ("notifier_channels", |readers| readers.notifier_channels()),
    ("many_orgs", |readers| Ok(readers.many_orgs())),
    ("create_org", |readers| Ok(readers.create_org())),
    ("limits_shown", |readers| readers.limits_shown()),
    ("preview_kinds", |readers| readers.preview_kinds()),
];

type Reader = fn(&Readers<'_>) -> Result<Value>;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct Readers<'a> {
    parts: &'a Parts,
    routes: &'a [HostRoute],
    released: &'a Released,
}

impl Readers<'_> {
    fn sign_up(&self) -> Result<Value> {
        let accounts = self
            .parts
            .get::<Arc<dyn AccountStore>>()
            .context("missing AccountStore")?;
        let policy = self
            .parts
            .get::<Arc<dyn SignUpPolicy>>()
            .context("missing SignUpPolicy")?;
        let capabilities = accounts.capabilities();
        let mode = match policy.capabilities().mode {
            SignUpMode::Closed => "closed",
            _ if !capabilities.confirmation_link => "invite_only",
            SignUpMode::Allowlist => "allowlist",
            SignUpMode::InviteOnly => "invite_only",
            SignUpMode::Open => "open",
        };
        Ok(json!(
            capabilities
                .features
                .contains(&AccountFeature::SignUp)
                .then_some(mode)
        ))
    }

    fn account(&self) -> Result<Value> {
        let accounts = self
            .parts
            .get::<Arc<dyn AccountStore>>()
            .context("missing AccountStore")?;
        let mut features: Vec<_> = accounts
            .capabilities()
            .features
            .into_iter()
            .filter_map(|feature| match feature {
                AccountFeature::Password => Some((0, "password")),
                AccountFeature::Recovery => Some((1, "recovery")),
                AccountFeature::EmailChange => Some((2, "email_change")),
                AccountFeature::EmailVerified => Some((3, "email_verified")),
                AccountFeature::SecondStep => Some((4, "second_step")),
                AccountFeature::UsernameChange => Some((5, "username_change")),
                AccountFeature::SetupLinks | AccountFeature::SignUp => None,
            })
            .collect();
        features.sort_unstable();
        features.dedup();
        Ok(json!(
            features
                .into_iter()
                .map(|(_, name)| name)
                .collect::<Vec<_>>()
        ))
    }

    fn flow_modes(&self) -> Result<Value> {
        let accounts = self
            .parts
            .get::<Arc<dyn AccountStore>>()
            .context("missing AccountStore")?;
        Ok([
            AccountFlow::SignUp,
            AccountFlow::Recovery,
            AccountFlow::EmailChange,
            AccountFlow::SocialSignIn,
            AccountFlow::SessionToken,
        ]
        .into_iter()
        .map(|flow| {
            let name = match flow {
                AccountFlow::EmailChange => "email_change",
                AccountFlow::Recovery => "recovery",
                AccountFlow::SessionToken => "session_token",
                AccountFlow::SignUp => "sign_up",
                AccountFlow::SocialSignIn => "social_sign_in",
            };
            let mode = match accounts.flow_mode(flow) {
                Some(FlowMode::Hosted) => Some("hosted"),
                Some(FlowMode::Run) => Some("run"),
                None => None,
            };
            (name.to_owned(), json!(mode))
        })
        .collect())
    }

    fn sign_in_methods(&self) -> Result<Value> {
        let methods = self
            .parts
            .get::<Vec<Arc<dyn SignInMethod>>>()
            .context("missing SignInMethods")?;
        let mut answer =
            json!({"password":false, "email_link":false, "device_code":false, "oidc":[]});
        let mut providers = Vec::new();
        for method in methods {
            let offered = method.capabilities();
            match offered.kind {
                SignInKind::DeviceCode => answer["device_code"] = json!(true),
                SignInKind::EmailLink => answer["email_link"] = json!(true),
                SignInKind::Oidc => providers.extend(
                    offered
                        .providers
                        .into_iter()
                        .map(|provider| json!({"id":provider.id,"name":provider.name})),
                ),
                SignInKind::Passkey => {}
                SignInKind::Password => answer["password"] = json!(true),
            }
        }
        answer["oidc"] = json!(providers);
        Ok(answer)
    }

    fn bot_check(&self) -> Result<Value> {
        let bot = self
            .parts
            .get::<Arc<dyn BotCheck>>()
            .context("missing BotCheck")?
            .capabilities();
        Ok(match (bot.provider, bot.site_key) {
            (Some(provider), Some(site_key)) => json!({"provider":provider,"site_key":site_key}),
            _ => Value::Null,
        })
    }

    fn notifier_channels(&self) -> Result<Value> {
        let notifier = self
            .parts
            .get::<Arc<dyn Notifier>>()
            .context("missing Notifier")?;
        let mut channels: Vec<_> = notifier
            .capabilities()
            .channels
            .into_iter()
            .map(|channel| match channel {
                Channel::Email => "email",
            })
            .collect();
        channels.dedup();
        Ok(json!(channels))
    }

    fn many_orgs(&self) -> Value {
        json!(self.routes.iter().any(|route| {
            route.provides.iter().any(|capability| match capability {
                Capability::CreateOrg => false,
                Capability::ManyOrgs => true,
            })
        }))
    }

    fn create_org(&self) -> Value {
        json!(self.routes.iter().any(|route| {
            route.provides.iter().any(|capability| match capability {
                Capability::CreateOrg => true,
                Capability::ManyOrgs => false,
            }) && route
                .surface
                .is_none_or(|surface| self.released.contains(surface))
        }))
    }

    fn limits_shown(&self) -> Result<Value> {
        let entitlements = self
            .parts
            .get::<Arc<dyn Entitlements>>()
            .context("missing Entitlements")?;
        Ok(json!(entitlements.capabilities().limits_shown))
    }

    fn preview_kinds(&self) -> Result<Value> {
        let renderer = self
            .parts
            .get::<Arc<dyn PreviewRenderer>>()
            .context("missing PreviewRenderer")?;
        let mut kinds: Vec<_> = renderer
            .capabilities()
            .kinds
            .into_iter()
            .map(|kind| match kind {
                PreviewKind::Pdf => (0, "pdf"),
                PreviewKind::Office => (1, "office"),
                PreviewKind::Page => (2, "page"),
                PreviewKind::Media => (3, "media"),
                PreviewKind::Archive => (4, "archive"),
            })
            .collect();
        kinds.sort_unstable();
        kinds.dedup();
        Ok(json!(
            kinds.into_iter().map(|(_, name)| name).collect::<Vec<_>>()
        ))
    }
}
