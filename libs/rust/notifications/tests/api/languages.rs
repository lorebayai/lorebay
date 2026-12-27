use std::collections::{BTreeMap, HashMap};
use std::slice::from_ref;
use std::sync::{Arc, PoisonError};

use anyhow::{Context, Result};
use chrono::{DateTime, TimeDelta, Utc};
use futures_util::future::{BoxFuture, ready};
use lorebay_core::{Actor, ActorChannel, ActorKind, Event, RecordRef};
use lorebay_messages::{
    AccountLanguage, Catalog, Catalogs, File, Locale, Message, Value as MessageValue, message,
};
use lorebay_notifications::{
    AddressRead, AddressedSend, CONFIRM_LINK_TYPE_KEY, Category, ConfirmLinkNotice,
    CurrentNotification, DeliveryState, EmailClass, EmailPace, EmailRule, Fields, HostFooter,
    HostMail, NotificationClass, NotificationFacts, NotificationType, Notifier, RenderContext,
    RenderedEmail, RenderedText, TypeHandler, TypeRegistry, confirm_link_type, list_deliveries,
    personal_org, render_host_mail,
};
use serde_json::{Map, json};
use url::Url;
use uuid::Uuid;

use super::delivery::queue_mail;
use super::helpers::{
    AT, CapturingNotifier, TestClock, TestDatabase, WEB_BASE, moment, named, run_worker,
    seed_directory, seed_tenant, until, with_database, worker_settings,
};
use super::pipeline::Directory;
use super::unsubscribe::keys;

const NEWS: &str = "host.news";
const TENANT: Uuid = Uuid::from_u128(1);
const ANA: Reader = Reader {
    person: Uuid::from_u128(2),
    account: Uuid::from_u128(3),
    address: "ana@example.test",
};
const BO: Reader = Reader {
    person: Uuid::from_u128(4),
    account: Uuid::from_u128(5),
    address: "bo@example.test",
};

mod messages {
    use super::{Catalog, File};

    pub const FILES: &[File] = &[
        File::new(
            "en",
            "host",
            "host-news = Your news\nhost-news-line = Something happened.\n\
             host-reason = You asked us for this.\nhost-from = News from { $name }\n\
             host-isolated = \u{2068}{ $name }\u{2069} wrote.\nhost-with = With { $names }.\n",
        ),
        File::new(
            "qaa",
            "host",
            "host-news = [qaa] Your news\nhost-news-line = [qaa] Something happened.\n\
             host-reason = [qaa] You asked us for this.\n",
        ),
    ];
    pub static MESSAGES: Catalog = Catalog::new(FILES);
}

#[tokio::test]
async fn readers_of_one_event_each_get_their_own_language() -> Result<()> {
    with_database(async |db| {
        let (event, directory) = news_for(&[ANA, BO])?;
        choose(&directory, BO, "qaa")?;
        queue_news(db, &event, &directory).await?;

        let emails = send(db, news(), directory, "en", &[ANA.account, BO.account]).await?;

        for (reader, locale, subject, line) in [
            (ANA, "en", "Your news", "Something happened."),
            (BO, "qaa", "[qaa] Your news", "[qaa] Something happened."),
        ] {
            let email = to(&emails, reader.address)?;
            assert_eq!(email.subject, subject);
            assert!(email.text.contains(line), "{}", email.text);
            assert!(email.html.contains(&format!("lang=\"{locale}\"")));
            assert!(email.text.contains(&format!("&lang={locale}\n")));
            let one_click = email.unsubscribe.as_ref().context("a category's email")?;
            assert!(one_click.query_pairs().all(|(name, _)| name == "token"));
        }
        let footer = "[qaa] You're receiving this email because of your Waiting on you setting.";
        assert!(to(&emails, BO.address)?.text.contains(footer));
        Ok(())
    })
    .await
}

#[tokio::test]
async fn mail_uses_language_changed_after_it_was_queued() -> Result<()> {
    with_database(async |db| {
        let (event, directory) = news_for(&[BO])?;
        queue_news(db, &event, &directory).await?;
        choose(&directory, BO, "qaa")?;

        let emails = send(db, news(), directory, "en", &[BO.account]).await?;

        assert_eq!(to(&emails, BO.address)?.subject, "[qaa] Your news");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn addressed_mail_without_language_uses_server_default() -> Result<()> {
    with_database(async |db| {
        let record = Uuid::now_v7();
        let expires_at = AT.parse::<DateTime<Utc>>()? + TimeDelta::hours(24);
        let mut event = moment(
            CONFIRM_LINK_TYPE_KEY,
            "AskToJoin",
            Map::from_iter([("expires_at".into(), json!(expires_at))]),
        )?;
        event.tenant_id = Some(TENANT);
        event.recipients = vec![record];
        event.refs.record = Some(
            RecordRef::builder()
                .id(record)
                .kind("setup_link_confirm")
                .build(),
        );
        let mut notice = confirm_link_type(Arc::new(NoAccount));
        notice.surface = None;
        seed_tenant(db, TENANT).await?;
        let clock = Arc::new(TestClock::new(AT.parse::<DateTime<Utc>>()?));
        let directory = Directory::default();
        queue_mail(db, vec![notice.clone()], &directory, &clock, &[event]).await?;

        let emails = send(db, vec![notice], directory, "qaa", &[record]).await?;

        let email = to(&emails, NoAccount::ADDRESS)?;
        assert_eq!(email.subject, "[qaa] Confirm joining Acme on Lorebay");
        assert!(email.html.contains("lang=\"qaa\""));
        Ok(())
    })
    .await
}

#[tokio::test]
async fn host_mail_is_worded_in_given_locale_with_notification_layout() -> Result<()> {
    let notifier = CapturingNotifier::default();
    let text = RenderedText::builder()
        .subject(message!(messages, "host-news"))
        .lines(vec![message!(messages, "host-news-line")])
        .build();
    let mail = HostMail::builder()
        .class(EmailClass::Security)
        .to(ANA.address)
        .text(text)
        .footer(HostFooter::Reason(message!(messages, "host-reason")))
        .build();
    let locale = Locale::from_tag("qaa").context("an offered language")?;

    let email = render_host_mail(&mail, &notifier, &Url::parse(WEB_BASE)?, &locale)?;
    notifier.deliver(&email).await;

    let emails = notifier.emails();
    let sent = to(&emails, ANA.address)?;
    assert_eq!(sent.from, "Lorebay <notices@example.test>");
    assert!(sent.text.contains("[qaa] You asked us for this."));
    assert!(sent.html.contains("lang=\"qaa\""));
    let logo = sent.inline_images.first().context("the logo")?;
    assert!(sent.html.contains(&format!("cid:{}", logo.name)));
    // Parses, as a URL of the scheme "localhost" that no mail can link to.
    let no_web = Url::parse("localhost:3000")?;
    assert!(render_host_mail(&mail, &notifier, &no_web, &locale).is_err());
    Ok(())
}

#[test]
#[expect(clippy::disallowed_methods, reason = "a name as a test value")]
fn mail_keeps_each_inserted_name_on_one_line() -> Result<()> {
    let text = |words: &str| MessageValue::Text(words.into());
    let person = MessageValue::Message(Message::verbatim("Ana\r\nLee"));
    let org = MessageValue::Message(personal_org(person));
    let list = MessageValue::List(vec![
        MessageValue::Message(Message::verbatim("Bo\u{2028}Ray")),
        text("Cy\nDee"),
    ]);

    let email = host_mail(
        message!(messages, "host-from", name = org),
        message!(messages, "host-with", names = list),
    )?;

    assert_eq!(email.subject, "News from Ana Lee's org");
    assert!(
        email.text.contains("With Bo Ray and Cy Dee."),
        "{}",
        email.text
    );
    Ok(())
}

#[test]
fn mail_drops_bidi_controls_of_an_inserted_name() -> Result<()> {
    // A right-to-left mark is part of an ordinary name; an override or isolate reorders the sentence.
    let name = || MessageValue::Text("\u{200F}Dana\u{202E} Lee\u{2067}".into());

    let email = host_mail(
        message!(messages, "host-from", name = name()),
        message!(messages, "host-isolated", name = name()),
    )?;

    assert_eq!(email.subject, "News from \u{200F}Dana Lee");
    let line = "\u{2068}\u{200F}Dana Lee\u{2069} wrote.";
    assert!(email.text.contains(line), "{}", email.text);
    assert!(
        !email.html.contains(['\u{202E}', '\u{2067}']),
        "{}",
        email.html
    );
    Ok(())
}

/// A Host's email of this subject and line, in English.
fn host_mail(subject: Message, line: Message) -> Result<RenderedEmail> {
    let text = RenderedText::builder()
        .subject(subject)
        .lines(vec![line])
        .build();
    let mail = HostMail::builder()
        .class(EmailClass::Security)
        .to(ANA.address)
        .text(text)
        .footer(HostFooter::Security)
        .build();
    let notifier = CapturingNotifier::default();
    let web = Url::parse(WEB_BASE)?;
    Ok(render_host_mail(&mail, &notifier, &web, &Locale::ENGLISH)?)
}

#[derive(Clone, Copy)]
struct Reader {
    person: Uuid,
    account: Uuid,
    address: &'static str,
}

struct News;

impl TypeHandler for News {
    fn fields(&self, _event: &Event) -> Option<Fields> {
        Some(Fields::default())
    }

    fn render(&self, _fields: &Fields, _context: &RenderContext) -> Option<RenderedText> {
        Some(
            RenderedText::builder()
                .subject(message!(messages, "host-news"))
                .lines(vec![message!(messages, "host-news-line")])
                .build(),
        )
    }
}

struct NoAccount;

impl NoAccount {
    const ADDRESS: &str = "invited@example.test";
}

impl AddressRead for NoAccount {
    fn address<'a>(&'a self, _event: &'a Event) -> BoxFuture<'a, Result<Option<String>>> {
        Box::pin(ready(Ok(Some(Self::ADDRESS.into()))))
    }

    fn send<'a>(
        &'a self,
        _record: Uuid,
        context: &'a RenderContext,
    ) -> BoxFuture<'a, Result<AddressedSend>> {
        Box::pin(async move {
            let url = context.web_base.clone().context("missing web base")?;
            Ok(AddressedSend::Owed {
                action: Some(ConfirmLinkNotice::action("Acme", url)),
                fields: Fields::default(),
                names: BTreeMap::from([(TENANT, named("Acme"))]),
                language: AccountLanguage::default(),
            })
        })
    }
}

fn news() -> Vec<NotificationType> {
    vec![
        NotificationType::builder()
            .key(NEWS)
            .class(NotificationClass::Activity {
                category: Some(Category::WaitingOnYou),
            })
            .email(EmailRule::ByCategory {
                pace: EmailPace::AtOnce,
            })
            .moments(BTreeMap::from([(NEWS.into(), vec![1])]))
            .handler(Arc::new(News))
            .build(),
    ]
}

fn news_for(readers: &[Reader]) -> Result<(Event, Directory)> {
    let mut event = moment(NEWS, "TellNews", Map::new())?;
    event.tenant_id = Some(TENANT);
    event.recipients = readers.iter().map(|reader| reader.person).collect();
    event.actor = Some(
        Actor::builder()
            .kind(ActorKind::Person)
            .person_id(Uuid::now_v7())
            .channel(ActorChannel::Web)
            .build(),
    );
    let mut directory = Directory::default();
    for reader in readers {
        directory.accounts.insert(reader.person, reader.account);
        directory
            .addresses
            .insert(reader.account, reader.address.into());
        directory
            .zones
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(reader.account, "Europe/Berlin".into());
        directory.current.insert(
            (reader.account, event.id),
            CurrentNotification::Ready(NotificationFacts::default()),
        );
    }
    Ok((event, directory))
}

/// Changes the account's choice, which every clone of the directory reads.
fn choose(directory: &Directory, reader: Reader, tag: &str) -> Result<()> {
    let chosen = AccountLanguage {
        language: Some(Locale::from_tag(tag).context("an offered language")?),
        language_detected: None,
    };
    directory
        .languages
        .write()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(reader.account, chosen);
    Ok(())
}

async fn queue_news(db: &TestDatabase, event: &Event, directory: &Directory) -> Result<()> {
    seed_directory(db, Some(TENANT), directory).await?;
    let clock = Arc::new(TestClock::new(AT.parse::<DateTime<Utc>>()?));
    queue_mail(db, news(), directory, &clock, from_ref(event)).await
}

/// Runs the worker until each recipient's one email is sent.
async fn send(
    db: &TestDatabase,
    types: Vec<NotificationType>,
    directory: Directory,
    default_language: &str,
    recipients: &[Uuid],
) -> Result<Vec<RenderedEmail>> {
    let clock = Arc::new(TestClock::new(AT.parse::<DateTime<Utc>>()?));
    let notifier = Arc::new(CapturingNotifier::default());
    let mut settings = worker_settings(directory, clock, notifier.clone(), Some(keys()?))?;
    let catalogs = Catalogs::new(&[&lorebay_notifications::MESSAGES, &messages::MESSAGES]);
    settings.catalogs = Arc::new(catalogs.with_default(default_language));
    let jobs = run_worker(db, TypeRegistry::new(types)?, settings).await?;
    let sent = until(async || {
        let mut sent = HashMap::new();
        for &recipient in recipients {
            let rows = list_deliveries(db.database.connection(), recipient).await?;
            if rows.iter().any(|row| row.state == DeliveryState::Sent) {
                sent.insert(recipient, rows.len());
            }
        }
        Ok((sent.len() == recipients.len()).then_some(()))
    })
    .await;
    jobs.stop().await;
    sent?;
    Ok(notifier.emails())
}

fn to<'a>(emails: &'a [RenderedEmail], address: &str) -> Result<&'a RenderedEmail> {
    emails
        .iter()
        .find(|email| email.to == address)
        .with_context(|| format!("no email to {address}"))
}
