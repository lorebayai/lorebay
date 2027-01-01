use std::collections::{HashMap, hash_map::Entry};

use anyhow::Result;
use sea_orm::sea_query::Expr;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, DatabaseTransaction, EntityTrait, IntoActiveModel, QueryFilter,
    QuerySelect, Set,
};
use serde_json::{Value, json};
use uuid::Uuid;

use super::goals::{
    AchievementValues, Draft, draft_at, drop_line, is_standing_setter, named_lines,
};
use super::operator_record::OperatorRecord;
use super::record_field_catalogue::{
    DraftTarget, FieldColumn, FieldRows, FieldTable, JsonTarget, parse_number,
};
use super::record_field_copies::rewrite_record_names;
use super::record_field_goal_catalogue::{
    goal_pursuit_at, rewrite_gate_snapshot, rewrite_json_target,
};
use crate::entity::{
    agent_arrival, event, indexed_change, space_goal as goal, space_goal_finding as finding,
    space_goal_period as period, space_goal_proposal_version as proposal_version,
    space_goal_pursuit as pursuit, space_goal_terms as terms, space_goal_update as goal_update,
    space_person_request as request,
};
use crate::messages;
use crate::repository::{
    GoalCheckRepository, GoalProposalVersionRepository, PersonRequestRepository,
    SearchNameRepository, folded_request_text,
};

pub(super) async fn collect_goal_extra_rows(
    tx: &DatabaseTransaction,
    record: &OperatorRecord,
    field: &str,
) -> Result<Vec<FieldRows>> {
    let parts: Vec<_> = field.split('.').collect();
    match (record.kind.as_str(), parts.as_slice()) {
        ("goal", ["drop_reason"]) => collect_drop_reason_versions(tx, record).await,
        ("goal", ["pursuits", n, "end_reason"]) => {
            collect_pursuit_update_stopped_rows(tx, record, n).await
        }
        (
            "goal",
            [
                "checks",
                n,
                "findings",
                m,
                f @ ("evidence_note" | "evidence_link"),
            ],
        ) => collect_finding_evidence_requests(tx, record, n, m, f).await,
        ("update", ["headline"]) => collect_update_headline_periods(tx, record).await,
        ("update", ["stopped"]) => collect_update_stopped_pursuit(tx, record).await,
        ("request", ["prompt"]) => collect_blocked_request_periods(tx, record).await,
        _ => Ok(Vec::new()),
    }
}

async fn collect_update_headline_periods(
    tx: &DatabaseTransaction,
    record: &OperatorRecord,
) -> Result<Vec<FieldRows>> {
    let Some(update_row) = goal_update::Entity::find_by_id(record.db_id)
        .filter(goal_update::Column::TenantId.eq(record.tenant_id))
        .one(tx)
        .await?
    else {
        return Ok(Vec::new());
    };
    if update_row.headline.is_empty() {
        return Ok(Vec::new());
    }
    let suffix = format!(
        "{}{}",
        stated_health_marker(&update_row.health),
        update_row.headline
    );
    let ids: Vec<Uuid> = period::Entity::find()
        .filter(period::Column::TenantId.eq(record.tenant_id))
        .filter(period::Column::GoalId.eq(update_row.goal_id))
        .filter(period::Column::HealthReason.is_not_null())
        .all(tx)
        .await?
        .into_iter()
        .filter(|row| {
            row.health_reason
                .as_deref()
                .and_then(|reason| reason.strip_suffix(&suffix))
                .is_some_and(|agent| !agent.is_empty())
        })
        .map(|row| row.id)
        .collect();
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    Ok(vec![
        FieldRows::builder()
            .table(FieldTable::GoalPeriod)
            .column(FieldColumn::HealthReason)
            .ids(ids)
            .build(),
    ])
}

fn stated_health_marker(health: &str) -> String {
    lorebay_messages::message!(
        messages,
        "goal-health-stated",
        agent = lorebay_messages::Value::Text(String::new()),
        health = lorebay_messages::Value::Text(health.to_owned()),
        headline = lorebay_messages::Value::Text(String::new())
    )
    .english()
}

fn rewrite_stated_health_reason(reason: &str, text: &str) -> Option<String> {
    for health in ["on_track", "at_risk", "off_track"] {
        let marker = stated_health_marker(health);
        if let Some((agent, _)) = reason.split_once(&marker)
            && !agent.is_empty()
        {
            return Some(format!("{agent}{marker}{text}"));
        }
    }
    None
}

async fn collect_blocked_request_periods(
    tx: &DatabaseTransaction,
    record: &OperatorRecord,
) -> Result<Vec<FieldRows>> {
    let Some(req) = request::Entity::find_by_id(record.db_id)
        .filter(request::Column::TenantId.eq(record.tenant_id))
        .one(tx)
        .await?
    else {
        return Ok(Vec::new());
    };
    if req.kind != "blocked_goal" {
        return Ok(Vec::new());
    }
    let Some(goal_id) = req.goal_id else {
        return Ok(Vec::new());
    };
    let Some(old_prompt) = req.prompt.as_deref().filter(|s| !s.is_empty()) else {
        return Ok(Vec::new());
    };
    let ids: Vec<Uuid> = period::Entity::find()
        .filter(period::Column::TenantId.eq(record.tenant_id))
        .filter(period::Column::GoalId.eq(goal_id))
        .filter(period::Column::HealthReason.is_not_null())
        .all(tx)
        .await?
        .into_iter()
        .filter(|row| {
            row.health_reason
                .as_deref()
                .is_some_and(|reason| is_blocked_health_reason(reason, old_prompt))
        })
        .map(|row| row.id)
        .collect();
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    Ok(vec![
        FieldRows::builder()
            .table(FieldTable::GoalPeriod)
            .column(FieldColumn::HealthReason)
            .ids(ids)
            .build(),
    ])
}

fn is_blocked_health_reason(reason: &str, old_prompt: &str) -> bool {
    let Some(after_prefix) = reason.strip_prefix("Waiting on ") else {
        return false;
    };
    let Some((body, days_part)) = after_prefix.rsplit_once("' · ") else {
        return false;
    };
    let Some(days) = days_part.strip_suffix(" d") else {
        return false;
    };
    if days.is_empty() || !days.chars().all(|c| c.is_ascii_digit()) {
        return false;
    }
    let suffix = format!(": '{old_prompt}");
    body.strip_suffix(&suffix)
        .is_some_and(|person| !person.is_empty())
}

fn rewrite_blocked_health_reason(reason: &str, text: &str) -> Option<String> {
    let after_prefix = reason.strip_prefix("Waiting on ")?;
    let (body, days_part) = after_prefix.rsplit_once("' · ")?;
    let days_str = days_part.strip_suffix(" d")?;
    if days_str.is_empty() || !days_str.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let days: i64 = days_str.parse().ok()?;
    let (person, _) = body.split_once(": '")?;
    if person.is_empty() {
        return None;
    }
    Some(
        lorebay_messages::message!(
            messages,
            "goal-block-waiting",
            person = lorebay_messages::Value::Text(person.to_owned()),
            needs = lorebay_messages::Value::Text(text.to_owned()),
            days = lorebay_messages::Value::Count(days)
        )
        .english(),
    )
}

pub(super) async fn rewrite_period_health_reasons(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    ids: &[Uuid],
    text: &str,
) -> Result<()> {
    let rows = period::Entity::find()
        .filter(period::Column::TenantId.eq(tenant))
        .filter(period::Column::Id.is_in(ids.iter().copied()))
        .all(tx)
        .await?;
    for row in rows {
        let Some(reason) = row.health_reason.as_deref() else {
            continue;
        };
        let Some(next) = rewrite_stated_health_reason(reason, text)
            .or_else(|| rewrite_blocked_health_reason(reason, text))
        else {
            continue;
        };
        let mut active = row.into_active_model();
        active.health_reason = Set(Some(next));
        active.update(tx).await?;
    }
    Ok(())
}

async fn collect_update_stopped_pursuit(
    tx: &DatabaseTransaction,
    record: &OperatorRecord,
) -> Result<Vec<FieldRows>> {
    let Some(update_row) = goal_update::Entity::find_by_id(record.db_id)
        .filter(goal_update::Column::TenantId.eq(record.tenant_id))
        .one(tx)
        .await?
    else {
        return Ok(Vec::new());
    };
    let Some(old_reason) = update_row
        .stopped_reason
        .as_deref()
        .filter(|s| !s.is_empty())
    else {
        return Ok(Vec::new());
    };
    let Some(pursuit_row) = pursuit::Entity::find_by_id(update_row.pursuit_id)
        .filter(pursuit::Column::TenantId.eq(record.tenant_id))
        .filter(pursuit::Column::GoalId.eq(update_row.goal_id))
        .one(tx)
        .await?
    else {
        return Ok(Vec::new());
    };
    if pursuit_row.end_reason_code.is_some()
        || pursuit_row.end_reason.as_deref() != Some(old_reason)
    {
        return Ok(Vec::new());
    }
    Ok(vec![
        FieldRows::builder()
            .table(FieldTable::GoalPursuit)
            .column(FieldColumn::EndReason)
            .ids(vec![pursuit_row.id])
            .build(),
    ])
}

async fn collect_pursuit_update_stopped_rows(
    tx: &DatabaseTransaction,
    record: &OperatorRecord,
    pursuit_num: &str,
) -> Result<Vec<FieldRows>> {
    let number = parse_number(pursuit_num)?;
    let Some(pursuit_row) = goal_pursuit_at(tx, record.tenant_id, record.db_id, number).await?
    else {
        return Ok(Vec::new());
    };
    if pursuit_row.end_reason_code.is_some() {
        return Ok(Vec::new());
    }
    let Some(old_reason) = pursuit_row.end_reason.as_deref().filter(|s| !s.is_empty()) else {
        return Ok(Vec::new());
    };
    let ids: Vec<Uuid> = goal_update::Entity::find()
        .select_only()
        .column(goal_update::Column::Id)
        .filter(goal_update::Column::TenantId.eq(record.tenant_id))
        .filter(goal_update::Column::GoalId.eq(record.db_id))
        .filter(goal_update::Column::PursuitId.eq(pursuit_row.id))
        .filter(goal_update::Column::StoppedReason.eq(old_reason))
        .into_tuple()
        .all(tx)
        .await?;
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    Ok(vec![
        FieldRows::builder()
            .table(FieldTable::GoalUpdate)
            .column(FieldColumn::StoppedReason)
            .ids(ids)
            .build(),
    ])
}

async fn collect_drop_reason_versions(
    tx: &DatabaseTransaction,
    record: &OperatorRecord,
) -> Result<Vec<FieldRows>> {
    let Some(goal_row) = goal::Entity::find_by_id(record.db_id)
        .filter(goal::Column::TenantId.eq(record.tenant_id))
        .one(tx)
        .await?
    else {
        return Ok(Vec::new());
    };
    let Some(old_reason) = goal_row.drop_reason.as_deref().filter(|s| !s.is_empty()) else {
        return Ok(Vec::new());
    };
    let change_reqs: Vec<Uuid> = request::Entity::find()
        .select_only()
        .column(request::Column::Id)
        .filter(request::Column::TenantId.eq(record.tenant_id))
        .filter(request::Column::GoalId.eq(record.db_id))
        .filter(request::Column::Kind.eq("goal_change"))
        .into_tuple()
        .all(tx)
        .await?;
    if change_reqs.is_empty() {
        return Ok(Vec::new());
    }
    let versions = GoalProposalVersionRepository::builder()
        .connection(tx)
        .build()
        .for_requests(record.tenant_id, &change_reqs)
        .await?;
    let keys: Vec<_> = versions
        .into_iter()
        .filter(|v| v.drop_reason.as_deref() == Some(old_reason))
        .map(|v| super::record_field_catalogue::RowKey::ProposalVersion {
            request_id: v.request_id,
            version: v.version,
        })
        .collect();
    if keys.is_empty() {
        return Ok(Vec::new());
    }
    Ok(vec![
        FieldRows::builder()
            .table(FieldTable::GoalProposalVersion)
            .column(super::record_field_catalogue::FieldColumn::DropReason)
            .keys(keys)
            .build(),
    ])
}

async fn collect_finding_evidence_requests(
    tx: &DatabaseTransaction,
    record: &OperatorRecord,
    check_num: &str,
    finding_num: &str,
    field: &str,
) -> Result<Vec<FieldRows>> {
    let check_n: i64 = check_num.parse()?;
    let finding_n: i64 = finding_num.parse()?;
    let Some(check) = GoalCheckRepository::builder()
        .connection(tx)
        .build()
        .for_goal(record.db_id)
        .await?
        .into_iter()
        .find(|c| c.number == check_n)
    else {
        return Ok(Vec::new());
    };
    let Some(finding_row) = finding::Entity::find()
        .filter(finding::Column::TenantId.eq(record.tenant_id))
        .filter(finding::Column::CheckId.eq(check.id))
        .filter(finding::Column::Number.eq(finding_n))
        .one(tx)
        .await?
    else {
        return Ok(Vec::new());
    };
    let old = if field == "evidence_link" {
        finding_row.evidence_link.as_deref()
    } else {
        finding_row.evidence_note.as_deref()
    };
    let Some(old_text) = old.filter(|s| !s.is_empty()) else {
        return Ok(Vec::new());
    };
    let line_index = if field == "evidence_link" {
        0
    } else {
        usize::from(finding_row.evidence_link.is_some())
    };
    let check_key = format!("C-{check_n}");
    let matched = matching_achievement_requests(
        tx,
        record,
        &check_key,
        line_index,
        &old_text.split_whitespace().collect::<Vec<_>>().join(" "),
    )
    .await?;
    if matched.is_empty() {
        return Ok(Vec::new());
    }
    Ok(vec![
        FieldRows::builder()
            .table(FieldTable::Request)
            .column(super::record_field_catalogue::FieldColumn::Values)
            .ids(matched)
            .target(Some(JsonTarget::AchievementEvidence {
                check_key,
                line_index,
            }))
            .build(),
    ])
}

async fn matching_achievement_requests(
    tx: &DatabaseTransaction,
    record: &OperatorRecord,
    check_key: &str,
    line_index: usize,
    normalized_old: &str,
) -> Result<Vec<Uuid>> {
    let requests = request::Entity::find()
        .filter(request::Column::TenantId.eq(record.tenant_id))
        .filter(request::Column::GoalId.eq(record.db_id))
        .filter(request::Column::Kind.eq("achievement"))
        .all(tx)
        .await?;
    Ok(requests
        .into_iter()
        .filter(|req| {
            AchievementValues::read(req)
                .ok()
                .and_then(|values| {
                    values
                        .checks
                        .into_iter()
                        .find(|c| c.key == check_key)
                        .and_then(|c| c.evidence.get(line_index).cloned())
                })
                .is_some_and(|line| evidence_line_matches(&line, normalized_old))
        })
        .map(|req| req.id)
        .collect())
}

fn evidence_line_matches(line: &str, normalized_old: &str) -> bool {
    let head = line
        .split_once(" · attached by ")
        .map_or(line, |(head, _)| head);
    head == normalized_old
}

pub(super) fn rewrite_achievement_evidence(
    value: Value,
    check_key: &str,
    line_index: usize,
    text: &str,
) -> Result<Option<Value>> {
    if let Ok(mut values) = serde_json::from_value::<AchievementValues>(value.clone()) {
        let Some(item) = values.checks.iter_mut().find(|c| c.key == check_key) else {
            return Ok(None);
        };
        if !rewrite_evidence_line(&mut item.evidence, line_index, text) {
            return Ok(None);
        }
        return Ok(Some(serde_json::to_value(values)?));
    }
    let mut checks: Vec<crate::AchievementCheck> = serde_json::from_value(value)?;
    let Some(item) = checks.iter_mut().find(|c| c.key == check_key) else {
        return Ok(None);
    };
    if !rewrite_evidence_line(&mut item.evidence, line_index, text) {
        return Ok(None);
    }
    Ok(Some(serde_json::to_value(checks)?))
}

fn rewrite_evidence_line(evidence: &mut [String], line_index: usize, text: &str) -> bool {
    let Some(line) = evidence.get_mut(line_index) else {
        return false;
    };
    *line = match line.split_once(" · attached by ") {
        Some((_, suffix)) => format!("{text} · attached by {suffix}"),
        None => text.to_owned(),
    };
    true
}

pub(super) async fn apply_goal_family_copies(
    tx: &DatabaseTransaction,
    record: &OperatorRecord,
    field: &str,
    rows: &[FieldRows],
    text: &str,
) -> Result<()> {
    let parts: Vec<_> = field.split('.').collect();
    match (record.kind.as_str(), parts.as_slice()) {
        ("goal", _) => apply_goal_record_copies(tx, record, &parts, rows, text).await,
        ("round", ["headline"]) => {
            rewrite_event_headline(
                tx,
                record.tenant_id,
                crate::ROUND_ADDED.name,
                ("round_id", record.db_id),
                text,
            )
            .await?;
            Ok(())
        }
        ("update", ["headline"]) => apply_update_headline_copies(tx, record, text).await,
        ("request", ["versions", _, rest @ ..]) => {
            apply_proposal_version_copies(tx, record, rest, text).await
        }
        _ => Ok(()),
    }
}

async fn apply_goal_record_copies(
    tx: &DatabaseTransaction,
    record: &OperatorRecord,
    parts: &[&str],
    rows: &[FieldRows],
    text: &str,
) -> Result<()> {
    match parts {
        ["title"] => apply_goal_title_copies(tx, record, text).await,
        ["not_yet_reason"] => apply_goal_not_yet_copies(tx, record, text).await,
        ["drop_reason"] => apply_goal_drop_reason_copies(tx, record, rows, text).await,
        ["outcome"] | ["constraints"] | ["budget", "words"] | ["gates", _, "wording"] => {
            apply_goal_terms_field_copies(tx, record, rows, text).await
        }
        [
            "checks",
            n,
            f @ ("wording" | "evidence_needed" | "target_name"),
        ] => apply_goal_check_copies(tx, record, parse_i64(n)?, f, text).await,
        [
            "checks",
            n,
            "findings",
            m,
            f @ ("evidence_note" | "evidence_link"),
        ] => {
            apply_goal_finding_confirmation_copy(
                tx,
                record,
                (parse_i64(n)?, parse_i64(m)?),
                *f == "evidence_link",
                text,
            )
            .await
        }
        _ => Ok(()),
    }
}

async fn apply_update_headline_copies(
    tx: &DatabaseTransaction,
    record: &OperatorRecord,
    text: &str,
) -> Result<()> {
    let event_ids = rewrite_event_headline(
        tx,
        record.tenant_id,
        crate::GOAL_UPDATE_ADDED.name,
        ("update_id", record.db_id),
        text,
    )
    .await?;
    rewrite_indexed_change_headline(tx, record.tenant_id, record.outermost_id, &event_ids, text)
        .await?;
    Ok(())
}

fn parse_i64(raw: &str) -> Result<i64> {
    Ok(raw.parse()?)
}

async fn locked_goal_requests(
    tx: &DatabaseTransaction,
    tenant_id: Uuid,
    goal_id: Uuid,
    kinds: &[&str],
) -> Result<Vec<request::Model>> {
    let ids: Vec<Uuid> = request::Entity::find()
        .select_only()
        .column(request::Column::Id)
        .filter(request::Column::TenantId.eq(tenant_id))
        .filter(request::Column::GoalId.eq(goal_id))
        .filter(request::Column::Kind.is_in(kinds.iter().copied()))
        .into_tuple()
        .all(tx)
        .await?;
    Ok(PersonRequestRepository::builder()
        .connection(tx)
        .build()
        .locked_ids(&ids)
        .await?)
}

async fn apply_goal_title_copies(
    tx: &DatabaseTransaction,
    record: &OperatorRecord,
    text: &str,
) -> Result<()> {
    terms::Entity::update_many()
        .col_expr(terms::Column::Title, Expr::value(text))
        .filter(terms::Column::TenantId.eq(record.tenant_id))
        .filter(terms::Column::GoalId.eq(record.db_id))
        .exec(tx)
        .await?;
    let goal_row = goal::Entity::find_by_id(record.db_id)
        .filter(goal::Column::TenantId.eq(record.tenant_id))
        .one(tx)
        .await?;
    if let Some(goal_row) = goal_row.as_ref() {
        SearchNameRepository(tx).rename(goal_row).await?;
        rewrite_record_names(tx, record.tenant_id, record.db_id, text).await?;
    }
    let requests = locked_goal_requests(
        tx,
        record.tenant_id,
        record.db_id,
        &["ownership", "goal_proposal", "goal_change"],
    )
    .await?;
    let req_ids: Vec<Uuid> = requests.iter().map(|r| r.id).collect();
    let latest_versions = rewrite_proposal_drafts_for_requests(
        tx,
        record.tenant_id,
        &req_ids,
        &DraftTarget::Title,
        text,
    )
    .await?;
    let mut rebuilder = GoalChangeRebuilder::with_goal(goal_row, latest_versions);
    for mut req in requests {
        match req.kind.as_str() {
            "ownership" => {
                req.prompt = Some(text.to_owned());
            }
            "goal_proposal" => {
                req.prompt = Some(format!("Proposed goal: {text}"));
                rewrite_proposal_lines_prefix(&mut req, "Title: ", text);
            }
            "goal_change" => {
                req.prompt = Some(format!("Proposed change: {text}"));
                rebuilder.rebuild_values(tx, &mut req).await?;
            }
            _ => continue,
        }
        save_request_with_folded(tx, req).await?;
    }
    Ok(())
}

async fn apply_goal_not_yet_copies(
    tx: &DatabaseTransaction,
    record: &OperatorRecord,
    text: &str,
) -> Result<()> {
    let pursuits: Vec<(Uuid, Uuid)> = pursuit::Entity::find()
        .select_only()
        .column(pursuit::Column::Id)
        .column(pursuit::Column::AgentId)
        .filter(pursuit::Column::TenantId.eq(record.tenant_id))
        .filter(pursuit::Column::GoalId.eq(record.db_id))
        .into_tuple()
        .all(tx)
        .await?;
    if pursuits.is_empty() {
        return Ok(());
    }
    let mut pursuit_ids = Vec::with_capacity(pursuits.len());
    let mut agent_ids = Vec::with_capacity(pursuits.len());
    for (id, agent_id) in pursuits {
        pursuit_ids.push(id);
        agent_ids.push(agent_id);
    }
    agent_ids.sort_unstable();
    agent_ids.dedup();
    agent_arrival::Entity::update_many()
        .col_expr(agent_arrival::Column::NotYetReason, Expr::value(text))
        .filter(agent_arrival::Column::TenantId.eq(record.tenant_id))
        .filter(agent_arrival::Column::AgentId.is_in(agent_ids))
        .filter(agent_arrival::Column::Kind.eq("goal_not_yet"))
        .filter(agent_arrival::Column::SourceId.is_in(pursuit_ids))
        .filter(agent_arrival::Column::NotYetReason.is_not_null())
        .exec(tx)
        .await?;
    Ok(())
}

async fn apply_goal_drop_reason_copies(
    tx: &DatabaseTransaction,
    record: &OperatorRecord,
    rows: &[FieldRows],
    text: &str,
) -> Result<()> {
    period::Entity::update_many()
        .col_expr(period::Column::FinishReason, Expr::value(text))
        .filter(period::Column::TenantId.eq(record.tenant_id))
        .filter(period::Column::GoalId.eq(record.db_id))
        .filter(period::Column::FinishReason.is_not_null())
        .exec(tx)
        .await?;
    let mut matched_req_ids = Vec::new();
    for field_rows in rows {
        if matches!(field_rows.table, FieldTable::GoalProposalVersion) {
            for key in &field_rows.keys {
                if let super::record_field_catalogue::RowKey::ProposalVersion {
                    request_id, ..
                } = key
                {
                    matched_req_ids.push(*request_id);
                }
            }
        }
    }
    matched_req_ids.sort_unstable();
    matched_req_ids.dedup();
    if matched_req_ids.is_empty() {
        return Ok(());
    }
    let requests = PersonRequestRepository::builder()
        .connection(tx)
        .build()
        .locked_ids(&matched_req_ids)
        .await?;
    let latest_versions = latest_proposal_versions(tx, record.tenant_id, &matched_req_ids).await?;
    let mut rebuilder =
        GoalChangeRebuilder::load(tx, record.tenant_id, record.db_id, latest_versions).await?;
    for mut req in requests {
        if let Some(val) = req.values.as_mut()
            && let Some(obj) = val.as_object_mut()
            && obj.get("drop_reason").is_some_and(Value::is_string)
        {
            obj.insert("drop_reason".into(), json!(text));
        }
        rebuilder.rebuild_values(tx, &mut req).await?;
        save_request_with_folded(tx, req).await?;
    }
    Ok(())
}

async fn apply_goal_terms_field_copies(
    tx: &DatabaseTransaction,
    record: &OperatorRecord,
    rows: &[FieldRows],
    text: &str,
) -> Result<()> {
    let Some(first) = rows.first() else {
        return Ok(());
    };
    let draft_target = match (&first.column, &first.target) {
        (super::record_field_catalogue::FieldColumn::Outcome, _) => DraftTarget::Outcome,
        (super::record_field_catalogue::FieldColumn::Constraints, _) => DraftTarget::Constraints,
        (super::record_field_catalogue::FieldColumn::BudgetWords, _) => DraftTarget::BudgetWords,
        (
            super::record_field_catalogue::FieldColumn::Gates,
            Some(JsonTarget::GateById(gate_id)),
        ) => DraftTarget::GateById(gate_id.clone()),
        _ => return Ok(()),
    };
    let kinds: &[&str] = if matches!(draft_target, DraftTarget::GateById(_)) {
        &["goal_proposal", "goal_change", "approval"]
    } else {
        &["goal_proposal", "goal_change"]
    };
    let locked = locked_goal_requests(tx, record.tenant_id, record.db_id, kinds).await?;
    let (approvals, requests): (Vec<_>, Vec<_>) =
        locked.into_iter().partition(|req| req.kind == "approval");
    if let DraftTarget::GateById(gate_id) = &draft_target {
        rewrite_approval_gate_snapshots(tx, approvals, gate_id, text).await?;
    }
    let req_ids: Vec<Uuid> = requests.iter().map(|r| r.id).collect();
    let latest_versions =
        rewrite_proposal_drafts_for_requests(tx, record.tenant_id, &req_ids, &draft_target, text)
            .await?;
    let mut rebuilder =
        GoalChangeRebuilder::load(tx, record.tenant_id, record.db_id, latest_versions).await?;
    for mut req in requests {
        match req.kind.as_str() {
            "goal_proposal" => match &draft_target {
                DraftTarget::Outcome => rewrite_proposal_lines_prefix(&mut req, "Outcome: ", text),
                DraftTarget::Constraints => {
                    rewrite_proposal_lines_prefix(&mut req, "Constraints: ", text)
                }
                DraftTarget::BudgetWords => {
                    rewrite_proposal_lines_prefix(&mut req, "Budget words: ", text)
                }
                DraftTarget::GateById(gate_id) => {
                    if let Some(idx) = rebuilder
                        .latest
                        .get(&req.id)
                        .and_then(|v| v.draft.as_ref())
                        .and_then(|raw| gate_index_in_draft(raw, gate_id))
                    {
                        rewrite_proposal_gate_line(&mut req, idx, text);
                    }
                }
                _ => {}
            },
            "goal_change" => rebuilder.rebuild_values(tx, &mut req).await?,
            _ => continue,
        }
        save_request_with_folded(tx, req).await?;
    }
    Ok(())
}

async fn rewrite_approval_gate_snapshots(
    tx: &DatabaseTransaction,
    requests: Vec<request::Model>,
    gate_id: &str,
    text: &str,
) -> Result<()> {
    for req in requests {
        let Some(gate) = req.gate.clone() else {
            continue;
        };
        let Some(next) = rewrite_gate_snapshot(gate, gate_id, text)? else {
            continue;
        };
        let mut active = req.into_active_model();
        active.gate = Set(Some(next));
        active.update(tx).await?;
    }
    Ok(())
}

async fn apply_goal_check_copies(
    tx: &DatabaseTransaction,
    record: &OperatorRecord,
    check_num: i64,
    field: &str,
    text: &str,
) -> Result<()> {
    let Some(check_row) = GoalCheckRepository::builder()
        .connection(tx)
        .build()
        .for_goal(record.db_id)
        .await?
        .into_iter()
        .find(|c| c.number == check_num)
    else {
        return Ok(());
    };
    let draft_target = match field {
        "wording" => DraftTarget::CheckWording(check_row.id),
        "evidence_needed" => DraftTarget::CheckEvidenceNeeded(check_row.id),
        _ => DraftTarget::CheckTargetName(check_row.id),
    };
    let check_key = format!("C-{check_num}");
    let kinds: &[&str] = if field == "wording" {
        &["achievement", "goal_proposal", "goal_change"]
    } else {
        &["goal_proposal", "goal_change"]
    };
    let locked = locked_goal_requests(tx, record.tenant_id, record.db_id, kinds).await?;
    let (achievement_reqs, requests): (Vec<_>, Vec<_>) = locked
        .into_iter()
        .partition(|req| req.kind == "achievement");
    if field == "wording" {
        rewrite_achievement_wordings(tx, record, &check_key, text, achievement_reqs).await?;
    }
    let req_ids: Vec<Uuid> = requests.iter().map(|r| r.id).collect();
    let latest_versions =
        rewrite_proposal_drafts_for_requests(tx, record.tenant_id, &req_ids, &draft_target, text)
            .await?;
    let mut rebuilder =
        GoalChangeRebuilder::load(tx, record.tenant_id, record.db_id, latest_versions).await?;
    for mut req in requests {
        if req.kind == "goal_proposal" {
            match field {
                "wording" => {
                    rewrite_proposal_lines_prefix(&mut req, &format!("{check_key}: "), text)
                }
                "evidence_needed" => {
                    rewrite_proposal_lines_prefix(
                        &mut req,
                        &format!("{check_key} evidence: "),
                        text,
                    );
                }
                _ => rewrite_proposal_check_target_line(&mut req, &check_key, text),
            }
        } else {
            rebuilder.rebuild_values(tx, &mut req).await?;
        }
        save_request_with_folded(tx, req).await?;
    }
    Ok(())
}

async fn rewrite_achievement_wordings(
    tx: &DatabaseTransaction,
    record: &OperatorRecord,
    check_key: &str,
    text: &str,
    requests: Vec<request::Model>,
) -> Result<()> {
    let replacement = super::record_field_goal_catalogue::goal_text_replacement(text);
    let replacement_text: super::goals::GoalText = serde_json::from_value(replacement)?;
    if let Some(goal_row) = goal::Entity::find_by_id(record.db_id)
        .filter(goal::Column::TenantId.eq(record.tenant_id))
        .one(tx)
        .await?
        && let Some(raw_checks) = goal_row.confirmation_checks.clone()
        && let Ok(mut checks) = serde_json::from_value::<Vec<crate::AchievementCheck>>(raw_checks)
    {
        let mut changed = false;
        for item in &mut checks {
            if item.key == check_key {
                item.wording = replacement_text.clone();
                changed = true;
            }
        }
        if changed {
            let mut active = goal_row.into_active_model();
            active.confirmation_checks = Set(Some(serde_json::to_value(checks)?));
            active.update(tx).await?;
        }
    }
    for mut req in requests {
        if let Ok(mut values) = AchievementValues::read(&req) {
            let mut changed = false;
            for item in &mut values.checks {
                if item.key == check_key {
                    item.wording = replacement_text.clone();
                    changed = true;
                }
            }
            if changed {
                req.values = Some(serde_json::to_value(values)?);
                save_request_with_folded(tx, req).await?;
            }
        }
    }
    Ok(())
}

async fn apply_goal_finding_confirmation_copy(
    tx: &DatabaseTransaction,
    record: &OperatorRecord,
    (check_num, finding_num): (i64, i64),
    is_link: bool,
    text: &str,
) -> Result<()> {
    let Some(goal_row) = goal::Entity::find_by_id(record.db_id)
        .filter(goal::Column::TenantId.eq(record.tenant_id))
        .one(tx)
        .await?
    else {
        return Ok(());
    };
    let Some(check_row) = GoalCheckRepository::builder()
        .connection(tx)
        .build()
        .for_goal(goal_row.id)
        .await?
        .into_iter()
        .find(|c| c.number == check_num)
    else {
        return Ok(());
    };
    let Some(finding_row) = finding::Entity::find()
        .filter(finding::Column::TenantId.eq(record.tenant_id))
        .filter(finding::Column::CheckId.eq(check_row.id))
        .filter(finding::Column::Number.eq(finding_num))
        .one(tx)
        .await?
    else {
        return Ok(());
    };
    if !is_standing_setter(tx, &goal_row, &finding_row).await? {
        return Ok(());
    }
    let Some(raw_checks) = goal_row.confirmation_checks.clone() else {
        return Ok(());
    };
    let line_index = if is_link {
        0
    } else {
        usize::from(finding_row.evidence_link.is_some())
    };
    let check_key = format!("C-{check_num}");
    let Some(next) = rewrite_achievement_evidence(raw_checks, &check_key, line_index, text)? else {
        return Ok(());
    };
    let mut active = goal_row.into_active_model();
    active.confirmation_checks = Set(Some(next));
    active.update(tx).await?;
    Ok(())
}

async fn apply_proposal_version_copies(
    tx: &DatabaseTransaction,
    record: &OperatorRecord,
    rest: &[&str],
    text: &str,
) -> Result<()> {
    let Some(mut req) = PersonRequestRepository::builder()
        .connection(tx)
        .build()
        .locked_ids(&[record.db_id])
        .await?
        .into_iter()
        .find(|r| r.tenant_id == record.tenant_id)
    else {
        return Ok(());
    };
    match (req.kind.as_str(), rest) {
        ("goal_change", ["rationale"]) => {
            if let Some(val) = req.values.as_mut()
                && let Some(obj) = val.as_object_mut()
                && obj.get("rationale").is_some_and(Value::is_string)
            {
                obj.insert("rationale".into(), json!(text));
            }
            save_request_with_folded(tx, req).await?;
        }
        ("goal_change", ["drop_reason"] | ["draft", ..]) => {
            if rest == ["drop_reason"]
                && let Some(val) = req.values.as_mut()
                && let Some(obj) = val.as_object_mut()
                && obj.get("drop_reason").is_some_and(Value::is_string)
            {
                obj.insert("drop_reason".into(), json!(text));
            }
            if let Some(goal_id) = req.goal_id {
                let latest = latest_proposal_versions(tx, req.tenant_id, &[req.id]).await?;
                let mut rebuilder =
                    GoalChangeRebuilder::load(tx, req.tenant_id, goal_id, latest).await?;
                rebuilder.rebuild_values(tx, &mut req).await?;
            }
            save_request_with_folded(tx, req).await?;
        }
        _ => {}
    }
    Ok(())
}

fn gate_index_in_draft(raw: &Value, gate_id: &str) -> Option<usize> {
    let draft: Draft = serde_json::from_value(raw.clone()).ok()?;
    draft
        .terms
        .gates
        .as_array()?
        .iter()
        .position(|item| item["id"].as_str() == Some(gate_id))
}

fn record_latest_version(
    latest_by_request: &mut HashMap<Uuid, proposal_version::Model>,
    version: proposal_version::Model,
) {
    latest_by_request
        .entry(version.request_id)
        .and_modify(|existing| {
            if version.version > existing.version {
                *existing = version.clone();
            }
        })
        .or_insert(version);
}

async fn latest_proposal_versions(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    request_ids: &[Uuid],
) -> Result<HashMap<Uuid, proposal_version::Model>> {
    if request_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let versions = GoalProposalVersionRepository::builder()
        .connection(tx)
        .build()
        .for_requests(tenant, request_ids)
        .await?;
    let mut latest_by_request = HashMap::new();
    for version in versions {
        record_latest_version(&mut latest_by_request, version);
    }
    Ok(latest_by_request)
}

async fn rewrite_proposal_drafts_for_requests(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    request_ids: &[Uuid],
    target: &DraftTarget,
    text: &str,
) -> Result<HashMap<Uuid, proposal_version::Model>> {
    if request_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let versions = GoalProposalVersionRepository::builder()
        .connection(tx)
        .build()
        .for_requests(tenant, request_ids)
        .await?;
    let mut latest_by_request = HashMap::new();
    for mut version in versions {
        if let Some(raw) = version.draft.clone()
            && let Some(next) =
                rewrite_json_target(raw, &JsonTarget::ProposalDraft(target.clone()), text)?
        {
            // Each proposal version stores its own Draft JSON; update changed rows individually.
            let mut active = version.clone().into_active_model();
            active.draft = Set(Some(next.clone()));
            active.update(tx).await?;
            version.draft = Some(next);
        }
        record_latest_version(&mut latest_by_request, version);
    }
    Ok(latest_by_request)
}

fn rewrite_proposal_lines_prefix(req: &mut request::Model, prefix: &str, text: &str) {
    let Some(lines) = req
        .values
        .as_mut()
        .and_then(|v| v.get_mut("lines"))
        .and_then(Value::as_array_mut)
    else {
        return;
    };
    for line in lines {
        if let Some(s) = line.as_str()
            && s.starts_with(prefix)
        {
            *line = json!(format!("{prefix}{text}"));
        }
    }
}

fn rewrite_proposal_gate_line(req: &mut request::Model, gate_index: usize, text: &str) {
    let Some(lines) = req
        .values
        .as_mut()
        .and_then(|v| v.get_mut("lines"))
        .and_then(Value::as_array_mut)
    else {
        return;
    };
    let mut seen = 0usize;
    for line in lines {
        if let Some(s) = line.as_str()
            && s.starts_with("Ask ")
            && let Some((head, _)) = s.split_once(": ")
        {
            if seen == gate_index {
                *line = json!(format!("{head}: {text}"));
                break;
            }
            seen += 1;
        }
    }
}

fn rewrite_proposal_check_target_line(req: &mut request::Model, check_key: &str, text: &str) {
    let prefix = format!("{check_key} target: ");
    let Some(lines) = req
        .values
        .as_mut()
        .and_then(|v| v.get_mut("lines"))
        .and_then(Value::as_array_mut)
    else {
        return;
    };
    for line in lines {
        if let Some(s) = line.as_str()
            && let Some(rest) = s.strip_prefix(&prefix)
            && let Some(arrow) = rest.find(" → ")
            && let Some((name, _)) = rest[..arrow].rsplit_once(": ")
        {
            let tail = &rest[name.len() + ": ".len()..];
            *line = json!(format!("{prefix}{text}: {tail}"));
        }
    }
}

struct GoalChangeRebuilder {
    goal: Option<goal::Model>,
    latest: HashMap<Uuid, proposal_version::Model>,
    base_drafts: HashMap<i64, Draft>,
}

impl GoalChangeRebuilder {
    async fn load(
        tx: &DatabaseTransaction,
        tenant_id: Uuid,
        goal_id: Uuid,
        latest: HashMap<Uuid, proposal_version::Model>,
    ) -> Result<Self> {
        let goal = goal::Entity::find_by_id(goal_id)
            .filter(goal::Column::TenantId.eq(tenant_id))
            .one(tx)
            .await?;
        Ok(Self::with_goal(goal, latest))
    }

    fn with_goal(
        goal: Option<goal::Model>,
        latest: HashMap<Uuid, proposal_version::Model>,
    ) -> Self {
        Self {
            goal,
            latest,
            base_drafts: HashMap::new(),
        }
    }

    async fn rebuild_values(
        &mut self,
        tx: &DatabaseTransaction,
        req: &mut request::Model,
    ) -> Result<()> {
        let Some(goal_row) = self.goal.as_ref() else {
            return Ok(());
        };
        let Some(latest) = self.latest.get(&req.id) else {
            return Ok(());
        };
        let Some(obj) = req.values.as_mut().and_then(Value::as_object_mut) else {
            return Ok(());
        };
        let base_version = obj
            .get("base_version")
            .and_then(Value::as_i64)
            .unwrap_or(latest.base_terms_version);
        let lines = if let Some(reason) = latest.drop_reason.as_deref() {
            vec![drop_line(goal_row, reason)]
        } else if let Some(raw_draft) = latest.draft.as_ref() {
            let mut proposed: Draft = serde_json::from_value(raw_draft.clone())?;
            let base = match self.base_drafts.entry(base_version) {
                Entry::Occupied(entry) => entry.into_mut(),
                Entry::Vacant(entry) => entry.insert(draft_at(tx, goal_row, base_version).await?),
            };
            for id in &base.identities {
                if !proposed
                    .identities
                    .iter()
                    .any(|existing| existing.id == id.id)
                {
                    proposed.identities.push(id.clone());
                }
            }
            named_lines(tx, &req.tenant_id.to_string(), base, &proposed).await?
        } else {
            return Ok(());
        };
        obj.insert("lines".into(), json!(lines));
        obj.insert("rationale".into(), json!(latest.rationale));
        obj.insert("drop_reason".into(), json!(latest.drop_reason));
        Ok(())
    }
}

async fn save_request_with_folded(tx: &DatabaseTransaction, req: request::Model) -> Result<()> {
    // Each request keeps distinct prompt, values, and folded text; update per modified row.
    let prompt = req.prompt.clone();
    let values = req.values.clone();
    let mut active = req.into_active_model();
    active.prompt = Set(prompt);
    active.values = Set(values);
    active.text_folded = Set(folded_request_text(&active));
    active.update(tx).await?;
    Ok(())
}

async fn rewrite_event_headline(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    kind: &str,
    (id_key, target_id): (&str, Uuid),
    text: &str,
) -> Result<Vec<Uuid>> {
    let rows = event::Entity::find()
        .filter(event::Column::TenantId.eq(tenant))
        .filter(event::Column::Kind.eq(kind))
        .all(tx)
        .await?;
    let mut matched = Vec::new();
    let target_str = target_id.to_string();
    for row in rows {
        if row.metadata.get(id_key).and_then(Value::as_str) != Some(target_str.as_str()) {
            continue;
        }
        matched.push(row.id);
        let mut metadata = row.metadata.clone();
        if let Some(obj) = metadata.as_object_mut()
            && obj.get("headline").is_some_and(Value::is_string)
        {
            obj.insert("headline".into(), json!(text));
            let mut active = row.into_active_model();
            active.metadata = Set(metadata);
            active.update(tx).await?;
        }
    }
    Ok(matched)
}

async fn rewrite_indexed_change_headline(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    goal_id: Uuid,
    event_ids: &[Uuid],
    text: &str,
) -> Result<()> {
    if event_ids.is_empty() {
        return Ok(());
    }
    let rows = indexed_change::Entity::find()
        .filter(indexed_change::Column::RecordId.eq(goal_id))
        .filter(indexed_change::Column::TenantId.eq(tenant))
        .filter(indexed_change::Column::ChangeId.is_in(event_ids.iter().copied()))
        .all(tx)
        .await?;
    for row in rows {
        let mut values = row.values.clone();
        if let Some(obj) = values.as_object_mut()
            && obj.get("headline").is_some_and(Value::is_string)
        {
            obj.insert("headline".into(), json!(text));
            let mut active = row.into_active_model();
            active.values = Set(values);
            active.update(tx).await?;
        }
    }
    Ok(())
}
