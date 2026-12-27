use std::collections::{HashMap, HashSet};
use std::ops::RangeInclusive;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use aws_lc_rs::constant_time::verify_slices_are_equal;
use lorebay_auth::{BrowserSessionIds, browser_session_caller};
use lorebay_core::{
    Caller, FilePreview, LibraryState, PREVIEWS_SURFACE, PreviewError, PreviewVersion,
    RICH_PREVIEWS_SURFACE, random_secret_hex, read_preview_tab, read_preview_versions,
    require_preview_browser,
};
use lorebay_database::Database;
use lorebay_storage::{Scope, ScopeKind, StorageError, covering_tombstones};
use lorebay_types::{Bases, Clock, Parts, Secret, sha256_hex};
use lorebay_web_api::{
    ClientHints, GrantPurpose, GrantRefusal, GrantRequest, IssueItem, IssuedGrant, OpenedGrant,
    OpenedTab, RenewItem, live_scripts_on,
};
use sea_orm::Set;
use sea_orm::prelude::DateTimeUtc;
use url::Url;
use uuid::Uuid;

pub(crate) use purge::preview_grant_purge_functions;
pub(crate) use retention::PreviewGrantRetentionJob;
pub(crate) use token::{GrantFields, PreviewGrantKeys};

use crate::entity::preview_grant::{ActiveModel, Model};
use crate::repository::PreviewGrantRepository;

mod purge;
mod retention;
mod token;

const GRANT_LIFETIME: Duration = Duration::from_secs(60);
// A tab's next renewal must come before the grant its last one extended lapses.
pub(crate) const TAB_RENEWED_EVERY_RANGE: RangeInclusive<Duration> =
    Duration::from_secs(1)..=GRANT_LIFETIME.saturating_sub(Duration::from_secs(1));
pub(crate) const DEFAULT_TAB_RENEWED_EVERY: Duration = Duration::from_secs(30);

/// The checked `previews.tab_renewed_every`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct TabRenewedEvery(pub(crate) Duration);

#[derive(Clone)]
pub(crate) struct PreviewGrants {
    library: LibraryState,
    database: Database,
    clock: Arc<dyn Clock>,
    keys: Option<PreviewGrantKeys>,
    base: Url,
    has_preview_base: bool,
    /// `sign_in.browser_idle`, after which a tab's browser session opens no preview.
    browser_idle: Duration,
}

impl PreviewGrants {
    pub(crate) fn new(parts: &Parts) -> Result<Self> {
        let library = parts
            .get::<LibraryState>()
            .context("missing LibraryState")?;
        let keys = parts
            .get::<Option<PreviewGrantKeys>>()
            .context("missing PreviewGrantKeys")?;
        if keys.is_none() && library.settings().released.contains(PREVIEWS_SURFACE) {
            tracing::error!("previews.grant_key is not set; preview grants are not issued");
        }
        let bases = parts.get::<Bases>().context("missing Bases")?;
        let has_preview_base = bases.previews.is_some();
        let identity = parts
            .get::<lorebay_auth::Settings>()
            .context("missing auth Settings")?;
        Ok(Self {
            browser_idle: identity.browser_idle,
            library,
            database: parts.get::<Database>().context("missing Database")?,
            clock: parts.get::<Arc<dyn Clock>>().context("missing Clock")?,
            keys,
            base: bases.previews.unwrap_or(bases.web),
            has_preview_base,
        })
    }

    pub(crate) async fn issue(
        &self,
        caller: &Caller,
        namespace: &str,
        items: &[GrantRequest],
        hints: Option<&ClientHints>,
    ) -> Result<Vec<IssueItem>, PreviewError> {
        require_preview_browser(&self.library, caller)?;
        let keys = self.keys()?;
        let ids = caller_ids(caller)?;
        let version_ids: Vec<_> = items.iter().map(|item| item.version_id.as_str()).collect();
        let versions = read_preview_versions(
            &self.library,
            caller,
            (namespace, "issue_preview_grants"),
            &version_ids,
            true,
        )
        .await?;
        let slots = initial_issue_slots(items, versions, self.offer())?;
        if slots.iter().all(Result::is_err) {
            return Ok(slots
                .into_iter()
                .filter_map(Result::err)
                .map(IssueItem::Refused)
                .collect());
        }
        let (settled, expires_at) = self.insert_grants(ids, slots).await?;
        let frame_scripts = if live_scripts_on(
            self.has_preview_base,
            hints.and_then(|hints| hints.ua.as_deref()),
            hints.and_then(|hints| hints.ua_platform.as_deref()),
        ) {
            "on"
        } else {
            "off"
        };
        Ok(settled
            .into_iter()
            .map(|slot| match slot {
                Err(refusal) => IssueItem::Refused(refusal),
                Ok((id, version_id, purpose, preview, tab_key)) => {
                    let token = keys.sign(&GrantFields {
                        id,
                        person_id: ids.person_id,
                        person_sign_in_id: ids.person_sign_in_id,
                        version_id,
                        purpose: purpose.name(),
                    });
                    IssueItem::Grant(IssuedGrant {
                        address: format!("{}previews/{token}/", self.base),
                        token,
                        expires_at,
                        preview,
                        scripts: (purpose == GrantPurpose::Frame).then_some(frame_scripts),
                        tab_key,
                    })
                }
            })
            .collect())
    }

    pub(crate) async fn renew(
        &self,
        caller: &Caller,
        namespace: &str,
        tokens: &[String],
    ) -> Result<Vec<RenewItem>, PreviewError> {
        require_preview_browser(&self.library, caller)?;
        let keys = self.keys()?;
        let ids = caller_ids(caller)?;
        let parsed: Vec<_> = tokens
            .iter()
            .map(|token| PreviewGrantKeys::parse(token))
            .collect();
        let rows = self.load_grant_rows(ids.tenant_id, &parsed).await?;
        let candidates = matching_candidates(keys, ids, &parsed, &rows);
        let version_strings: Vec<_> = candidates
            .iter()
            .flatten()
            .map(|(_, version_id, _)| version_id.to_string())
            .collect();
        let version_refs: Vec<_> = version_strings.iter().map(String::as_str).collect();
        let checked = read_preview_versions(
            &self.library,
            caller,
            (namespace, "renew_preview_grants"),
            &version_refs,
            false,
        )
        .await?;
        let offer = self.offer();
        let mut renew_ids: Vec<_> = candidates
            .iter()
            .flatten()
            .zip(checked)
            .filter_map(|((id, _, purpose), version)| {
                version
                    .filter(|version| purpose_offered(*purpose, version, offer))
                    .map(|_| *id)
            })
            .collect();
        renew_ids.sort_unstable();
        renew_ids.dedup();
        if renew_ids.is_empty() {
            return Ok(vec![RenewItem::Refused; tokens.len()]);
        }
        let (renewed, expires_utc) = self.commit_renewals(ids.tenant_id, &renew_ids).await?;
        Ok(candidates
            .into_iter()
            .map(|slot| match slot {
                Some((id, ..)) if renewed.contains(&id) => RenewItem::Renewed(expires_utc),
                _ => RenewItem::Refused,
            })
            .collect())
    }

    /// The grant a preview address stands for, or `None` when the token no longer opens one.
    pub(crate) async fn open(&self, token: &str) -> Result<Option<OpenedGrant>> {
        let Some(row) = self.verified_row(token).await? else {
            return Ok(None);
        };
        let now = DateTimeUtc::from(self.clock.now());
        if row.expires_at <= now {
            return Ok(None);
        }
        self.opened_row(&row).await
    }

    /// Opens a grant for the tab page, letting a lapsed `tab` grant through past its expiry.
    pub(crate) async fn open_tab(&self, token: &str) -> Result<Option<OpenedTab>> {
        let Some(row) = self.verified_row(token).await? else {
            return Ok(None);
        };
        let now = DateTimeUtc::from(self.clock.now());
        let lapsed = row.expires_at <= now;
        if lapsed && row.purpose != GrantPurpose::Tab.name() {
            return Ok(None);
        }
        let Some(grant) = self.opened_row(&row).await? else {
            return Ok(None);
        };
        Ok(Some(
            OpenedTab::builder().grant(grant).lapsed(lapsed).build(),
        ))
    }

    /// Renews a `tab` grant using its tab key, reviving a lapsed grant after checking access.
    pub(crate) async fn renew_tab(
        &self,
        token: &str,
        tab_key: &str,
    ) -> Result<Option<DateTimeUtc>, PreviewError> {
        let Some(row) = self.verified_row(token).await? else {
            return Ok(None);
        };
        let Some(grant) = self.opened_row(&row).await? else {
            return Ok(None);
        };
        let Some(stored_hash) = row.tab_key_hash.as_deref() else {
            return Ok(None);
        };
        let actual_hash = sha256_hex(tab_key);
        if verify_slices_are_equal(stored_hash.as_bytes(), actual_hash.as_bytes()).is_err() {
            return Ok(None);
        }
        if grant.purpose != GrantPurpose::Tab {
            return Ok(None);
        }
        if read_preview_tab(&self.library, &grant.caller, grant.version_id)
            .await?
            .is_none()
        {
            return Ok(None);
        }
        let (renewed, expires_utc) = self.commit_renewals(row.tenant_id, &[row.id]).await?;
        Ok(renewed.contains(&row.id).then_some(expires_utc))
    }

    async fn verified_row(&self, token: &str) -> Result<Option<Model>> {
        let Some((keys, (id, mac))) = self.keys.as_ref().zip(PreviewGrantKeys::parse(token)) else {
            return Ok(None);
        };
        let row = PreviewGrantRepository::builder()
            .connection(self.database.connection())
            .build()
            .by_id(id)
            .await?;
        Ok(row.filter(|row| {
            keys.verify(&row.into(), &mac)
                && (row.purpose != GrantPurpose::Tab.name() || self.has_preview_base)
        }))
    }

    async fn opened_row(&self, row: &Model) -> Result<Option<OpenedGrant>> {
        let account = Scope {
            kind: ScopeKind::Account,
            id: row.account_id,
        };
        // A database restored from a backup can hold a deleted account's session until its purge.
        if !covering_tombstones(self.database.connection(), &[account])
            .await?
            .is_empty()
        {
            return Ok(None);
        }
        let session = BrowserSessionIds::builder()
            .session_id(row.person_sign_in_id)
            .account_id(row.account_id)
            .person_id(row.person_id)
            .tenant_id(row.tenant_id)
            .build();
        let clock = self.clock.as_ref();
        let caller =
            browser_session_caller(&self.database, clock, session, self.browser_idle).await?;
        let grant = caller.zip(GrantPurpose::parse(&row.purpose));
        Ok(grant.map(|(caller, purpose)| {
            OpenedGrant::builder()
                .caller(caller)
                .version_id(row.version_id)
                .purpose(purpose)
                .build()
        }))
    }

    fn keys(&self) -> Result<&PreviewGrantKeys, PreviewError> {
        self.keys
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("previews.grant_key is not set").into())
    }

    fn offer(&self) -> GrantOffer {
        GrantOffer {
            rich_released: self
                .library
                .settings()
                .released
                .contains(RICH_PREVIEWS_SURFACE),
            has_preview_base: self.has_preview_base,
        }
    }

    async fn insert_grants(
        &self,
        ids: CallerIds,
        slots: Vec<IssueSlot>,
    ) -> Result<(Vec<SettledGrant>, DateTimeUtc), PreviewError> {
        let mut scopes = vec![Scope {
            kind: ScopeKind::Account,
            id: ids.account_id,
        }];
        for (version, ..) in slots.iter().flatten() {
            scopes.extend(version_scopes(version));
        }
        let now = self.clock.now();
        let now_utc = DateTimeUtc::from(now);
        let expires_utc = DateTimeUtc::from(now + GRANT_LIFETIME);
        let settled = self
            .database
            .write_with_transaction_timeout(async |tx| {
                let erased: HashSet<Scope> = covering_tombstones(tx, &scopes)
                    .await?
                    .into_iter()
                    .map(|tombstone| tombstone.scope)
                    .collect();
                let (results, models) =
                    build_grant_models(ids, slots, &erased, (now_utc, expires_utc))?;
                if !models.is_empty() {
                    PreviewGrantRepository::builder()
                        .connection(tx)
                        .build()
                        .insert_many(models)
                        .await
                        .map_err(|error| StorageError::Other(error.into()))?;
                }
                Ok::<_, StorageError>(results)
            })
            .await
            .map_err(|error| anyhow::Error::from(StorageError::from(error)))?;
        Ok((settled, expires_utc))
    }

    async fn load_grant_rows(
        &self,
        tenant_id: Uuid,
        parsed: &[Option<(Uuid, [u8; 32])>],
    ) -> Result<HashMap<Uuid, Model>, PreviewError> {
        let mut distinct_ids: Vec<_> = parsed.iter().flatten().map(|(id, _)| *id).collect();
        distinct_ids.sort_unstable();
        distinct_ids.dedup();
        if distinct_ids.is_empty() {
            return Ok(HashMap::new());
        }
        let rows = PreviewGrantRepository::builder()
            .connection(self.database.connection())
            .build()
            .by_ids(tenant_id, &distinct_ids)
            .await?;
        Ok(rows.into_iter().map(|row| (row.id, row)).collect())
    }

    async fn commit_renewals(
        &self,
        tenant_id: Uuid,
        renew_ids: &[Uuid],
    ) -> Result<(HashSet<Uuid>, DateTimeUtc), PreviewError> {
        let now = self.clock.now();
        let now_utc = DateTimeUtc::from(now);
        let expires_utc = DateTimeUtc::from(now + GRANT_LIFETIME);
        let renewed = self
            .database
            .write_with_transaction_timeout(async |tx| {
                PreviewGrantRepository::builder()
                    .connection(tx)
                    .build()
                    .renew_many(
                        tenant_id,
                        renew_ids,
                        expires_utc.fixed_offset(),
                        now_utc.fixed_offset(),
                    )
                    .await
                    .map_err(|error| StorageError::Other(error.into()))
            })
            .await
            .map_err(|error| anyhow::Error::from(StorageError::from(error)))?;
        Ok((renewed, expires_utc))
    }
}

#[derive(Clone, Copy)]
struct CallerIds {
    person_id: Uuid,
    person_sign_in_id: Uuid,
    account_id: Uuid,
    tenant_id: Uuid,
}

fn caller_ids(caller: &Caller) -> Result<CallerIds, PreviewError> {
    let parse = |value: Option<&str>, name| -> Result<Uuid, anyhow::Error> {
        let raw = value.with_context(|| format!("missing {name}"))?;
        Uuid::parse_str(raw).with_context(|| format!("invalid {name}"))
    };
    Ok(CallerIds {
        person_id: parse(Some(caller.person_id()), "person_id")?,
        person_sign_in_id: parse(caller.person_sign_in_id.as_deref(), "person_sign_in_id")?,
        account_id: parse(caller.account_id.as_deref(), "account_id")?,
        tenant_id: parse(Some(caller.tenant_id.as_str()), "tenant_id")?,
    })
}

impl<'a> From<&'a Model> for GrantFields<'a> {
    fn from(row: &'a Model) -> Self {
        Self {
            id: row.id,
            person_id: row.person_id,
            person_sign_in_id: row.person_sign_in_id,
            version_id: row.version_id,
            purpose: &row.purpose,
        }
    }
}

#[derive(Clone, Copy)]
struct GrantOffer {
    rich_released: bool,
    has_preview_base: bool,
}

type IssueSlot = Result<(PreviewVersion, GrantPurpose, FilePreview), GrantRefusal>;
type SettledGrant = Result<
    (
        Uuid,
        Uuid,
        GrantPurpose,
        FilePreview,
        Option<Secret<String>>,
    ),
    GrantRefusal,
>;

fn initial_issue_slots(
    items: &[GrantRequest],
    versions: Vec<Option<PreviewVersion>>,
    offer: GrantOffer,
) -> Result<Vec<IssueSlot>, PreviewError> {
    let mut slots = Vec::with_capacity(items.len());
    for (item, version) in items.iter().zip(versions) {
        let Some(mut version) = version else {
            slots.push(Err(GrantRefusal::NotFound));
            continue;
        };
        if !purpose_offered(item.purpose, &version, offer) {
            slots.push(Err(GrantRefusal::PurposeNotOffered));
            continue;
        }
        let preview = version
            .preview
            .take()
            .ok_or_else(|| anyhow::anyhow!("missing preview state"))?;
        slots.push(Ok((version, item.purpose, preview)));
    }
    Ok(slots)
}

/// Whether an issue or a renewal may give `purpose` for the version.
fn purpose_offered(purpose: GrantPurpose, version: &PreviewVersion, offer: GrantOffer) -> bool {
    match purpose {
        GrantPurpose::Frame => offer.rich_released && version.takes_frame,
        GrantPurpose::Media => offer.rich_released && version.takes_media,
        GrantPurpose::Rendition => version.takes_rendition,
        GrantPurpose::Tab => offer.rich_released && offer.has_preview_base && version.takes_frame,
    }
}

fn version_scopes(version: &PreviewVersion) -> [Scope; 5] {
    [
        (ScopeKind::Tenant, version.tenant_id),
        (ScopeKind::Space, version.space_id),
        (ScopeKind::Record, version.record_id),
        (ScopeKind::File, version.file_id),
        (ScopeKind::Version, version.version_id),
    ]
    .map(|(kind, id)| Scope { kind, id })
}

fn build_grant_models(
    ids: CallerIds,
    slots: Vec<IssueSlot>,
    erased: &HashSet<Scope>,
    (now_utc, expires_utc): (DateTimeUtc, DateTimeUtc),
) -> Result<(Vec<SettledGrant>, Vec<ActiveModel>), StorageError> {
    let account_erased = erased.contains(&Scope {
        kind: ScopeKind::Account,
        id: ids.account_id,
    });
    let now = now_utc.fixed_offset();
    let expires = expires_utc.fixed_offset();
    let mut results = Vec::with_capacity(slots.len());
    let mut models = Vec::new();
    for slot in slots {
        let (version, purpose, preview) = match slot {
            Err(refusal) => {
                results.push(Err(refusal));
                continue;
            }
            Ok(slot) => slot,
        };
        if account_erased
            || version_scopes(&version)
                .into_iter()
                .any(|scope| erased.contains(&scope))
        {
            results.push(Err(GrantRefusal::NotFound));
            continue;
        }
        let (tab_key, tab_key_hash) = if purpose == GrantPurpose::Tab {
            let key = random_secret_hex().map_err(|error| StorageError::Other(error.into()))?;
            let hash = sha256_hex(key.expose());
            (Some(key), Some(hash))
        } else {
            (None, None)
        };
        let id = Uuid::now_v7();
        models.push(ActiveModel {
            id: Set(id),
            tenant_id: Set(version.tenant_id),
            space_id: Set(version.space_id),
            record_id: Set(version.record_id),
            file_id: Set(version.file_id),
            version_id: Set(version.version_id),
            person_id: Set(ids.person_id),
            person_sign_in_id: Set(ids.person_sign_in_id),
            account_id: Set(ids.account_id),
            purpose: Set(purpose.name().to_owned()),
            tab_key_hash: Set(tab_key_hash),
            created_at: Set(now),
            updated_at: Set(now),
            expires_at: Set(expires),
        });
        results.push(Ok((id, version.version_id, purpose, preview, tab_key)));
    }
    Ok((results, models))
}

fn matching_candidates(
    keys: &PreviewGrantKeys,
    ids: CallerIds,
    parsed: &[Option<(Uuid, [u8; 32])>],
    rows: &HashMap<Uuid, Model>,
) -> Vec<Option<(Uuid, Uuid, GrantPurpose)>> {
    parsed
        .iter()
        .map(|entry| {
            let (id, mac) = (*entry)?;
            let row = rows.get(&id)?;
            if row.person_id != ids.person_id || row.person_sign_in_id != ids.person_sign_in_id {
                return None;
            }
            let purpose = GrantPurpose::parse(&row.purpose)?;
            keys.verify(&row.into(), &mac)
                .then_some((id, row.version_id, purpose))
        })
        .collect()
}
