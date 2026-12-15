use sea_orm::{DatabaseTransaction, IntoActiveModel, Set};
use serde::Serialize;
use typed_builder::TypedBuilder;

use super::knowledge::{
    append_version, check_version, direct_space, latest, locked_entry, named_entry, next_version,
};
use super::stored::stored_time;
use super::time::now_millis;
use crate::entity::space_knowledge;
use crate::operation::object_refs;
use crate::repository::{KnowledgeRepository, KnowledgeVersionRepository};
use crate::{
    CallTarget, Caller, KnowledgeEntry, KnowledgeError, VersionedKnowledgeTarget, Write,
    WriteOperation,
};

const RULES_LIMIT: u64 = 10_000;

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

pub async fn rule_knowledge(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    target: VersionedKnowledgeTarget,
    rule: bool,
) -> Result<KnowledgeRuleChange, KnowledgeError> {
    write
        .begin_operation(
            caller,
            WriteOperation::RuleKnowledge,
            CallTarget::Space(space),
        )
        .await??;
    let space = direct_space(write, caller, space).await?;
    let entry = locked_entry(write.transaction(), &space, &target.target).await?;
    check_version(&entry, target.version)?;
    let (count, used) = KnowledgeRepository::builder()
        .connection(write.transaction())
        .build()
        .rules_usage(&space)
        .await?;
    let before = usage(count, used);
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
    let after = usage(count, used);
    let version = latest(write.transaction(), &entry).await?;
    let effect = format!(
        "{}Rules limit {}% → {}%",
        if rule {
            "every agent reads this at session start · "
        } else {
            ""
        },
        before.share,
        after.share
    );
    Ok(KnowledgeRuleChange {
        entry: named_entry(&caller.tenant_id, write.handle(), entry, version).await?,
        rules_before: before,
        rules_after: after,
        effect,
    })
}

async fn save_mark(
    write: &mut Write<'_>,
    caller: &Caller,
    entry: space_knowledge::Model,
    rule: bool,
    used: u64,
) -> Result<space_knowledge::Model, KnowledgeError> {
    let current = latest(write.transaction(), &entry).await?;
    let body = current
        .content
        .ok_or_else(|| anyhow::anyhow!("A Rule needs an effective body"))?;
    if rule {
        admit(
            used,
            u64::try_from(body.chars().count()).map_err(anyhow::Error::from)?,
        )?;
    }
    let previous = entry.rule;
    let mut model = entry.into_active_model();
    model.rule = Set(rule);
    model.latest_version = Set(Some(next_version(*model.latest_version.as_ref())?));
    model.updated_at = Set(stored_time(now_millis()?)?);
    let entry = KnowledgeRepository::builder()
        .connection(write.transaction())
        .build()
        .update(model)
        .await?;
    append_version(
        write.transaction(),
        caller,
        &entry,
        Some((
            current
                .summary
                .ok_or_else(|| anyhow::anyhow!("A Rule needs a summary"))?,
            body,
        )),
        None,
    )
    .await?;
    let mut refs = object_refs("knowledge", entry.id, Some(entry.space_id));
    refs.version = entry.latest_version;
    write.record_metadata(
        WriteOperation::RuleKnowledge,
        &caller.tenant_id,
        vec![refs],
        [
            ("before".to_owned(), serde_json::json!({"rule":previous})),
            ("after".to_owned(), serde_json::json!({"rule":rule})),
        ]
        .into(),
    );
    Ok(entry)
}

pub(super) fn refuse_unproven_change(entry: &space_knowledge::Model) -> Result<(), KnowledgeError> {
    if entry.rule {
        return Err(KnowledgeError::RuleApprovalRequired {
            path: entry.path.clone(),
        });
    }
    Ok(())
}

pub(super) async fn check_rules_limit(
    transaction: &DatabaseTransaction,
    entry: &space_knowledge::Model,
    content: &str,
) -> Result<(), KnowledgeError> {
    if !entry.rule {
        return Ok(());
    }
    let (_, mut used) = KnowledgeRepository::builder()
        .connection(transaction)
        .build()
        .rules_usage(&entry.space_id.to_string())
        .await?;
    if entry.deleted_at.is_none() {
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
    )
}

fn admit(used: u64, characters: u64) -> Result<(), KnowledgeError> {
    let remaining = RULES_LIMIT.saturating_sub(used);
    if characters > remaining {
        return Err(KnowledgeError::RulesLimitReached {
            needed: characters.div_ceil(100),
            left: remaining / 100,
        });
    }
    Ok(())
}

fn usage(count: u64, characters: u64) -> RulesUsage {
    let share = characters.div_ceil(100);
    RulesUsage {
        count,
        share,
        line: format!(
            "{count} {} · {share}% of the Rules limit · set by Lorebay",
            if count == 1 { "Rule" } else { "Rules" }
        ),
    }
}
