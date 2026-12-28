use std::collections::{BTreeMap, HashMap};
use std::slice::from_ref;
use std::sync::{Arc, PoisonError};

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use lorebay_core::{Actor, ActorChannel, ActorKind, Event};
use lorebay_messages::{AccountLanguage, Catalog, Catalogs, File, Locale, message};
use lorebay_notifications::{
    Category, CurrentNotification, DeliveryState, EmailPace, EmailRule, Fields, NotificationClass,
    NotificationFacts, NotificationType, RenderContext, RenderedEmail, RenderedText, TypeHandler,
    TypeRegistry, list_deliveries,
};
use serde_json::Map;
use uuid::Uuid;

use super::delivery::queue_mail;
use super::helpers::{
    AT, CapturingNotifier, TestClock, TestDatabase, moment, run_worker, seed_directory, until,
    with_database, worker_settings,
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
