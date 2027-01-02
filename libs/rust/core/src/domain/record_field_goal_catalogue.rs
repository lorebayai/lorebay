use std::collections::BTreeMap;

use anyhow::{Context, Result, bail, ensure};
use sea_orm::sea_query::{Condition, Expr, ExprTrait, Iden, Query, UpdateStatement};
use sea_orm::{
    ColumnTrait, ConnectionTrait, DatabaseTransaction, EntityTrait, QueryFilter, QueryOrder,
    QueryResult, QuerySelect,
};
use serde_json::{Value, json};
use uuid::Uuid;

use super::goals::{Draft, GoalText, GoalTextPart, GoalUpdateVerification};
use super::operator_record::OperatorRecord;
use super::record_field_catalogue::{
    DraftTarget, FieldColumn, FieldRows, FieldTable, JsonTarget, RowKey, SelectedField,
    parse_number, select,
};
use crate::entity::{
    space_goal as goal, space_goal_check as goal_check, space_goal_plan as plan,
    space_goal_proposal_version as proposal_version, space_goal_pursuit as pursuit,
    space_goal_round as round, space_goal_round_decision as round_decision,
    space_goal_round_found as round_found, space_goal_term_check as term_check,
    space_goal_terms as terms, space_goal_update as goal_update, space_person_request as request,
    space_request_assignment as assignment, space_request_relay as relay,
};
use crate::repository::{GoalCheckRepository, GoalTermsRepository};

pub(super) fn goal_family_fields(kind: &str) -> &'static str {
    match kind {
        "goal" => {
            "title, not_yet_reason, drop_reason, outcome, constraints, budget.words, gates.<n>.wording, checks.<n>.{wording,evidence_needed,target_name}, checks.<n>.findings.<m>.{evidence_note,evidence_link}, suggestions.<n>.{words,read_back_line,reason}, pursuits.<n>.{end_reason,goal_mode}"
        }
        "plan" => "reason, milestones.<n>.name, items.<n>.brief",
        "round" => {
            "headline, plan_read_back, decisions.<n>.{choice,reason,alternatives_ruled_out,dead_ends}, found.<n>.{words,evidence_link}"
        }
        "update" => "headline, plan, remaining, next, stopped, verified.<n>.text",
        _ => {
            "prompt, why, meanwhile, if_no_answer, reason, resolution_text, options.<n>.label, values.<n>.value, details.<n>.value, relays.<n>.quote, hand_offs.<n>.reason, versions.<n>.{rationale,drop_reason,draft.<goal field>}"
        }
    }
}

pub(super) async fn select_goal_family_field(
    tx: &DatabaseTransaction,
    record: &OperatorRecord,
    field: &str,
) -> Result<SelectedField> {
    match record.kind.as_str() {
        "goal" => select_goal_field(tx, record, field).await,
        "plan" => select_plan_field(tx, record, field).await,
        "round" => select_round_field(tx, record, field).await,
        "update" => select_update_field(tx, record, field).await,
        _ => select_request_field(tx, record, field).await,
    }
}

pub(super) fn plain_goal_text(value: &Value) -> Result<String> {
    Ok(super::goals::gate_wording(value)?)
}

pub(super) fn goal_text_replacement(text: &str) -> Value {
    json!(GoalText {
        parts: vec![GoalTextPart::Inferred {
            inferred: text.to_owned(),
        }],
    })
}

pub(super) fn rewrite_json_target(
    value: Value,
    target: &JsonTarget,
    text: &str,
) -> Result<Option<Value>> {
    match target {
        JsonTarget::GoalText => {
            if plain_goal_text(&value)?.is_empty() {
                return Ok(None);
            }
            Ok(Some(goal_text_replacement(text)))
        }
        JsonTarget::GateById(gate_id) => rewrite_gate_wording(value, gate_id, text),
        JsonTarget::UpdateVerification(index) => {
            let mut items: Vec<GoalUpdateVerification> = serde_json::from_value(value)?;
            let Some(item) = items.get_mut(*index) else {
                return Ok(None);
            };
            if item.text.is_empty() {
                return Ok(None);
            }
            item.text = text.to_owned();
            Ok(Some(serde_json::to_value(items)?))
        }
        JsonTarget::RequestOption(index) => {
            let mut items: Vec<Value> = serde_json::from_value(value)?;
            let Some(item) = items.get_mut(*index).and_then(Value::as_object_mut) else {
                return Ok(None);
            };
            let Some(existing) = item.get("label").and_then(Value::as_str) else {
                return Ok(None);
            };
            if existing.is_empty() {
                return Ok(None);
            }
            item.insert("label".into(), Value::String(text.to_owned()));
            Ok(Some(Value::Array(items)))
        }
        JsonTarget::ApprovalValue(index) => rewrite_approval_value(value, *index, text),
        JsonTarget::ProposalDraft(draft_target) => rewrite_draft(value, draft_target, text),
        JsonTarget::AchievementEvidence {
            check_key,
            line_index,
        } => super::record_field_goal_copies::rewrite_achievement_evidence(
            value,
            check_key,
            *line_index,
            text,
        ),
    }
}

fn rewrite_approval_value(value: Value, index: usize, text: &str) -> Result<Option<Value>> {
    let mut items: Vec<Value> = match &value {
        Value::Object(map) => {
            let Some(raw) = map.get("values").cloned() else {
                return Ok(None);
            };
            serde_json::from_value(raw)?
        }
        _ => serde_json::from_value(value.clone())?,
    };
    let Some(item) = items.get_mut(index).and_then(Value::as_object_mut) else {
        return Ok(None);
    };
    let Some(existing) = item.get("value").and_then(Value::as_str) else {
        return Ok(None);
    };
    if existing.is_empty() {
        return Ok(None);
    }
    item.insert("value".into(), Value::String(text.to_owned()));
    let updated = Value::Array(items);
    Ok(Some(match value {
        Value::Object(mut map) => {
            map.insert("values".into(), updated);
            Value::Object(map)
        }
        _ => updated,
    }))
}

fn rewrite_single_gate(gate: &mut Value, gate_id: &str, text: &str) -> Result<bool> {
    let Some(obj) = gate.as_object_mut() else {
        return Ok(false);
    };
    if obj.get("id").and_then(Value::as_str) != Some(gate_id) {
        return Ok(false);
    }
    let Some(wording) = obj.get("wording") else {
        return Ok(false);
    };
    if plain_goal_text(wording)?.is_empty() {
        return Ok(false);
    }
    obj.insert("wording".into(), goal_text_replacement(text));
    Ok(true)
}

pub(super) fn rewrite_gate_snapshot(
    mut value: Value,
    gate_id: &str,
    text: &str,
) -> Result<Option<Value>> {
    if !rewrite_single_gate(&mut value, gate_id, text)? {
        return Ok(None);
    }
    Ok(Some(value))
}

fn rewrite_gate_wording(mut value: Value, gate_id: &str, text: &str) -> Result<Option<Value>> {
    let Some(gates) = value.as_array_mut() else {
        return Ok(None);
    };
    let Some(gate) = gates
        .iter_mut()
        .find(|g| g.get("id").and_then(Value::as_str) == Some(gate_id))
    else {
        return Ok(None);
    };
    if !rewrite_single_gate(gate, gate_id, text)? {
        return Ok(None);
    }
    Ok(Some(value))
}

fn rewrite_draft(value: Value, target: &DraftTarget, text: &str) -> Result<Option<Value>> {
    let mut draft: Draft = serde_json::from_value(value)?;
    let changed = match target {
        DraftTarget::Title => replace_non_empty(&mut draft.terms.title, text),
        DraftTarget::Outcome => replace_goal_text(&mut draft.terms.outcome, text)?,
        DraftTarget::Constraints => replace_opt_goal_text(draft.terms.constraints.as_mut(), text)?,
        DraftTarget::BudgetWords => replace_opt_goal_text(draft.terms.budget_words.as_mut(), text)?,
        DraftTarget::GateById(gate_id) => {
            if let Some(next) = rewrite_gate_wording(draft.terms.gates.clone(), gate_id, text)? {
                draft.terms.gates = next;
                true
            } else {
                false
            }
        }
        DraftTarget::CheckWording(check_id) => draft
            .checks
            .iter_mut()
            .find(|c| c.check_id == *check_id)
            .map(|c| replace_goal_text(&mut c.wording, text))
            .transpose()?
            .unwrap_or(false),
        DraftTarget::CheckEvidenceNeeded(check_id) => draft
            .checks
            .iter_mut()
            .find(|c| c.check_id == *check_id)
            .map(|c| replace_opt_goal_text(c.evidence_needed.as_mut(), text))
            .transpose()?
            .unwrap_or(false),
        DraftTarget::CheckTargetName(check_id) => draft
            .checks
            .iter_mut()
            .find(|c| c.check_id == *check_id)
            .and_then(|c| c.target_name.as_mut())
            .is_some_and(|s| replace_non_empty(s, text)),
    };
    if !changed {
        return Ok(None);
    }
    Ok(Some(serde_json::to_value(draft)?))
}

fn replace_non_empty(slot: &mut String, text: &str) -> bool {
    if slot.is_empty() {
        return false;
    }
    *slot = text.to_owned();
    true
}

fn replace_goal_text(slot: &mut Value, text: &str) -> Result<bool> {
    if plain_goal_text(slot)?.is_empty() {
        return Ok(false);
    }
    *slot = goal_text_replacement(text);
    Ok(true)
}

fn replace_opt_goal_text(slot: Option<&mut Value>, text: &str) -> Result<bool> {
    match slot {
        Some(val) => replace_goal_text(val, text),
        None => Ok(false),
    }
}

async fn select_goal_field(
    tx: &DatabaseTransaction,
    record: &OperatorRecord,
    field: &str,
) -> Result<SelectedField> {
    let goal = goal::Entity::find_by_id(record.db_id)
        .filter(goal::Column::TenantId.eq(record.tenant_id))
        .one(tx)
        .await?
        .context("record not found")?;
    let parts: Vec<_> = field.split('.').collect();
    match parts.as_slice() {
        ["title"] => select_goal_title(tx, &goal).await,
        ["not_yet_reason"] => select_goal_reason(
            &goal,
            goal.not_yet_reason.as_deref(),
            FieldColumn::NotYetReason,
            goal.not_yet_by,
        ),
        ["drop_reason"] => select_goal_reason(
            &goal,
            goal.drop_reason.as_deref(),
            FieldColumn::DropReason,
            goal.finished_by_person_id,
        ),
        ["outcome"] | ["constraints"] | ["budget", "words"] => {
            select_goal_terms_text(tx, &goal, field).await
        }
        ["gates", n, "wording"] => select_goal_gate(tx, &goal, parse_number(n)?).await,
        [
            "checks",
            n,
            f @ ("wording" | "evidence_needed" | "target_name"),
        ] => select_goal_check_field(tx, &goal, parse_number(n)?, f).await,
        [
            "checks",
            n,
            "findings",
            m,
            f @ ("evidence_note" | "evidence_link"),
        ] => select_goal_finding(tx, &goal, (parse_number(n)?, parse_number(m)?), f).await,
        [
            "suggestions",
            n,
            f @ ("words" | "read_back_line" | "reason"),
        ] => select_goal_suggestion(tx, record, parse_number(n)?, f).await,
        ["pursuits", n, f @ ("end_reason" | "goal_mode")] => {
            select_goal_pursuit(tx, &goal, parse_number(n)?, f).await
        }
        _ => bail!("unknown field; fields: {}", goal_family_fields("goal")),
    }
}

fn select_goal_reason(
    goal: &goal::Model,
    value: Option<&str>,
    column: FieldColumn,
    writer_person: Option<Uuid>,
) -> Result<SelectedField> {
    ensure!(value.is_some_and(|s| !s.is_empty()), "nothing to erase");
    Ok(SelectedField {
        rows: FieldRows::builder()
            .table(FieldTable::Goal)
            .column(column)
            .ids(vec![goal.id])
            .build(),
        writer_person,
        writer_agent: None,
    })
}

async fn current_terms_writer(tx: &DatabaseTransaction, goal: &goal::Model) -> Result<Uuid> {
    let current = GoalTermsRepository::builder()
        .connection(tx)
        .build()
        .at_version(goal.id, goal.terms_version)
        .await?
        .context("goal terms not found")?;
    Ok(current.made_by_person_id)
}

async fn select_goal_title(tx: &DatabaseTransaction, goal: &goal::Model) -> Result<SelectedField> {
    ensure!(!goal.title.is_empty(), "nothing to erase");
    let writer = current_terms_writer(tx, goal).await?;
    Ok(SelectedField {
        rows: FieldRows::builder()
            .table(FieldTable::Goal)
            .column(FieldColumn::Title)
            .ids(vec![goal.id])
            .build(),
        writer_person: Some(writer),
        writer_agent: None,
    })
}

async fn select_goal_terms_text(
    tx: &DatabaseTransaction,
    goal: &goal::Model,
    field: &str,
) -> Result<SelectedField> {
    let all = GoalTermsRepository::builder()
        .connection(tx)
        .build()
        .for_goals(goal.tenant_id, &[goal.id])
        .await?;
    let current = all
        .iter()
        .find(|t| t.version == goal.terms_version)
        .context("goal terms not found")?;
    let writer = current.made_by_person_id;
    let current_val = terms_value_for(current, field).context("nothing to erase")?;
    ensure!(
        !plain_goal_text(current_val)?.is_empty(),
        "nothing to erase"
    );
    let ids: Vec<Uuid> = all
        .iter()
        .filter(|t| {
            terms_value_for(t, field)
                .and_then(|v| plain_goal_text(v).ok())
                .is_some_and(|s| !s.is_empty())
        })
        .map(|t| t.id)
        .collect();
    let column = match field {
        "outcome" => FieldColumn::Outcome,
        "constraints" => FieldColumn::Constraints,
        _ => FieldColumn::BudgetWords,
    };
    Ok(SelectedField {
        rows: FieldRows::builder()
            .table(FieldTable::GoalTerms)
            .column(column)
            .ids(ids)
            .target(Some(JsonTarget::GoalText))
            .build(),
        writer_person: Some(writer),
        writer_agent: None,
    })
}

fn terms_value_for<'a>(terms: &'a terms::Model, field: &str) -> Option<&'a Value> {
    match field {
        "outcome" => Some(&terms.outcome),
        "constraints" => terms.constraints.as_ref(),
        _ => terms.budget_words.as_ref(),
    }
}

async fn select_goal_gate(
    tx: &DatabaseTransaction,
    goal: &goal::Model,
    number: i64,
) -> Result<SelectedField> {
    let all = GoalTermsRepository::builder()
        .connection(tx)
        .build()
        .for_goals(goal.tenant_id, &[goal.id])
        .await?;
    let current = all
        .iter()
        .find(|t| t.version == goal.terms_version)
        .context("goal terms not found")?;
    let writer = current.made_by_person_id;
    let index = usize::try_from(number - 1).context("invalid gate number")?;
    let gate = current
        .gates
        .as_array()
        .and_then(|gates| gates.get(index))
        .context("nothing to erase")?;
    let gate_id = gate["id"].as_str().context("invalid gate")?.to_owned();
    ensure!(
        !plain_goal_text(&gate["wording"])?.is_empty(),
        "nothing to erase"
    );
    let ids: Vec<Uuid> = all
        .iter()
        .filter(|t| {
            t.gates.as_array().is_some_and(|gates| {
                gates.iter().any(|g| {
                    g["id"].as_str() == Some(&gate_id)
                        && plain_goal_text(&g["wording"]).is_ok_and(|s| !s.is_empty())
                })
            })
        })
        .map(|t| t.id)
        .collect();
    Ok(SelectedField {
        rows: FieldRows::builder()
            .table(FieldTable::GoalTerms)
            .column(FieldColumn::Gates)
            .ids(ids)
            .target(Some(JsonTarget::GateById(gate_id)))
            .build(),
        writer_person: Some(writer),
        writer_agent: None,
    })
}

async fn select_goal_check_field(
    tx: &DatabaseTransaction,
    goal: &goal::Model,
    number: i64,
    field: &str,
) -> Result<SelectedField> {
    let check_id = GoalCheckRepository::builder()
        .connection(tx)
        .build()
        .for_goal(goal.id)
        .await?
        .into_iter()
        .find(|c| c.number == number)
        .context("nothing to erase")?
        .id;
    let all = term_check::Entity::find()
        .filter(term_check::Column::TenantId.eq(goal.tenant_id))
        .filter(term_check::Column::GoalId.eq(goal.id))
        .filter(term_check::Column::CheckId.eq(check_id))
        .all(tx)
        .await?;
    let current = all
        .iter()
        .find(|c| c.version == goal.terms_version)
        .context("nothing to erase")?;
    let has_value = |row: &term_check::Model| -> bool {
        match field {
            "wording" => plain_goal_text(&row.wording).is_ok_and(|s| !s.is_empty()),
            "evidence_needed" => row
                .evidence_needed
                .as_ref()
                .and_then(|v| plain_goal_text(v).ok())
                .is_some_and(|s| !s.is_empty()),
            _ => row.target_name.as_deref().is_some_and(|s| !s.is_empty()),
        }
    };
    ensure!(has_value(current), "nothing to erase");
    let keys: Vec<RowKey> = all
        .into_iter()
        .filter(has_value)
        .map(|row| RowKey::GoalTermCheck {
            goal_id: row.goal_id,
            version: row.version,
            check_id: row.check_id,
        })
        .collect();
    let (column, target) = match field {
        "wording" => (FieldColumn::Wording, Some(JsonTarget::GoalText)),
        "evidence_needed" => (FieldColumn::EvidenceNeeded, Some(JsonTarget::GoalText)),
        _ => (FieldColumn::TargetName, None),
    };
    Ok(SelectedField {
        rows: FieldRows::builder()
            .table(FieldTable::GoalTermCheck)
            .column(column)
            .keys(keys)
            .target(target)
            .build(),
        writer_person: Some(current_terms_writer(tx, goal).await?),
        writer_agent: None,
    })
}

async fn select_goal_finding(
    tx: &DatabaseTransaction,
    goal: &goal::Model,
    (check_num, finding_num): (i64, i64),
    field: &str,
) -> Result<SelectedField> {
    let check_sub = Query::select()
        .column(goal_check::Column::Id)
        .from(goal_check::Entity)
        .and_where(goal_check::Column::TenantId.eq(goal.tenant_id))
        .and_where(goal_check::Column::GoalId.eq(goal.id))
        .and_where(goal_check::Column::Number.eq(check_num))
        .to_owned();
    let column = if field == "evidence_note" {
        FieldColumn::EvidenceNote
    } else {
        FieldColumn::EvidenceLink
    };
    let mut query = select(FieldTable::GoalFinding, goal.tenant_id);
    query
        .and_where(Expr::col(FieldColumn::CheckId).in_subquery(check_sub))
        .and_where(Expr::col(FieldColumn::Number).eq(finding_num));
    let row = tx.query_one(&query).await?.context("nothing to erase")?;
    let val: Option<String> = row.try_get("", &column.to_string())?;
    ensure!(val.is_some_and(|s| !s.is_empty()), "nothing to erase");
    let evidence_agent: Option<Uuid> = row.try_get("", "evidence_agent_id")?;
    let agent: Option<Uuid> = row.try_get("", "agent_id")?;
    let person: Uuid = row.try_get("", "person_id")?;
    let writer_agent = evidence_agent.or(agent);
    let writer_person = writer_agent.is_none().then_some(person);
    Ok(SelectedField {
        rows: FieldRows::builder()
            .table(FieldTable::GoalFinding)
            .column(column)
            .ids(vec![row.try_get("", "id")?])
            .build(),
        writer_person,
        writer_agent,
    })
}

async fn select_goal_suggestion(
    tx: &DatabaseTransaction,
    record: &OperatorRecord,
    number: i64,
    field: &str,
) -> Result<SelectedField> {
    let column = match field {
        "words" => FieldColumn::Words,
        "read_back_line" => FieldColumn::ReadBackLine,
        _ => FieldColumn::DeclineReason,
    };
    let mut query = select(FieldTable::Suggestion, record.tenant_id);
    query
        .and_where(Expr::col(FieldColumn::SpaceId).eq(record.space_id))
        .and_where(Expr::col(FieldColumn::GoalId).eq(record.db_id))
        .and_where(Expr::col(FieldColumn::Number).eq(number));
    let row = tx.query_one(&query).await?.context("nothing to erase")?;
    let val: Option<String> = row.try_get("", &column.to_string())?;
    ensure!(val.is_some_and(|s| !s.is_empty()), "nothing to erase");
    let (writer_person, writer_agent) = match field {
        "words" => (row.try_get("", "author_person_id")?, None),
        "read_back_line" => (None, row.try_get("", "recipient_agent_id")?),
        _ => {
            let agent = row
                .try_get::<Option<Uuid>>("", "answering_agent_id")?
                .or(row.try_get("", "recipient_agent_id")?);
            (None, agent)
        }
    };
    Ok(SelectedField {
        rows: FieldRows::builder()
            .table(FieldTable::Suggestion)
            .column(column)
            .ids(vec![row.try_get("", "id")?])
            .build(),
        writer_person,
        writer_agent,
    })
}

pub(super) async fn goal_pursuit_at(
    tx: &DatabaseTransaction,
    tenant_id: Uuid,
    goal_id: Uuid,
    number: i64,
) -> Result<Option<pursuit::Model>> {
    let index = u64::try_from(number - 1).context("invalid pursuit number")?;
    Ok(pursuit::Entity::find()
        .filter(pursuit::Column::TenantId.eq(tenant_id))
        .filter(pursuit::Column::GoalId.eq(goal_id))
        .order_by_asc(pursuit::Column::StartedAt)
        .order_by_asc(pursuit::Column::Id)
        .offset(index)
        .limit(1)
        .one(tx)
        .await?)
}

async fn select_goal_pursuit(
    tx: &DatabaseTransaction,
    goal: &goal::Model,
    number: i64,
    field: &str,
) -> Result<SelectedField> {
    let row = goal_pursuit_at(tx, goal.tenant_id, goal.id, number)
        .await?
        .context("nothing to erase")?;
    if field == "end_reason" {
        ensure!(
            row.end_reason_code.is_none(),
            "end_reason is a code, not erasable text"
        );
        ensure!(
            row.end_reason.as_deref().is_some_and(|s| !s.is_empty()),
            "nothing to erase"
        );
        return Ok(SelectedField {
            rows: FieldRows::builder()
                .table(FieldTable::GoalPursuit)
                .column(FieldColumn::EndReason)
                .ids(vec![row.id])
                .build(),
            writer_person: Some(row.sponsor_person_id),
            writer_agent: None,
        });
    }
    ensure!(
        row.goal_mode.as_deref().is_some_and(|s| !s.is_empty()),
        "nothing to erase"
    );
    Ok(SelectedField {
        rows: FieldRows::builder()
            .table(FieldTable::GoalPursuit)
            .column(FieldColumn::GoalMode)
            .ids(vec![row.id])
            .build(),
        writer_person: None,
        writer_agent: Some(row.agent_id),
    })
}

async fn select_plan_field(
    tx: &DatabaseTransaction,
    record: &OperatorRecord,
    field: &str,
) -> Result<SelectedField> {
    let named = plan::Entity::find_by_id(record.db_id)
        .filter(plan::Column::TenantId.eq(record.tenant_id))
        .one(tx)
        .await?
        .context("record not found")?;
    let prior_ids: Vec<Uuid> = plan::Entity::find()
        .select_only()
        .column(plan::Column::Id)
        .filter(plan::Column::TenantId.eq(record.tenant_id))
        .filter(plan::Column::GoalId.eq(record.outermost_id))
        .filter(plan::Column::Number.lte(named.number))
        .into_tuple()
        .all(tx)
        .await?;
    let parts: Vec<_> = field.split('.').collect();
    match parts.as_slice() {
        ["reason"] => {
            ensure!(!named.reason.is_empty(), "nothing to erase");
            let ids: Vec<Uuid> = plan::Entity::find()
                .select_only()
                .column(plan::Column::Id)
                .filter(plan::Column::TenantId.eq(record.tenant_id))
                .filter(plan::Column::Id.is_in(prior_ids))
                .filter(plan::Column::Reason.ne(""))
                .into_tuple()
                .all(tx)
                .await?;
            Ok(SelectedField {
                rows: FieldRows::builder()
                    .table(FieldTable::GoalPlan)
                    .column(FieldColumn::Reason)
                    .ids(ids)
                    .build(),
                writer_person: Some(named.person_id),
                writer_agent: Some(named.agent_id),
            })
        }
        ["milestones", n, "name"] => {
            select_plan_milestone(tx, record, &named, &prior_ids, parse_number(n)?).await
        }
        ["items", n, "brief"] => {
            select_plan_item(tx, record, &named, &prior_ids, parse_number(n)?).await
        }
        _ => bail!("unknown field; fields: {}", goal_family_fields("plan")),
    }
}

async fn select_plan_milestone(
    tx: &DatabaseTransaction,
    record: &OperatorRecord,
    named: &plan::Model,
    prior_ids: &[Uuid],
    number: i64,
) -> Result<SelectedField> {
    let mut query = select(FieldTable::GoalPlanMilestone, record.tenant_id);
    query
        .and_where(Expr::col(FieldColumn::PlanId).eq(named.id))
        .and_where(Expr::col(FieldColumn::Number).eq(number));
    let row = tx.query_one(&query).await?.context("nothing to erase")?;
    let name: String = row.try_get("", "name")?;
    ensure!(!name.is_empty(), "nothing to erase");
    let mut earlier = select(FieldTable::GoalPlanMilestone, record.tenant_id);
    earlier
        .and_where(Expr::col(FieldColumn::PlanId).is_in(prior_ids.iter().copied()))
        .and_where(Expr::col(FieldColumn::Number).eq(number))
        .and_where(Expr::col(FieldColumn::Name).ne(""));
    let keys = tx
        .query_all(&earlier)
        .await?
        .into_iter()
        .map(|r| {
            Ok(RowKey::PlanMilestone {
                plan_id: r.try_get("", "plan_id")?,
                number: r.try_get("", "number")?,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(SelectedField {
        rows: FieldRows::builder()
            .table(FieldTable::GoalPlanMilestone)
            .column(FieldColumn::Name)
            .keys(keys)
            .build(),
        writer_person: Some(named.person_id),
        writer_agent: Some(named.agent_id),
    })
}

async fn select_plan_item(
    tx: &DatabaseTransaction,
    record: &OperatorRecord,
    named: &plan::Model,
    prior_ids: &[Uuid],
    number: i64,
) -> Result<SelectedField> {
    let pos = i32::try_from(number - 1).context("invalid item position")?;
    let mut query = select(FieldTable::GoalPlanItem, record.tenant_id);
    query
        .and_where(Expr::col(FieldColumn::PlanId).eq(named.id))
        .and_where(Expr::col(FieldColumn::Position).eq(pos));
    let row = tx.query_one(&query).await?.context("nothing to erase")?;
    let brief: Option<String> = row.try_get("", "brief")?;
    ensure!(brief.is_some_and(|s| !s.is_empty()), "nothing to erase");
    let task_id: Uuid = row.try_get("", "task_id")?;
    let mut earlier = select(FieldTable::GoalPlanItem, record.tenant_id);
    earlier
        .and_where(Expr::col(FieldColumn::PlanId).is_in(prior_ids.iter().copied()))
        .and_where(Expr::col(FieldColumn::TaskId).eq(task_id))
        .and_where(Expr::col(FieldColumn::Brief).is_not_null())
        .and_where(Expr::col(FieldColumn::Brief).ne(""));
    let keys = tx
        .query_all(&earlier)
        .await?
        .into_iter()
        .map(|r| {
            Ok(RowKey::PlanItem {
                plan_id: r.try_get("", "plan_id")?,
                task_id: r.try_get("", "task_id")?,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(SelectedField {
        rows: FieldRows::builder()
            .table(FieldTable::GoalPlanItem)
            .column(FieldColumn::Brief)
            .keys(keys)
            .build(),
        writer_person: Some(named.person_id),
        writer_agent: Some(named.agent_id),
    })
}

async fn select_round_field(
    tx: &DatabaseTransaction,
    record: &OperatorRecord,
    field: &str,
) -> Result<SelectedField> {
    let round = round::Entity::find_by_id(record.db_id)
        .filter(round::Column::TenantId.eq(record.tenant_id))
        .one(tx)
        .await?
        .context("record not found")?;
    let parts: Vec<_> = field.split('.').collect();
    match parts.as_slice() {
        ["headline"] | ["plan_read_back"] => {
            let (column, val) = if field == "headline" {
                (FieldColumn::Headline, Some(round.headline.as_str()))
            } else {
                (FieldColumn::PlanReadBack, round.plan_read_back.as_deref())
            };
            ensure!(val.is_some_and(|s| !s.is_empty()), "nothing to erase");
            Ok(SelectedField {
                rows: FieldRows::builder()
                    .table(FieldTable::GoalRound)
                    .column(column)
                    .ids(vec![round.id])
                    .build(),
                writer_person: Some(round.person_id),
                writer_agent: Some(round.agent_id),
            })
        }
        [
            "decisions",
            n,
            f @ ("choice" | "reason" | "alternatives_ruled_out" | "dead_ends"),
        ] => select_round_decision(tx, record.tenant_id, &round, parse_number(n)?, f).await,
        ["found", n, f @ ("words" | "evidence_link")] => {
            select_round_found(tx, record.tenant_id, &round, parse_number(n)?, f).await
        }
        _ => bail!("unknown field; fields: {}", goal_family_fields("round")),
    }
}

async fn select_round_decision(
    tx: &DatabaseTransaction,
    tenant_id: Uuid,
    round: &round::Model,
    number: i64,
    field: &str,
) -> Result<SelectedField> {
    let row = round_decision::Entity::find()
        .filter(round_decision::Column::TenantId.eq(tenant_id))
        .filter(round_decision::Column::RoundId.eq(round.id))
        .filter(round_decision::Column::Number.eq(number))
        .one(tx)
        .await?
        .context("nothing to erase")?;
    let (column, val) = match field {
        "choice" => (FieldColumn::Choice, Some(row.choice.as_str())),
        "reason" => (FieldColumn::Reason, row.reason.as_deref()),
        "alternatives_ruled_out" => (
            FieldColumn::AlternativesRuledOut,
            row.alternatives_ruled_out.as_deref(),
        ),
        _ => (FieldColumn::DeadEnds, row.dead_ends.as_deref()),
    };
    ensure!(val.is_some_and(|s| !s.is_empty()), "nothing to erase");
    Ok(SelectedField {
        rows: FieldRows::builder()
            .table(FieldTable::GoalRoundDecision)
            .column(column)
            .keys(vec![RowKey::RoundDecision {
                round_id: row.round_id,
                position: row.position,
            }])
            .build(),
        writer_person: Some(round.person_id),
        writer_agent: Some(round.agent_id),
    })
}

async fn select_round_found(
    tx: &DatabaseTransaction,
    tenant_id: Uuid,
    round: &round::Model,
    number: i64,
    field: &str,
) -> Result<SelectedField> {
    let pos = i32::try_from(number - 1).context("invalid found position")?;
    let row = round_found::Entity::find()
        .filter(round_found::Column::TenantId.eq(tenant_id))
        .filter(round_found::Column::RoundId.eq(round.id))
        .filter(round_found::Column::Position.eq(pos))
        .one(tx)
        .await?
        .context("nothing to erase")?;
    let (column, val) = if field == "words" {
        (FieldColumn::Words, Some(row.words.as_str()))
    } else {
        (FieldColumn::EvidenceLink, row.evidence_link.as_deref())
    };
    ensure!(val.is_some_and(|s| !s.is_empty()), "nothing to erase");
    Ok(SelectedField {
        rows: FieldRows::builder()
            .table(FieldTable::GoalRoundFound)
            .column(column)
            .keys(vec![RowKey::RoundFound {
                round_id: row.round_id,
                position: row.position,
            }])
            .build(),
        writer_person: Some(round.person_id),
        writer_agent: Some(round.agent_id),
    })
}

async fn select_update_field(
    tx: &DatabaseTransaction,
    record: &OperatorRecord,
    field: &str,
) -> Result<SelectedField> {
    let row = goal_update::Entity::find_by_id(record.db_id)
        .filter(goal_update::Column::TenantId.eq(record.tenant_id))
        .one(tx)
        .await?
        .context("record not found")?;
    let parts: Vec<_> = field.split('.').collect();
    match parts.as_slice() {
        ["headline"] | ["plan"] | ["remaining"] | ["next"] | ["stopped"] => {
            let (column, val) = match field {
                "headline" => (FieldColumn::Headline, Some(row.headline.as_str())),
                "plan" => (FieldColumn::Plan, row.plan.as_deref()),
                "remaining" => (FieldColumn::Remaining, row.remaining.as_deref()),
                "next" => (FieldColumn::Next, row.next.as_deref()),
                _ => (FieldColumn::StoppedReason, row.stopped_reason.as_deref()),
            };
            ensure!(val.is_some_and(|s| !s.is_empty()), "nothing to erase");
            Ok(SelectedField {
                rows: FieldRows::builder()
                    .table(FieldTable::GoalUpdate)
                    .column(column)
                    .ids(vec![row.id])
                    .build(),
                writer_person: Some(row.sponsor_person_id),
                writer_agent: Some(row.agent_id),
            })
        }
        ["verified", n, "text"] => {
            let index = usize::try_from(parse_number(n)? - 1).context("invalid verified index")?;
            let items: Vec<GoalUpdateVerification> = serde_json::from_value(row.verified)?;
            let item = items.get(index).context("nothing to erase")?;
            ensure!(!item.text.is_empty(), "nothing to erase");
            Ok(SelectedField {
                rows: FieldRows::builder()
                    .table(FieldTable::GoalUpdate)
                    .column(FieldColumn::Verified)
                    .ids(vec![row.id])
                    .target(Some(JsonTarget::UpdateVerification(index)))
                    .build(),
                writer_person: Some(row.sponsor_person_id),
                writer_agent: Some(row.agent_id),
            })
        }
        _ => bail!("unknown field; fields: {}", goal_family_fields("update")),
    }
}

async fn select_request_field(
    tx: &DatabaseTransaction,
    record: &OperatorRecord,
    field: &str,
) -> Result<SelectedField> {
    let row = request::Entity::find_by_id(record.db_id)
        .filter(request::Column::TenantId.eq(record.tenant_id))
        .one(tx)
        .await?
        .context("record not found")?;
    let parts: Vec<_> = field.split('.').collect();
    match parts.as_slice() {
        ["prompt"] | ["why"] | ["meanwhile"] | ["if_no_answer"] => {
            select_request_prompt_family(&row, field)
        }
        ["reason"] | ["resolution_text"] => select_request_resolution_family(&row, field),
        ["options", n, "label"] => {
            let index = usize::try_from(parse_number(n)? - 1).context("invalid option index")?;
            let raw = row.options.as_ref().context("nothing to erase")?;
            let items: Vec<Value> = serde_json::from_value(raw.clone())?;
            let label = items
                .get(index)
                .and_then(|item| item.get("label"))
                .and_then(Value::as_str)
                .context("nothing to erase")?;
            ensure!(!label.is_empty(), "nothing to erase");
            Ok(SelectedField {
                rows: FieldRows::builder()
                    .table(FieldTable::Request)
                    .column(FieldColumn::Options)
                    .ids(vec![row.id])
                    .target(Some(JsonTarget::RequestOption(index)))
                    .build(),
                writer_person: Some(row.requested_by),
                writer_agent: row.requester_agent_id,
            })
        }
        ["values", n, "value"] | ["details", n, "value"] => {
            select_request_approval_value(&row, parts[0], parse_number(n)?)
        }
        ["relays", n, "quote"] => select_request_relay(tx, &row, parse_number(n)?).await,
        ["hand_offs", n, "reason"] => select_request_hand_off(tx, &row, parse_number(n)?).await,
        ["versions", n, rest @ ..] => {
            select_proposal_version_field(tx, &row, parse_number(n)?, rest).await
        }
        _ => bail!("unknown field; fields: {}", goal_family_fields("request")),
    }
}

fn select_request_prompt_family(row: &request::Model, field: &str) -> Result<SelectedField> {
    if field == "prompt"
        && matches!(
            row.kind.as_str(),
            "ownership" | "goal_proposal" | "goal_change" | "result"
        )
    {
        bail!(
            "request prompt of kind {} is a copy; erase the source field",
            row.kind
        );
    }
    let (column, val) = match field {
        "prompt" => (FieldColumn::Prompt, row.prompt.as_deref()),
        "why" => (FieldColumn::Why, row.why.as_deref()),
        "meanwhile" => (FieldColumn::Meanwhile, row.meanwhile.as_deref()),
        _ => (
            FieldColumn::IfNoAnswerText,
            row.if_no_answer_text.as_deref(),
        ),
    };
    ensure!(val.is_some_and(|s| !s.is_empty()), "nothing to erase");
    Ok(SelectedField {
        rows: FieldRows::builder()
            .table(FieldTable::Request)
            .column(column)
            .ids(vec![row.id])
            .build(),
        writer_person: Some(row.requested_by),
        writer_agent: row.requester_agent_id,
    })
}

fn select_request_resolution_family(row: &request::Model, field: &str) -> Result<SelectedField> {
    let (column, val) = if field == "reason" {
        ensure!(
            row.reason_code.is_none(),
            "reason is a code, not erasable text"
        );
        (FieldColumn::Reason, row.reason.as_deref())
    } else {
        (FieldColumn::ResolutionText, row.resolution_text.as_deref())
    };
    ensure!(val.is_some_and(|s| !s.is_empty()), "nothing to erase");
    Ok(SelectedField {
        rows: FieldRows::builder()
            .table(FieldTable::Request)
            .column(column)
            .ids(vec![row.id])
            .build(),
        writer_person: Some(row.decided_by.unwrap_or(row.requested_by)),
        writer_agent: None,
    })
}

fn select_request_approval_value(
    row: &request::Model,
    which: &str,
    number: i64,
) -> Result<SelectedField> {
    ensure!(
        matches!(row.kind.as_str(), "approval" | "agent_join"),
        "{which} is only erasable on approval or agent_join requests"
    );
    if row.operation.is_some() && row.status == "pending" {
        bail!("pending control approval {which} cannot be erased until resolved");
    }
    let index = usize::try_from(number - 1).context("invalid item index")?;
    let (column, raw) = if which == "values" {
        (FieldColumn::Values, row.values.as_ref())
    } else {
        (FieldColumn::Details, row.details.as_ref())
    };
    let raw = raw.context("nothing to erase")?;
    let items_value = match raw {
        Value::Object(map) => map.get("values").context("nothing to erase")?.clone(),
        other => other.clone(),
    };
    let Ok(items) = serde_json::from_value::<Vec<Value>>(items_value) else {
        bail!("nothing to erase");
    };
    let val = items
        .get(index)
        .and_then(|item| item.get("value"))
        .and_then(Value::as_str)
        .context("nothing to erase")?;
    ensure!(!val.is_empty(), "nothing to erase");
    Ok(SelectedField {
        rows: FieldRows::builder()
            .table(FieldTable::Request)
            .column(column)
            .ids(vec![row.id])
            .target(Some(JsonTarget::ApprovalValue(index)))
            .build(),
        writer_person: Some(row.requested_by),
        writer_agent: row.requester_agent_id,
    })
}

async fn select_request_relay(
    tx: &DatabaseTransaction,
    req: &request::Model,
    number: i64,
) -> Result<SelectedField> {
    let index = u64::try_from(number - 1).context("invalid relay number")?;
    let row = relay::Entity::find()
        .filter(relay::Column::TenantId.eq(req.tenant_id))
        .filter(relay::Column::RequestId.eq(req.id))
        .order_by_asc(relay::Column::CreatedAt)
        .order_by_asc(relay::Column::Id)
        .offset(index)
        .limit(1)
        .one(tx)
        .await?
        .context("nothing to erase")?;
    ensure!(
        row.quote.as_deref().is_some_and(|s| !s.is_empty()),
        "nothing to erase"
    );
    Ok(SelectedField {
        rows: FieldRows::builder()
            .table(FieldTable::RequestRelay)
            .column(FieldColumn::Quote)
            .ids(vec![row.id])
            .build(),
        writer_person: Some(row.person_id),
        writer_agent: None,
    })
}

async fn select_request_hand_off(
    tx: &DatabaseTransaction,
    req: &request::Model,
    number: i64,
) -> Result<SelectedField> {
    let index = u64::try_from(number - 1).context("invalid hand_off number")?;
    let row = assignment::Entity::find()
        .filter(assignment::Column::TenantId.eq(req.tenant_id))
        .filter(assignment::Column::RequestId.eq(req.id))
        .order_by_asc(assignment::Column::CreatedAt)
        .order_by_asc(assignment::Column::Id)
        .offset(index)
        .limit(1)
        .one(tx)
        .await?
        .context("nothing to erase")?;
    ensure!(
        row.reason.as_deref().is_some_and(|s| !s.is_empty()),
        "nothing to erase"
    );
    Ok(SelectedField {
        rows: FieldRows::builder()
            .table(FieldTable::RequestAssignment)
            .column(FieldColumn::Reason)
            .ids(vec![row.id])
            .build(),
        writer_person: row.by_person_id,
        writer_agent: None,
    })
}

async fn select_proposal_version_field(
    tx: &DatabaseTransaction,
    req: &request::Model,
    version_num: i64,
    rest: &[&str],
) -> Result<SelectedField> {
    let all = proposal_version::Entity::find()
        .filter(proposal_version::Column::TenantId.eq(req.tenant_id))
        .filter(proposal_version::Column::RequestId.eq(req.id))
        .all(tx)
        .await?;
    let named = all
        .iter()
        .find(|v| v.version == version_num)
        .context("nothing to erase")?;
    match rest {
        ["rationale"] => {
            ensure!(!named.rationale.is_empty(), "nothing to erase");
            select_proposal_version_text(
                named,
                FieldColumn::Rationale,
                all.iter()
                    .filter(|v| !v.rationale.is_empty())
                    .map(proposal_version_key)
                    .collect(),
            )
        }
        ["drop_reason"] => {
            ensure!(
                named.drop_reason.as_deref().is_some_and(|s| !s.is_empty()),
                "nothing to erase"
            );
            if is_approved_goal_change(req)
                && goal_has_drop_reason(tx, req.tenant_id, req.goal_id).await?
            {
                bail!(
                    "request drop_reason of an approved goal_change is materialized on the goal; erase drop_reason on the goal"
                );
            }
            select_proposal_version_text(
                named,
                FieldColumn::DropReason,
                all.iter()
                    .filter(|v| v.drop_reason.as_deref().is_some_and(|s| !s.is_empty()))
                    .map(proposal_version_key)
                    .collect(),
            )
        }
        ["draft", goal_field @ ..] => {
            if req.kind == "goal_proposal" {
                bail!(
                    "request draft of kind {} is a copy; erase the source field on the goal",
                    req.kind
                );
            }
            select_proposal_draft_field(tx, req, named, &all, goal_field).await
        }
        _ => bail!("unknown field; fields: {}", goal_family_fields("request")),
    }
}

fn proposal_version_key(v: &proposal_version::Model) -> RowKey {
    RowKey::ProposalVersion {
        request_id: v.request_id,
        version: v.version,
    }
}

fn select_proposal_version_text(
    named: &proposal_version::Model,
    column: FieldColumn,
    keys: Vec<RowKey>,
) -> Result<SelectedField> {
    Ok(SelectedField {
        rows: FieldRows::builder()
            .table(FieldTable::GoalProposalVersion)
            .column(column)
            .keys(keys)
            .build(),
        writer_person: Some(named.author_person_id),
        writer_agent: named.author_agent_id,
    })
}

fn is_approved_goal_change(req: &request::Model) -> bool {
    req.kind == "goal_change"
        && req.status == "resolved"
        && req.resolution_decision.as_deref() == Some("approve_goal")
}

async fn goal_has_drop_reason(
    tx: &DatabaseTransaction,
    tenant_id: Uuid,
    goal_id: Option<Uuid>,
) -> Result<bool> {
    let Some(goal_id) = goal_id else {
        return Ok(false);
    };
    Ok(goal::Entity::find_by_id(goal_id)
        .filter(goal::Column::TenantId.eq(tenant_id))
        .one(tx)
        .await?
        .is_some_and(|g| g.drop_reason.as_deref().is_some_and(|s| !s.is_empty())))
}

async fn select_proposal_draft_field(
    tx: &DatabaseTransaction,
    req: &request::Model,
    named: &proposal_version::Model,
    all: &[proposal_version::Model],
    goal_field: &[&str],
) -> Result<SelectedField> {
    let raw = named.draft.as_ref().context("nothing to erase")?;
    let target = proposal_draft_target(tx, req.goal_id, raw, goal_field).await?;
    ensure!(
        rewrite_draft(raw.clone(), &target, "x")?.is_some(),
        "nothing to erase"
    );
    if is_approved_goal_change(req) {
        bail!(
            "request draft of an approved goal_change is materialized on the goal; erase the source field on the goal"
        );
    }
    if let Some(goal_id) = req.goal_id
        && draft_field_matches_goal_terms(tx, req.tenant_id, goal_id, all, &target).await?
    {
        bail!("request draft field is a copy; erase the source field on the goal");
    }
    let mut keys = Vec::new();
    for version in all {
        if let Some(v_raw) = version.draft.as_ref()
            && rewrite_draft(v_raw.clone(), &target, "x")?.is_some()
        {
            keys.push(RowKey::ProposalVersion {
                request_id: version.request_id,
                version: version.version,
            });
        }
    }
    Ok(SelectedField {
        rows: FieldRows::builder()
            .table(FieldTable::GoalProposalVersion)
            .column(FieldColumn::Draft)
            .keys(keys)
            .target(Some(JsonTarget::ProposalDraft(target)))
            .build(),
        writer_person: Some(named.author_person_id),
        writer_agent: named.author_agent_id,
    })
}

async fn draft_field_matches_goal_terms(
    tx: &DatabaseTransaction,
    tenant_id: Uuid,
    goal_id: Uuid,
    all: &[proposal_version::Model],
    target: &DraftTarget,
) -> Result<bool> {
    let draft_vals = draft_target_values(all, target);
    if draft_vals.is_empty() {
        return Ok(false);
    }
    if let Some(check_id) = draft_check_id(target) {
        let rows = term_check::Entity::find()
            .filter(term_check::Column::TenantId.eq(tenant_id))
            .filter(term_check::Column::GoalId.eq(goal_id))
            .filter(term_check::Column::CheckId.eq(check_id))
            .all(tx)
            .await?;
        return Ok(rows
            .iter()
            .filter_map(|row| term_check_target_text(row, target))
            .any(|val| draft_vals.contains(&val)));
    }
    let rows = GoalTermsRepository::builder()
        .connection(tx)
        .build()
        .for_goals(tenant_id, &[goal_id])
        .await?;
    Ok(rows
        .iter()
        .filter_map(|row| terms_target_text(row, target))
        .any(|val| draft_vals.contains(&val)))
}

fn draft_check_id(target: &DraftTarget) -> Option<Uuid> {
    match *target {
        DraftTarget::CheckWording(id)
        | DraftTarget::CheckEvidenceNeeded(id)
        | DraftTarget::CheckTargetName(id) => Some(id),
        _ => None,
    }
}

fn draft_target_values(all: &[proposal_version::Model], target: &DraftTarget) -> Vec<String> {
    let mut vals = Vec::new();
    for version in all {
        let Some(raw) = version.draft.as_ref() else {
            continue;
        };
        let Ok(draft) = serde_json::from_value::<Draft>(raw.clone()) else {
            continue;
        };
        if let Some(check_id) = draft_check_id(target) {
            vals.extend(
                draft
                    .checks
                    .iter()
                    .find(|c| c.check_id == check_id)
                    .and_then(|c| term_check_target_text(c, target)),
            );
        } else if let Some(val) = terms_target_text(&draft.terms, target) {
            vals.push(val);
        }
    }
    vals
}

fn terms_target_text(row: &terms::Model, target: &DraftTarget) -> Option<String> {
    let non_empty = |v: &Value| plain_goal_text(v).ok().filter(|s| !s.is_empty());
    match target {
        DraftTarget::Title => (!row.title.is_empty()).then(|| row.title.clone()),
        DraftTarget::Outcome => non_empty(&row.outcome),
        DraftTarget::Constraints => row.constraints.as_ref().and_then(non_empty),
        DraftTarget::BudgetWords => row.budget_words.as_ref().and_then(non_empty),
        DraftTarget::GateById(gate_id) => row
            .gates
            .as_array()
            .and_then(|gates| {
                gates
                    .iter()
                    .find(|g| g["id"].as_str() == Some(gate_id.as_str()))
            })
            .and_then(|g| non_empty(&g["wording"])),
        _ => None,
    }
}

fn term_check_target_text(row: &term_check::Model, target: &DraftTarget) -> Option<String> {
    let non_empty = |v: &Value| plain_goal_text(v).ok().filter(|s| !s.is_empty());
    match target {
        DraftTarget::CheckWording(_) => non_empty(&row.wording),
        DraftTarget::CheckEvidenceNeeded(_) => row.evidence_needed.as_ref().and_then(non_empty),
        DraftTarget::CheckTargetName(_) => row
            .target_name
            .as_deref()
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
        _ => None,
    }
}

async fn proposal_draft_target(
    tx: &DatabaseTransaction,
    goal_id: Option<Uuid>,
    raw: &Value,
    goal_field: &[&str],
) -> Result<DraftTarget> {
    let draft: Draft = serde_json::from_value(raw.clone())?;
    Ok(match goal_field {
        ["title"] => DraftTarget::Title,
        ["outcome"] => DraftTarget::Outcome,
        ["constraints"] => DraftTarget::Constraints,
        ["budget", "words"] => DraftTarget::BudgetWords,
        ["gates", n, "wording"] => {
            let index = usize::try_from(parse_number(n)? - 1).context("invalid gate number")?;
            let gate = draft
                .terms
                .gates
                .as_array()
                .and_then(|g| g.get(index))
                .context("nothing to erase")?;
            let gate_id = gate["id"].as_str().context("invalid gate")?.to_owned();
            DraftTarget::GateById(gate_id)
        }
        [
            "checks",
            n,
            f @ ("wording" | "evidence_needed" | "target_name"),
        ] => {
            let check_num = parse_number(n)?;
            let check_id = match draft.identities.iter().find(|c| c.number == check_num) {
                Some(c) => c.id,
                None => {
                    let goal_id = goal_id.context("nothing to erase")?;
                    GoalCheckRepository::builder()
                        .connection(tx)
                        .build()
                        .for_goal(goal_id)
                        .await?
                        .into_iter()
                        .find(|c| c.number == check_num)
                        .context("nothing to erase")?
                        .id
                }
            };
            match *f {
                "wording" => DraftTarget::CheckWording(check_id),
                "evidence_needed" => DraftTarget::CheckEvidenceNeeded(check_id),
                _ => DraftTarget::CheckTargetName(check_id),
            }
        }
        _ => bail!("unknown field; fields: {}", goal_family_fields("request")),
    })
}

pub(super) async fn apply_composite_key_rows(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    rows: &FieldRows,
    text: &str,
) -> Result<()> {
    use FieldColumn as C;
    if rows.keys.is_empty() {
        return Ok(());
    }
    let cond = composite_keys_condition(&rows.keys);
    let Some(target) = &rows.target else {
        let mut update = Query::update();
        update
            .table(rows.table)
            .value(rows.column, text)
            .and_where(Expr::col(C::TenantId).eq(tenant))
            .and_where(Expr::col(rows.column).is_not_null())
            .and_where(Expr::col(rows.column).ne(""))
            .cond_where(cond);
        tx.execute(&update).await?;
        return Ok(());
    };
    let mut query = select(rows.table, tenant);
    query.cond_where(cond);
    // Each row holds a distinct JSON payload; update modified rows individually after the bulk select.
    for row in tx.query_all(&query).await? {
        let key = row_key_from_result(rows.table, &row)?;
        let Some(val) = row.try_get::<Option<Value>>("", &rows.column.to_string())? else {
            continue;
        };
        let Some(next) = rewrite_json_target(val, target, text)? else {
            continue;
        };
        let mut update = Query::update();
        update
            .table(rows.table)
            .value(rows.column, next)
            .and_where(Expr::col(C::TenantId).eq(tenant));
        filter_update_by_key(&mut update, &key);
        tx.execute(&update).await?;
    }
    Ok(())
}

fn grouped_in<K: Ord, V: Into<sea_orm::Value>>(
    groups: BTreeMap<K, Vec<V>>,
    col: FieldColumn,
    prefix: impl Fn(&K) -> Condition,
) -> Condition {
    let mut any = Condition::any();
    for (key, vals) in groups {
        any = any.add(prefix(&key).add(Expr::col(col).is_in(vals)));
    }
    any
}

fn composite_keys_condition(keys: &[RowKey]) -> Condition {
    use FieldColumn as C;
    match keys.first() {
        Some(RowKey::GoalTermCheck { .. }) => {
            let mut groups: BTreeMap<(Uuid, Uuid), Vec<i64>> = BTreeMap::new();
            for key in keys {
                if let RowKey::GoalTermCheck {
                    goal_id,
                    version,
                    check_id,
                } = key
                {
                    groups
                        .entry((*goal_id, *check_id))
                        .or_default()
                        .push(*version);
                }
            }
            grouped_in(groups, C::Version, |(goal_id, check_id)| {
                Condition::all()
                    .add(Expr::col(C::GoalId).eq(*goal_id))
                    .add(Expr::col(C::CheckId).eq(*check_id))
            })
        }
        Some(RowKey::ProposalVersion { .. }) => {
            let mut groups: BTreeMap<Uuid, Vec<i64>> = BTreeMap::new();
            for key in keys {
                if let RowKey::ProposalVersion {
                    request_id,
                    version,
                } = key
                {
                    groups.entry(*request_id).or_default().push(*version);
                }
            }
            grouped_in(groups, C::Version, |request_id| {
                Condition::all().add(Expr::col(C::RequestId).eq(*request_id))
            })
        }
        _ => composite_plan_or_round_condition(keys),
    }
}

fn composite_plan_or_round_condition(keys: &[RowKey]) -> Condition {
    use FieldColumn as C;
    match keys.first() {
        Some(RowKey::PlanItem { .. }) => {
            let mut groups: BTreeMap<Uuid, Vec<Uuid>> = BTreeMap::new();
            for key in keys {
                if let RowKey::PlanItem { plan_id, task_id } = key {
                    groups.entry(*task_id).or_default().push(*plan_id);
                }
            }
            grouped_in(groups, C::PlanId, |task_id| {
                Condition::all().add(Expr::col(C::TaskId).eq(*task_id))
            })
        }
        Some(RowKey::PlanMilestone { .. }) => {
            let mut groups: BTreeMap<i64, Vec<Uuid>> = BTreeMap::new();
            for key in keys {
                if let RowKey::PlanMilestone { plan_id, number } = key {
                    groups.entry(*number).or_default().push(*plan_id);
                }
            }
            grouped_in(groups, C::PlanId, |number| {
                Condition::all().add(Expr::col(C::Number).eq(*number))
            })
        }
        _ => {
            let mut groups: BTreeMap<Uuid, Vec<i32>> = BTreeMap::new();
            for key in keys {
                if let RowKey::RoundDecision { round_id, position }
                | RowKey::RoundFound { round_id, position } = key
                {
                    groups.entry(*round_id).or_default().push(*position);
                }
            }
            grouped_in(groups, C::Position, |round_id| {
                Condition::all().add(Expr::col(C::RoundId).eq(*round_id))
            })
        }
    }
}

fn row_key_from_result(table: FieldTable, row: &QueryResult) -> Result<RowKey> {
    Ok(match table {
        FieldTable::GoalTermCheck => RowKey::GoalTermCheck {
            goal_id: row.try_get("", "goal_id")?,
            version: row.try_get("", "version")?,
            check_id: row.try_get("", "check_id")?,
        },
        FieldTable::GoalPlanItem => RowKey::PlanItem {
            plan_id: row.try_get("", "plan_id")?,
            task_id: row.try_get("", "task_id")?,
        },
        FieldTable::GoalPlanMilestone => RowKey::PlanMilestone {
            plan_id: row.try_get("", "plan_id")?,
            number: row.try_get("", "number")?,
        },
        FieldTable::GoalProposalVersion => RowKey::ProposalVersion {
            request_id: row.try_get("", "request_id")?,
            version: row.try_get("", "version")?,
        },
        FieldTable::GoalRoundDecision => RowKey::RoundDecision {
            round_id: row.try_get("", "round_id")?,
            position: row.try_get("", "position")?,
        },
        _ => RowKey::RoundFound {
            round_id: row.try_get("", "round_id")?,
            position: row.try_get("", "position")?,
        },
    })
}

fn filter_update_by_key(query: &mut UpdateStatement, key: &RowKey) {
    use FieldColumn as C;
    match key {
        RowKey::GoalTermCheck {
            goal_id,
            version,
            check_id,
        } => {
            query
                .and_where(Expr::col(C::GoalId).eq(*goal_id))
                .and_where(Expr::col(C::Version).eq(*version))
                .and_where(Expr::col(C::CheckId).eq(*check_id));
        }
        RowKey::PlanItem { plan_id, task_id } => {
            query
                .and_where(Expr::col(C::PlanId).eq(*plan_id))
                .and_where(Expr::col(C::TaskId).eq(*task_id));
        }
        RowKey::PlanMilestone { plan_id, number } => {
            query
                .and_where(Expr::col(C::PlanId).eq(*plan_id))
                .and_where(Expr::col(C::Number).eq(*number));
        }
        RowKey::ProposalVersion {
            request_id,
            version,
        } => {
            query
                .and_where(Expr::col(C::RequestId).eq(*request_id))
                .and_where(Expr::col(C::Version).eq(*version));
        }
        RowKey::RoundDecision { round_id, position }
        | RowKey::RoundFound { round_id, position } => {
            query
                .and_where(Expr::col(C::RoundId).eq(*round_id))
                .and_where(Expr::col(C::Position).eq(*position));
        }
    }
}
