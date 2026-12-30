use std::collections::BTreeSet;

use super::knowledge_rebase::{EntrySnapshot, rebase_open_proposals, settle_error};
use lorebay_types::SortKey;
use sea_orm::{DatabaseTransaction, IntoActiveModel, Set};
use serde::Serialize;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::key::{KeyKind, format_key};
use super::knowledge::{
    BatchTasks, SpaceWriteLock, append_version, check_version, display_name_or_derived,
    knowledge_write_space_with_lock, latest, lock_swept_entry, locked_entry, locked_target,
    named_entry, next_version, require_live_entry,
};
use super::pagination::{cursor_binding, decode_keyset, encode_keyset};
use super::request_decide::{HoldAction, settle_held_voids};
use super::request_routing::holder_may_wait;
use super::space_access::{READ_ROLES, SpaceRole, check_space};
use super::stored::stored_time;
use super::time::now_millis;
use crate::entity::{space_knowledge, space_knowledge_proposal};
use crate::operation::{OperationAccess, object_refs};
use crate::repository::{
    KnowledgeProposalRepository, KnowledgeRepository, KnowledgeRuleRow, KnowledgeVersionRepository,
    MemberRepository, PersonRequestRepository, RequestHoldRepository, TaskRepository,
};
use crate::{
    CallTarget, Caller, KnowledgeChanges, KnowledgeEntry, KnowledgeError, KnowledgeTarget,
    KnowledgeWriteOutcome, LibraryState, Page, PageOptions, PersonRequestContent,
    VersionedKnowledgeTarget, Write, WriteOperation,
};

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RulesUsage {
    pub count: u64,
    pub share: u64,
    pub line: String,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KnowledgeRuleChange {
    pub entry: KnowledgeEntry,
    pub rules_before: RulesUsage,
    pub rules_after: RulesUsage,
    pub effect: String,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KnowledgeRuleListItem {
    pub id: String,
    pub key: String,
    pub short_link: Option<String>,
    pub path: String,
    pub name: String,
    pub share: u64,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KnowledgeRulesPage {
    pub usage: RulesUsage,
    pub notice: String,
    pub page: Page<KnowledgeRuleListItem>,
}

pub async fn list_knowledge_rules(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    options: PageOptions,
) -> Result<KnowledgeRulesPage, KnowledgeError> {
    options.validate(state.settings().core.pages.largest)?;
    state
        .run_read(
            caller,
            "list_knowledge_rules",
            CallTarget::Space(space),
            async |handle| {
                let space =
                    check_space(OperationAccess::Read(handle), caller, space, READ_ROLES).await?;
                caller.person()?;
                let space = space.space.id.to_string();
                let binding = cursor_binding(
                    format!("knowledge-rules:{}:{space}", caller.tenant_id),
                    1,
                    caller,
                );
                let after = match decode_keyset(
                    &binding,
                    options.cursor.as_deref(),
                    KnowledgeError::InvalidCursor,
                )? {
                    None => None,
                    Some(position) => match position.sort_key {
                        SortKey::Text(path) if !path.is_empty() => Some(path),
                        _ => return Err(KnowledgeError::InvalidCursor),
                    },
                };
                let repository = KnowledgeRepository::builder()
                    .connection(handle.transaction())
                    .build();
                let mut rows = repository
                    .rules(&space, after.as_deref(), options.page_size + 1)
                    .await?;
                let more = rows.len() > options.page_size as usize;
                rows.truncate(options.page_size as usize);
                let next_cursor = rows.last().filter(|_| more).map(|row| {
                    encode_keyset(&binding, SortKey::Text(row.position.clone()), row.id)
                });
                let (count, characters) = repository.rules_usage(&space).await?;
                let rules_limit = state.settings().core.texts.rules as u64;
                Ok(KnowledgeRulesPage {
                    usage: usage(count, characters, rules_limit),
                    notice: RULES_NOTICE.to_owned(),
                    page: Page {
                        items: rows
                            .into_iter()
                            .map(|row| listed_rule(row, state.settings(), rules_limit))
                            .collect::<Result<_, _>>()?,
                        next_cursor,
                    },
                })
            },
        )
        .await
}

pub async fn rule_knowledge(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    target: VersionedKnowledgeTarget,
    rule: bool,
) -> Result<KnowledgeWriteOutcome<KnowledgeRuleChange>, KnowledgeError> {
    write
        .begin_operation(
            caller,
            WriteOperation::RuleKnowledge,
            CallTarget::Space(space),
        )
        .await??;
    let lock = if rule {
        SpaceWriteLock::Exclusive
    } else {
        SpaceWriteLock::Share
    };
    let (space, role, entry) =
        lock_rule_target(write, caller, space, (&target.target, rule, lock)).await?;
    if role == SpaceRole::Contributor {
        let changes =
            KnowledgeChanges::new(None, super::DisplayNameChange::Keep, None, None, Some(rule))?;
        return super::person_requests::submit_in_space(
            write,
            caller,
            WriteOperation::RuleKnowledge,
            &space,
            PersonRequestContent::Change {
                target: locked_target(&entry, target.version)?,
                changes,
                rationale: None,
            },
        )
        .await
        .map(|submitted| KnowledgeWriteOutcome::Proposed(Box::new(submitted)));
    }
    check_version(&entry, target.version)?;
    let (count, used) = KnowledgeRepository::builder()
        .connection(write.transaction())
        .build()
        .rules_usage(&space)
        .await?;
    let rules_limit = write.state().settings().core.texts.rules as u64;
    let before = usage(count, used, rules_limit);
    let entry = if entry.rule == rule {
        write.finish_without_record();
        entry
    } else {
        save_mark(write, caller, entry, rule, used).await?
    };
    let (count, used) = KnowledgeRepository::builder()
        .connection(write.transaction())
        .build()
        .rules_usage(&space)
        .await?;
    let after = usage(count, used, rules_limit);
    let version = latest(write.transaction(), &entry).await?;
    let entry = named_entry((write.state(), caller), write.handle(), entry, version).await?;
    Ok(KnowledgeWriteOutcome::Direct(change(entry, before, after)))
}

async fn lock_rule_target(
    write: &Write<'_>,
    caller: &Caller,
    space: &str,
    (target, rule, lock): (&KnowledgeTarget, bool, SpaceWriteLock),
) -> Result<(String, SpaceRole, space_knowledge::Model), KnowledgeError> {
    let (space, role, entry) = knowledge_write_space_with_lock(
        write,
        caller,
        space,
        lock,
        async |transaction, id, role| {
            // Only a direct Rule turn-on reaches the pending batches.
            if !rule || role == SpaceRole::Contributor {
                return locked_entry(transaction, id, target).await;
            }
            lock_swept_entry(transaction, id, target, BatchTasks::Held).await
        },
    )
    .await?;
    let entry = require_live_entry(write, caller, entry).await?;
    Ok((space, role, entry))
}

/// Rebuilds a completed Rule write from the entry and usage currently visible to its caller.
pub async fn read_knowledge_rule_change(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    target: KnowledgeTarget,
) -> Result<KnowledgeRuleChange, KnowledgeError> {
    state
        .run_read(
            caller,
            "get_knowledge",
            CallTarget::Space(space),
            async |handle| {
                let space =
                    check_space(OperationAccess::Read(handle), caller, space, READ_ROLES).await?;
                caller.person()?;
                let repository = KnowledgeRepository::builder()
                    .connection(handle.transaction())
                    .build();
                let entry = repository
                    .target(&space.space.id.to_string(), &target, false)
                    .await?
                    .filter(|entry| entry.latest_version.is_some())
                    .ok_or(KnowledgeError::NotFound)?;
                let version = latest(handle.transaction(), &entry).await?;
                let (count, used) = repository.rules_usage(&space.space.id.to_string()).await?;
                let entry = named_entry((state, caller), handle, entry, version).await?;
                let rules_limit = state.settings().core.texts.rules as u64;
                let current = usage(count, used, rules_limit);
                Ok(change(entry, current.clone(), current))
            },
        )
        .await
}

pub(super) const RULE_STEP_UP_UNAVAILABLE_DETAIL: &str =
    "Rule changes can't be approved here yet. You can still decline this one.";

pub(super) fn is_rule_change(
    entry: &space_knowledge::Model,
    proposal: &space_knowledge_proposal::Model,
) -> bool {
    entry.rule || proposal.new_rule.is_some()
}

pub(super) async fn check_proposal_rules_limit(
    transaction: &DatabaseTransaction,
    entry: &space_knowledge::Model,
    new_rule: Option<bool>,
    new_content: Option<&str>,
    rules_limit: u64,
) -> Result<(), KnowledgeError> {
    let target_rule = new_rule.unwrap_or(entry.rule);
    if !target_rule {
        return Ok(());
    }
    let stored;
    let content = match new_content {
        Some(content) => content,
        None => {
            stored = KnowledgeVersionRepository::builder()
                .connection(transaction)
                .build()
                .last_content(&entry.id.to_string())
                .await?
                .content
                .ok_or_else(|| anyhow::anyhow!("A Rule needs an effective body"))?;
            &stored
        }
    };
    check_rules_limit(transaction, entry, true, content, rules_limit).await
}

pub(super) async fn check_rules_limit(
    transaction: &DatabaseTransaction,
    entry: &space_knowledge::Model,
    target_rule: bool,
    content: &str,
    rules_limit: u64,
) -> Result<(), KnowledgeError> {
    if !target_rule {
        return Ok(());
    }
    let (_, mut used) = KnowledgeRepository::builder()
        .connection(transaction)
        .build()
        .rules_usage(&entry.space_id.to_string())
        .await?;
    if entry.rule && entry.deleted_at.is_none() {
        let current = KnowledgeVersionRepository::builder()
            .connection(transaction)
            .build()
            .by_number(
                &entry.id.to_string(),
                entry.latest_version.ok_or(KnowledgeError::NotFound)?,
            )
            .await?;
        used -= u64::try_from(current.content.unwrap_or_default().chars().count())
            .map_err(anyhow::Error::from)?;
    }
    admit(
        used,
        u64::try_from(content.chars().count()).map_err(anyhow::Error::from)?,
        rules_limit,
    )
}

const RULES_NOTICE: &str = "Agents read these first. Lorebay can't force an agent to follow them.";

fn listed_rule(
    row: KnowledgeRuleRow,
    settings: &crate::LibrarySettings,
    rules_limit: u64,
) -> Result<KnowledgeRuleListItem, KnowledgeError> {
    let characters = u64::try_from(row.characters).map_err(anyhow::Error::from)?;
    Ok(KnowledgeRuleListItem {
        id: row.id.to_string(),
        key: format_key(KeyKind::Knowledge, row.number),
        short_link: super::short_links::short_link(
            settings,
            super::short_links::LinkKind::Knowledge,
            &row.link_token,
        ),
        name: display_name_or_derived(
            &row.path,
            row.display_name.as_deref(),
            row.derived_display_name.as_deref(),
        ),
        path: row.path,
        share: (characters * 100).div_ceil(rules_limit),
    })
}

async fn save_mark(
    write: &mut Write<'_>,
    caller: &Caller,
    entry: space_knowledge::Model,
    rule: bool,
    used: u64,
) -> Result<space_knowledge::Model, KnowledgeError> {
    let before = EntrySnapshot::read(write.transaction(), &entry).await?;
    let current = latest(write.transaction(), &entry).await?;
    let body = current
        .content
        .ok_or_else(|| anyhow::anyhow!("A Rule needs an effective body"))?;
    let rules_limit = write.state().settings().core.texts.rules as u64;
    if rule {
        admit(
            used,
            u64::try_from(body.chars().count()).map_err(anyhow::Error::from)?,
            rules_limit,
        )?;
    }
    let previous = entry.rule;
    let mut model = entry.into_active_model();
    model.rule = Set(rule);
    model.latest_version = Set(Some(
        next_version(write.transaction(), *model.id.as_ref()).await?,
    ));
    model.updated_at = Set(stored_time(now_millis()?)?);
    let entry = KnowledgeRepository::builder()
        .connection(write.transaction())
        .build()
        .update(model)
        .await?;
    let version = append_version(
        write.transaction(),
        caller,
        &entry,
        Some((
            current
                .summary
                .ok_or_else(|| anyhow::anyhow!("A Rule needs a summary"))?,
            body,
        )),
        (None, None),
    )
    .await?;
    if rule && !previous {
        pass_pending_rule_parents(write, &caller.tenant_id, &entry, None).await?;
    }
    let operation = WriteOperation::RuleKnowledge;
    rebase_open_proposals(write, caller, operation, (&entry, &before), None).await?;
    let mut refs = object_refs("knowledge", entry.id, Some(entry.space_id));
    refs.version = entry.latest_version;
    write.record_metadata(
        WriteOperation::RuleKnowledge,
        &caller.tenant_id,
        vec![refs],
        [
            ("before".to_owned(), serde_json::json!({"rule":previous})),
            ("after".to_owned(), serde_json::json!({"rule":rule})),
            ("version_id".into(), serde_json::json!(version.id)),
        ]
        .into(),
    );
    Ok(entry)
}

pub(super) async fn pass_pending_rule_parents(
    write: &mut Write<'_>,
    tenant: &str,
    entry: &space_knowledge::Model,
    exclude_parent: Option<Uuid>,
) -> Result<(), KnowledgeError> {
    let mut ids = KnowledgeProposalRepository::builder()
        .connection(write.transaction())
        .build()
        .pending_parent_ids_for_entry(entry.id)
        .await?;
    ids.extend(
        RequestHoldRepository::builder()
            .connection(write.transaction())
            .build()
            .held_void_parent_ids_for_entry(entry.id, None)
            .await?,
    );
    if let Some(exclude) = exclude_parent {
        ids.retain(|id| *id != exclude);
    }
    if ids.is_empty() {
        return Ok(());
    }
    let requests = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build();
    let task_ids: Vec<Uuid> = requests
        .by_ids(&ids)
        .await?
        .into_iter()
        .filter_map(|row| row.from_task_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    TaskRepository::builder()
        .connection(write.transaction())
        .build()
        .share_ids(&task_ids)
        .await?;
    let mut parents = requests.locked_ids(&ids).await?;
    let roster = MemberRepository::builder()
        .connection(write.transaction())
        .build()
        .active_in_space(tenant, &entry.space_id.to_string())
        .await?;
    settle_held_voids(write, &mut parents, |row, hold| {
        if holder_may_wait(row, &roster, hold, true) {
            HoldAction::Keep
        } else {
            HoldAction::TakeBack
        }
    })
    .await
    .map_err(settle_error)?;
    let mut targets: Vec<_> = parents.iter_mut().collect();
    super::request_routing::pass_rule_requests(write, tenant, entry.space_id, &mut targets).await?;
    Ok(())
}

fn admit(used: u64, characters: u64, rules_limit: u64) -> Result<(), KnowledgeError> {
    let remaining = rules_limit.saturating_sub(used);
    if characters > remaining {
        return Err(KnowledgeError::RulesLimitReached {
            needed: (characters * 100).div_ceil(rules_limit),
            left: remaining * 100 / rules_limit,
        });
    }
    Ok(())
}

pub(super) fn usage(count: u64, characters: u64, rules_limit: u64) -> RulesUsage {
    let share = (characters * 100).div_ceil(rules_limit);
    RulesUsage {
        count,
        share,
        line: format!(
            "{count} {} · {share}% of the Rules limit · set by Lorebay",
            if count == 1 { "Rule" } else { "Rules" }
        ),
    }
}

pub(super) fn rules_effect(before_share: u64, after_share: u64, becomes_rule: bool) -> String {
    let prefix = if becomes_rule {
        "every agent reads this at session start · "
    } else {
        ""
    };
    format!("{prefix}Rules limit {before_share}% → {after_share}%")
}

fn change(entry: KnowledgeEntry, before: RulesUsage, after: RulesUsage) -> KnowledgeRuleChange {
    let effect = rules_effect(before.share, after.share, entry.rule_notice.is_some());
    KnowledgeRuleChange {
        entry,
        rules_before: before,
        rules_after: after,
        effect,
    }
}
