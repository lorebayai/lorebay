use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::future::Future;
use std::sync::Arc;

use chrono::{DateTime, Utc};
use futures_util::future::{BoxFuture, FutureExt, Shared};
use jiff::tz::TimeZone;
use lorebay_database::Database;
use lorebay_messages::{AccountLanguage, Value as MessageValue};
use sea_orm::ActiveEnum;
use uuid::Uuid;

use crate::delivery::{
    ACCOUNT_RECIPIENT, BATCHED_PURPOSE, DIGEST_PURPOSE, NOTICE_PURPOSE, REMINDER_PURPOSE,
    REQUEST_PURPOSE,
};
use crate::entity::notification_delivery::Model;
use crate::preferences::preferences_for_accounts;
use crate::types::{REMOVED_FROM_ORG, SPACES_ARCHIVED};
use crate::zone::require_time_zone;
use crate::{
    AccountEmailRead, AccountEmailState, AccountStop, Category, Choice, CurrentNotification,
    DeliverySettings, EmailClass, EmailLookup, NotificationCandidate, NotificationFacts,
    NotificationPreferences, NotificationReadKind, NotificationReader, NotificationSource,
};

use super::claim::{Reason, Resolution};

type Cached<T> = Shared<BoxFuture<'static, Arc<T>>>;
type AccountRead<T> = Cached<Option<HashMap<Uuid, T>>>;
type KeptRead = Cached<Option<HashMap<Uuid, BTreeMap<Uuid, MessageValue>>>>;
struct ScopedRead {
    reader: NotificationReader,
    current: AccountRead<CurrentNotification>,
    kept: KeptRead,
}

pub(super) struct BatchReads {
    preferences: AccountRead<NotificationPreferences>,
    statuses: AccountRead<AccountEmailState>,
    addresses: AccountRead<AccountEmailState>,
    stops: AccountRead<AccountStop>,
    zones: AccountRead<String>,
    languages: AccountRead<AccountLanguage>,
    scoped: Vec<ScopedRead>,
    archive_paths: AccountRead<(Uuid, String)>,
}

impl BatchReads {
    pub(super) fn new(database: &Database, settings: &DeliverySettings, rows: &[Model]) -> Self {
        let accounts: Vec<_> = rows
            .iter()
            .filter(|row| row.recipient_kind == ACCOUNT_RECIPIENT)
            .collect();
        let db = database.clone();
        let categories = distinct_accounts(
            accounts
                .iter()
                .copied()
                .filter(|row| row.class == "activity"),
        );
        let preferences = cached(async move {
            if categories.is_empty() {
                return Some(HashMap::new());
            }
            preferences_for_accounts(db.connection(), &categories)
                .await
                .ok()
        });
        let directory = settings.directory.clone();
        let stop_accounts = distinct_accounts(accounts.iter().copied());
        let stops = cached(async move {
            if stop_accounts.is_empty() {
                return Some(HashMap::new());
            }
            directory.account_stops(&stop_accounts).await.ok()
        });
        let directory = settings.directory.clone();
        let zone_accounts = distinct_accounts(accounts.iter().copied());
        let zones = cached(async move {
            if zone_accounts.is_empty() {
                return Some(HashMap::new());
            }
            directory.time_zones(&zone_accounts).await.ok()
        });
        let scoped = scoped_reads(settings, &accounts);
        Self {
            preferences,
            statuses: email_accounts(settings, &accounts, EmailLookup::Status),
            addresses: email_accounts(settings, &accounts, EmailLookup::VerifiedAddress),
            stops,
            zones,
            languages: account_languages(settings, &accounts),
            archive_paths: archive_paths(settings, &accounts, &scoped),
            scoped,
        }
    }

    /// Skips the mail a stop holds back, and answers when a restarted account last started.
    pub(super) async fn stop(&self, row: &Model) -> Result<Option<DateTime<Utc>>, Resolution> {
        if row.recipient_kind != ACCOUNT_RECIPIENT {
            return Ok(None);
        }
        let stops = self.stops.clone().await;
        let stops = stops
            .as_ref()
            .as_ref()
            .ok_or_else(Resolution::unavailable)?;
        let Some(stop) = stops.get(&row.recipient_id) else {
            return Ok(None);
        };
        // A security notice with no tenant is about the account itself, not one of its orgs.
        let always_sent = row.type_key == REMOVED_FROM_ORG
            || (row.class == EmailClass::Security.to_value() && row.tenant_id.is_none());
        let due = row.due_at.to_utc();
        let (restarted, held) = match *stop {
            AccountStop::Stopped => (None, true),
            // A digest due at the restart would cover no time at all.
            AccountStop::Restarted { at } if row.purpose == DIGEST_PURPOSE => (Some(at), due <= at),
            AccountStop::Restarted { at } => (Some(at), due < at),
        };
        if held && !always_sent {
            return Err(Resolution::Skipped(Reason::AccountStopped));
        }
        Ok(restarted)
    }

    pub(super) async fn category(
        &self,
        account: Uuid,
        category: Category,
    ) -> Result<(), Resolution> {
        let preferences = self.preferences.clone().await;
        let preferences = preferences
            .as_ref()
            .as_ref()
            .ok_or_else(Resolution::unavailable)?;
        if preferences
            .get(&account)
            .is_some_and(|choices| choices.choice(category) == Choice::Off)
        {
            return Err(Resolution::Skipped(Reason::CategoryOff));
        }
        Ok(())
    }

    pub(super) async fn address(&self, row: &Model) -> Result<String, Resolution> {
        let requested = if row.address.is_some() {
            self.statuses.clone().await
        } else {
            self.addresses.clone().await
        };
        let state = requested
            .as_ref()
            .as_ref()
            .and_then(|answers| answers.get(&row.recipient_id));
        match (&row.address, state) {
            (_, Some(AccountEmailState::Deleting | AccountEmailState::Gone)) => {
                Err(Resolution::failed(Reason::NoAccount))
            }
            (Some(prior), Some(AccountEmailState::Active)) if valid_address(prior) => {
                Ok(prior.clone())
            }
            (Some(_), Some(AccountEmailState::Active))
            | (None, Some(AccountEmailState::Unverified)) => {
                Err(Resolution::failed(Reason::NoVerifiedEmail))
            }
            (None, Some(AccountEmailState::Verified { address })) if valid_address(address) => {
                Ok(address.clone())
            }
            _ => Err(Resolution::unavailable()),
        }
    }

    pub(super) async fn zone(&self, account: Uuid) -> Result<TimeZone, Resolution> {
        let zones = self.zones.clone().await;
        let name = zones
            .as_ref()
            .as_ref()
            .and_then(|zones| zones.get(&account));
        require_time_zone(name.map(String::as_str)).map_err(|_| Resolution::unavailable())
    }

    /// An account the read omits has chosen no language and had none detected.
    pub(super) async fn language(&self, account: Uuid) -> Result<AccountLanguage, Resolution> {
        let languages = self.languages.clone().await;
        let languages = languages
            .as_ref()
            .as_ref()
            .ok_or_else(Resolution::unavailable)?;
        Ok(languages.get(&account).copied().unwrap_or_default())
    }

    pub(super) async fn facts(&self, row: &Model) -> Result<NotificationFacts, Resolution> {
        let scoped = self
            .scoped
            .iter()
            .find(|scoped| scoped.reader == reader(row))
            .ok_or_else(Resolution::unavailable)?;
        let current = scoped.current.clone().await;
        match current
            .as_ref()
            .as_ref()
            .and_then(|facts| facts.get(&row.id))
        {
            Some(CurrentNotification::Ready(facts)) => Ok(facts.clone()),
            Some(CurrentNotification::Denied) => Err(Resolution::Skipped(Reason::NoAccess)),
            Some(CurrentNotification::Resolved)
                if matches!(
                    row.purpose.as_str(),
                    REQUEST_PURPOSE | REMINDER_PURPOSE | BATCHED_PURPOSE
                ) =>
            {
                Err(Resolution::Skipped(Reason::Resolved))
            }
            _ => Err(Resolution::unavailable()),
        }
    }

    pub(super) async fn archive_path(
        &self,
        row: &Model,
    ) -> Result<Option<(Uuid, String)>, Resolution> {
        if row.type_key != SPACES_ARCHIVED {
            return Ok(None);
        }
        let paths = self.archive_paths.clone().await;
        let paths = paths
            .as_ref()
            .as_ref()
            .ok_or_else(Resolution::unavailable)?;
        Ok(paths.get(&row.id).cloned())
    }

    pub(super) async fn kept(
        &self,
        row: &Model,
    ) -> Result<Option<BTreeMap<Uuid, MessageValue>>, Resolution> {
        let Some(event_id) = row.event_id else {
            return Ok(None);
        };
        let scoped = self
            .scoped
            .iter()
            .find(|scoped| scoped.reader == reader(row))
            .ok_or_else(Resolution::unavailable)?;
        let kept = scoped.kept.clone().await;
        let kept = kept.as_ref().as_ref().ok_or_else(Resolution::unavailable)?;
        Ok(kept.get(&event_id).cloned())
    }
}

pub(super) fn reader(row: &Model) -> NotificationReader {
    NotificationReader {
        caller: None,
        account_id: row.recipient_id,
        tenant_id: row.tenant_id,
        person_id: row.person_id,
    }
}

fn cached<T: Send + Sync + 'static>(future: impl Future<Output = T> + Send + 'static) -> Cached<T> {
    future.map(Arc::new).boxed().shared()
}

fn distinct_accounts<'a>(rows: impl Iterator<Item = &'a Model>) -> Vec<Uuid> {
    rows.map(|row| row.recipient_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

fn account_languages(settings: &DeliverySettings, rows: &[&Model]) -> AccountRead<AccountLanguage> {
    let accounts = distinct_accounts(rows.iter().copied());
    let directory = settings.directory.clone();
    cached(async move {
        if accounts.is_empty() {
            return Some(HashMap::new());
        }
        directory.languages(&accounts).await.ok()
    })
}

fn email_accounts(
    settings: &DeliverySettings,
    rows: &[&Model],
    lookup: EmailLookup,
) -> AccountRead<AccountEmailState> {
    let accounts = distinct_accounts(
        rows.iter()
            .copied()
            .filter(|row| row.address.is_some() == (lookup == EmailLookup::Status)),
    );
    let directory = settings.directory.clone();
    cached(async move {
        if accounts.is_empty() {
            return Some(HashMap::new());
        }
        let requests: Vec<_> = accounts
            .into_iter()
            .map(|account_id| AccountEmailRead { account_id, lookup })
            .collect();
        directory.email_accounts(&requests).await.ok()
    })
}

fn scoped_reads(settings: &DeliverySettings, rows: &[&Model]) -> Vec<ScopedRead> {
    let mut groups: Vec<(NotificationReader, Vec<NotificationCandidate>)> = Vec::new();
    for row in rows {
        let Some(candidate) = candidate(row) else {
            continue;
        };
        let scope = reader(row);
        if let Some((_, candidates)) = groups.iter_mut().find(|(reader, _)| *reader == scope) {
            candidates.push(candidate);
        } else {
            groups.push((scope, vec![candidate]));
        }
    }
    groups
        .into_iter()
        .map(|(scope, candidates)| {
            let kept = kept_read(settings, scope.clone(), &candidates);
            let directory = settings.directory.clone();
            let read_scope = scope.clone();
            let current = cached(async move {
                directory
                    .read_notifications(&read_scope, &candidates)
                    .await
                    .ok()
            });
            ScopedRead {
                reader: scope,
                current,
                kept,
            }
        })
        .collect()
}

fn archive_paths(
    settings: &DeliverySettings,
    rows: &[&Model],
    scopes: &[ScopedRead],
) -> AccountRead<(Uuid, String)> {
    let candidates: Vec<_> = rows
        .iter()
        .filter(|row| row.type_key == SPACES_ARCHIVED && row.purpose == NOTICE_PURPOSE)
        .filter_map(|row| {
            let scope = scopes.iter().find(|scope| scope.reader == reader(row))?;
            Some((row.id, row.space_id?, scope.current.clone()))
        })
        .collect();
    let directory = settings.directory.clone();
    cached(async move {
        let mut authorized = Vec::new();
        for (id, space, read) in candidates {
            let current = read.await;
            if matches!(
                current.as_ref().as_ref().and_then(|results| results.get(&id)),
                Some(CurrentNotification::Ready(facts)) if facts.names.contains_key(&space)
            ) {
                authorized.push((id, space));
            }
        }
        if authorized.is_empty() {
            return Some(HashMap::new());
        }
        let spaces: BTreeSet<_> = authorized.iter().map(|&(_, space)| space).collect();
        let paths = directory
            .space_paths(&spaces.into_iter().collect::<Vec<_>>())
            .await
            .ok()?;
        Some(
            authorized
                .into_iter()
                .filter_map(|(id, space)| Some((id, (space, paths.get(&space)?.clone()))))
                .collect(),
        )
    })
}

fn kept_read(
    settings: &DeliverySettings,
    scope: NotificationReader,
    candidates: &[NotificationCandidate],
) -> KeptRead {
    let events: Vec<_> = candidates
        .iter()
        .filter_map(|candidate| match candidate.source {
            NotificationSource::Event { id, .. } => Some(id),
            NotificationSource::Slot { .. } => None,
        })
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let directory = settings.directory.clone();
    cached(async move {
        if events.is_empty() {
            return Some(HashMap::new());
        }
        directory.moment_facts(&scope, &events).await.ok()
    })
}

fn candidate(row: &Model) -> Option<NotificationCandidate> {
    let kind = match row.purpose.as_str() {
        NOTICE_PURPOSE | DIGEST_PURPOSE => NotificationReadKind::Notice,
        BATCHED_PURPOSE | REMINDER_PURPOSE | REQUEST_PURPOSE => NotificationReadKind::Request,
        _ => return None,
    };
    let source = if let Some(id) = row.event_id {
        NotificationSource::Event {
            id,
            kind: row.event_kind.clone(),
            schema_version: row.event_schema_version,
        }
    } else {
        NotificationSource::Slot {
            at: row.slot_at?.to_utc(),
        }
    };
    let refs = row
        .object_refs
        .clone()
        .map(serde_json::from_value)
        .transpose()
        .ok()?
        .unwrap_or_default();
    Some(NotificationCandidate {
        id: row.id,
        source,
        type_key: row.type_key.clone(),
        kind,
        refs,
        space_id: row.space_id,
        agent_id: row.agent_id,
    })
}

pub(super) fn valid_address(address: &str) -> bool {
    !address.trim().is_empty() && !address.chars().any(char::is_control)
}
