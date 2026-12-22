use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use lorebay_core::{
    Caller, LibraryState, PREVIEWS_SURFACE, PreviewError, PreviewVersion, read_preview_versions,
    require_preview_browser,
};
use lorebay_database::Database;
use lorebay_storage::{Scope, ScopeKind, StorageError, covering_tombstones};
use lorebay_types::{Bases, Clock, Parts};
use lorebay_web_api::{
    GrantPurpose, GrantRefusal, GrantRequest, IssueItem, IssuedGrant, RenewItem,
};
use sea_orm::Set;
use sea_orm::prelude::DateTimeUtc;
use url::Url;
use uuid::Uuid;

pub(crate) use purge::preview_grant_purge_functions;
pub(crate) use token::{GrantFields, PreviewGrantKeys};

use crate::entity::preview_grant::{ActiveModel, Model};
use crate::repository::PreviewGrantRepository;

mod purge;
mod token;

const GRANT_LIFETIME: Duration = Duration::from_secs(60);

#[derive(Clone)]
pub(crate) struct PreviewGrants {
    library: LibraryState,
    database: Database,
    clock: Arc<dyn Clock>,
    keys: Option<PreviewGrantKeys>,
    base: Url,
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
        Ok(Self {
            library,
            database: parts.get::<Database>().context("missing Database")?,
            clock: parts.get::<Arc<dyn Clock>>().context("missing Clock")?,
            keys,
            base: bases.previews.unwrap_or(bases.web),
        })
    }

    pub(crate) async fn issue(
        &self,
        caller: &Caller,
        namespace: &str,
        items: &[GrantRequest],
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
        let slots = initial_issue_slots(items, versions)?;
        if !slots
            .iter()
            .any(|slot| matches!(slot, IssueSlot::Pending(_)))
        {
            return Ok(slots
                .into_iter()
                .filter_map(|slot| match slot {
                    IssueSlot::Refused(refusal) => Some(IssueItem::Refused(refusal)),
                    IssueSlot::Pending(_) => None,
                })
                .collect());
        }
        let (granted, expires_utc) = self.insert_grants(ids, slots).await?;
        Ok(render_issued(keys, &self.base, ids, (granted, expires_utc)))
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
        let mut candidates = matching_candidates(keys, ids, &parsed, &rows);
        let version_strings: Vec<_> = candidates
            .iter()
            .flatten()
            .map(|(_, version_id)| version_id.to_string())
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
        let renew_ids = filter_live_candidates(&mut candidates, checked);
        if renew_ids.is_empty() {
            return Ok(vec![RenewItem::Refused; tokens.len()]);
        }
        let (renewed, expires_utc) = self.commit_renewals(ids.tenant_id, &renew_ids).await?;
        Ok(candidates
            .into_iter()
            .map(|slot| match slot {
                Some((id, _)) if renewed.contains(&id) => RenewItem::Renewed(expires_utc),
                _ => RenewItem::Refused,
            })
            .collect())
    }

    fn keys(&self) -> Result<&PreviewGrantKeys, PreviewError> {
        self.keys
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("previews.grant_key is not set").into())
    }

    async fn insert_grants(
        &self,
        ids: CallerIds,
        slots: Vec<IssueSlot>,
    ) -> Result<(Vec<SlotResult>, DateTimeUtc), PreviewError> {
        let scopes = issue_scopes(ids.account_id, &slots);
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
                    build_grant_models(ids, slots, &erased, (now_utc, expires_utc));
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
            .await
            .map_err(|error| anyhow::Error::from(StorageError::Other(error.into())))?;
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

enum IssueSlot {
    Pending(Box<PendingIssue>),
    Refused(GrantRefusal),
}

struct PendingIssue {
    version: PreviewVersion,
    purpose: GrantPurpose,
}

enum SlotResult {
    Granted(Uuid, Box<PreviewVersion>, GrantPurpose),
    Refused(GrantRefusal),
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

fn initial_issue_slots(
    items: &[GrantRequest],
    versions: Vec<Option<PreviewVersion>>,
) -> Result<Vec<IssueSlot>, PreviewError> {
    let mut slots = Vec::with_capacity(items.len());
    for (item, version) in items.iter().zip(versions) {
        let Some(version) = version else {
            slots.push(IssueSlot::Refused(GrantRefusal::NotFound));
            continue;
        };
        if item.purpose != GrantPurpose::Rendition || !version.takes_rendition {
            slots.push(IssueSlot::Refused(GrantRefusal::PurposeNotOffered));
            continue;
        }
        if version.preview.is_none() {
            return Err(anyhow::anyhow!("missing preview state").into());
        }
        slots.push(IssueSlot::Pending(Box::new(PendingIssue {
            version,
            purpose: item.purpose,
        })));
    }
    Ok(slots)
}

fn issue_scopes(account_id: Uuid, slots: &[IssueSlot]) -> Vec<Scope> {
    let mut scopes = vec![Scope {
        kind: ScopeKind::Account,
        id: account_id,
    }];
    for slot in slots {
        if let IssueSlot::Pending(pending) = slot {
            scopes.extend(version_scopes(&pending.version));
        }
    }
    scopes
}

fn version_scopes(version: &PreviewVersion) -> [Scope; 5] {
    [
        Scope {
            kind: ScopeKind::Tenant,
            id: version.tenant_id,
        },
        Scope {
            kind: ScopeKind::Space,
            id: version.space_id,
        },
        Scope {
            kind: ScopeKind::Record,
            id: version.task_id,
        },
        Scope {
            kind: ScopeKind::File,
            id: version.file_id,
        },
        Scope {
            kind: ScopeKind::Version,
            id: version.version_id,
        },
    ]
}

fn build_grant_models(
    ids: CallerIds,
    slots: Vec<IssueSlot>,
    erased: &HashSet<Scope>,
    (now_utc, expires_utc): (DateTimeUtc, DateTimeUtc),
) -> (Vec<SlotResult>, Vec<ActiveModel>) {
    let account_erased = erased.contains(&Scope {
        kind: ScopeKind::Account,
        id: ids.account_id,
    });
    let now = now_utc.fixed_offset();
    let expires = expires_utc.fixed_offset();
    let mut results = Vec::with_capacity(slots.len());
    let mut models = Vec::new();
    for slot in slots {
        let IssueSlot::Pending(pending) = slot else {
            if let IssueSlot::Refused(refusal) = slot {
                results.push(SlotResult::Refused(refusal));
            }
            continue;
        };
        if account_erased
            || version_scopes(&pending.version)
                .into_iter()
                .any(|scope| erased.contains(&scope))
        {
            results.push(SlotResult::Refused(GrantRefusal::NotFound));
            continue;
        }
        let id = Uuid::now_v7();
        models.push(ActiveModel {
            id: Set(id),
            tenant_id: Set(pending.version.tenant_id),
            space_id: Set(pending.version.space_id),
            task_id: Set(pending.version.task_id),
            file_id: Set(pending.version.file_id),
            version_id: Set(pending.version.version_id),
            person_id: Set(ids.person_id),
            person_sign_in_id: Set(ids.person_sign_in_id),
            account_id: Set(ids.account_id),
            purpose: Set(pending.purpose.name().to_owned()),
            created_at: Set(now),
            updated_at: Set(now),
            expires_at: Set(expires),
        });
        results.push(SlotResult::Granted(
            id,
            Box::new(pending.version),
            pending.purpose,
        ));
    }
    (results, models)
}

fn render_issued(
    keys: &PreviewGrantKeys,
    base: &Url,
    ids: CallerIds,
    (slots, expires_at): (Vec<SlotResult>, DateTimeUtc),
) -> Vec<IssueItem> {
    slots
        .into_iter()
        .map(|slot| match slot {
            SlotResult::Refused(refusal) => IssueItem::Refused(refusal),
            SlotResult::Granted(id, version, purpose) => {
                let token = keys.sign(&GrantFields {
                    id,
                    person_id: ids.person_id,
                    person_sign_in_id: ids.person_sign_in_id,
                    version_id: version.version_id,
                    purpose: purpose.name(),
                });
                let address = format!("{base}previews/{token}/");
                let Some(preview) = version.preview else {
                    return IssueItem::Refused(GrantRefusal::NotFound);
                };
                IssueItem::Grant(IssuedGrant {
                    token,
                    address,
                    expires_at,
                    preview,
                })
            }
        })
        .collect()
}

fn matching_candidates(
    keys: &PreviewGrantKeys,
    ids: CallerIds,
    parsed: &[Option<(Uuid, [u8; 32])>],
    rows: &HashMap<Uuid, Model>,
) -> Vec<Option<(Uuid, Uuid)>> {
    parsed
        .iter()
        .map(|entry| {
            let (id, mac) = (*entry)?;
            let row = rows.get(&id)?;
            if row.person_id != ids.person_id
                || row.person_sign_in_id != ids.person_sign_in_id
                || row.purpose != GrantPurpose::Rendition.name()
            {
                return None;
            }
            let fields = GrantFields {
                id: row.id,
                person_id: row.person_id,
                person_sign_in_id: row.person_sign_in_id,
                version_id: row.version_id,
                purpose: &row.purpose,
            };
            keys.verify(&fields, &mac).then_some((id, row.version_id))
        })
        .collect()
}

fn filter_live_candidates(
    candidates: &mut [Option<(Uuid, Uuid)>],
    checked: Vec<Option<PreviewVersion>>,
) -> Vec<Uuid> {
    let mut checked = checked.into_iter();
    let mut renew_ids = Vec::new();
    for slot in candidates {
        if let Some((id, _)) = *slot {
            let live = checked
                .next()
                .flatten()
                .is_some_and(|version| version.takes_rendition);
            if live {
                renew_ids.push(id);
            } else {
                *slot = None;
            }
        }
    }
    renew_ids.sort_unstable();
    renew_ids.dedup();
    renew_ids
}
