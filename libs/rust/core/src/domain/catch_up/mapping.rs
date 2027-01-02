use std::collections::{BTreeMap, BTreeSet};

use anyhow::Result;
use lorebay_storage::{Scope, ScopeKind};
use sea_orm::sea_query::{Expr, ExprTrait};
use sea_orm::{ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter, QuerySelect};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::entity::{
    indexed_change, space_knowledge_proposal as proposal, space_knowledge_version as knowledge,
    space_person_request as request, space_task_result as result,
};
use crate::{ActorKind, COMMENT_REMOVED, Event, FILE_TEXT_ADDED, RecordRef};

use super::grouping::{Anchor, LIVE_INSTANCE};

const OWNER_CHANGE_CAUSES: &[&str] = &[
    "accepted",
    "member_left",
    "member_removed",
    "person_left",
    "person_removed",
    "role_changed",
];

const IGNORED: &[&str] = &[
    "agent.declined",
    "agent.joined",
    "agent.ok_given",
    "agent.renamed",
    "comment.added",
    "comment.deleted",
    "comment.edited",
    "export.created",
    "file.bytes_freed",
    "file.linked",
    "file.removed",
    "file.report_withdrawn",
    "file.reported",
    "file.restored",
    "file.store_ended",
    "file.uploaded",
    "file.version_deleted",
    "file_version.preview_changed",
    "request.acknowledged",
    "goal.offered",
    "goal.offer_declined",
    "goal.blocked",
    "goal.unblocked",
    "goal.not_yet",
    "goal.ready_to_confirm",
    "goal.update_missed",
    "goal.period_ended",
    "goal.verifier_joined",
    "goal.goal_mode_bound",
    "goal.proposed",
    "goal_change.proposed",
    "goal_change.declined",
    "goal.approved",
    "goal.declined",
    "knowledge.declined",
    "knowledge.dismissed",
    "knowledge.erased",
    "knowledge.version_erased",
    "knowledge.marked_up_to_date",
    "knowledge.out_of_date",
    "knowledge.proposal_ended",
    "knowledge.proposal_erased",
    "knowledge.review_date_set",
    "knowledge.taken_back",
    "knowledge.viewed",
    "knowledge.proposed",
    "member.former_owner_returned",
    "person.added",
    "person.changed",
    "person.grants_changed",
    "person.removed",
    "person.setup_link_given",
    "person.space_role_cap_changed",
    "pin.added",
    "pin.moved",
    "pin.removed",
    "round.added",
    "request.answer_not_sent",
    "request.held",
    "request.hold_taken_back",
    "request.handed_off",
    "request.opened",
    "request.passed_on",
    "request.reassigned",
    "request.reminder_due",
    "request.revised",
    "request.stale",
    "request.withdrawn",
    "space.archived",
    "space.changed",
    "space.created",
    "space.hold_changed",
    "space.join_code_rotated",
    "space.restored",
    "space.deleted",
    "suggestion.addressed",
    "suggestion.declined",
    "suggestion.picked_up",
    "suggestion.read_back",
    "suggestion.sent",
    "suggestion.withdrawn",
    "task.blocker_removed",
    "task.changed",
    "task.checkpoint_added",
    "task.flags_changed",
    "task.item_verified",
    "task.planned",
    "task.review_asked",
    "task.verdict_voided",
    "tenant.changed",
    "tenant.created",
    "tenant.deleted",
];

type RequestTargets = BTreeMap<Uuid, (Option<Uuid>, Option<Uuid>)>;

pub(super) fn versions(kind: &str) -> Option<&'static [i16]> {
    // These v1 events have no Feed effect, but earlier consumers may have parked them.
    if kind == COMMENT_REMOVED.name || kind == FILE_TEXT_ADDED.name || kind_mapping(kind).is_some()
    {
        Some(&[1])
    } else if IGNORED.contains(&kind) {
        None
    } else {
        Some(&[])
    }
}

fn kind_mapping(kind: &str) -> Option<(&'static str, &'static str)> {
    Some(match kind {
        "spend_report.added" => ("goal_updates", "spend_passed_budget"),
        "goal_update.added" => ("goal_updates", "goal_update"),
        "goal.set" => ("goal_updates", "goal_set"),
        "goal.owner_changed" => ("goal_updates", "goal_passed_on"),
        "goal.health_changed" => ("goal_updates", "goal_health_changed"),
        "goal.achieved" => ("goal_updates", "goal_achieved"),
        "goal.dropped" => ("goal_updates", "goal_dropped"),
        "goal.reopened" => ("goal_updates", "goal_reopened"),
        "goal.terms_changed" => ("goal_updates", "goal_terms_changed"),
        "plan.revised" => ("goal_updates", "plan_revision"),
        "finding.added" => ("goal_updates", "check_changed"),
        "goal.pursuit_started" => ("people_and_live_views", "goal_started"),
        "goal.pursuit_released" => ("people_and_live_views", "goal_ended"),
        "task.finished" => ("results", "result_delivered"),
        "task.accepted" => ("results", "verdict_accepted"),
        "task.declined" => ("results", "verdict_declined"),
        "task.returned" => ("results", "task_returned"),
        "task.canceled" => ("results", "task_canceled"),
        "task.started" | "task.claimed" => ("people_and_live_views", "task_started"),
        "task.unclaimed" => ("people_and_live_views", "task_ended"),
        "request.created" => ("answers", "request_opened"),
        "request.resolved" => ("answers", "answer"),
        "request.decision_voided" => ("answers", "decision_voided"),
        "knowledge.written" => ("knowledge", "knowledge_written"),
        "knowledge.edited" | "knowledge.file_attached" => ("knowledge", "knowledge_edited"),
        "knowledge.moved" => ("knowledge", "knowledge_moved"),
        "knowledge.removed" => ("knowledge", "knowledge_removed"),
        "knowledge.restored" => ("knowledge", "knowledge_restored"),
        "knowledge.rule_changed" => ("knowledge", "knowledge_rule_changed"),
        "knowledge.approved" => ("knowledge", "knowledge_approved"),
        "member.added" | "member.joined" | "member.changed" => {
            ("people_and_live_views", "member_joined")
        }
        "member.left" | "member.removed" | "agent.removed_from_space" => {
            ("people_and_live_views", "member_removed")
        }
        _ => return None,
    })
}

fn classification(event: &Event) -> Option<(&'static str, &'static str)> {
    let (kind, subkind) = kind_mapping(&event.kind)?;
    let states = event.states.as_ref();
    let before = states.and_then(|states| states.before.as_deref());
    let after = states.and_then(|states| states.after.as_deref());
    let metadata = &event.metadata;
    let applies = match event.kind.as_str() {
        "spend_report.added" => {
            metadata.get("passed_budget").and_then(Value::as_bool) == Some(true)
                && metadata.get("health_changed").and_then(Value::as_bool) == Some(false)
        }
        "goal.owner_changed" => metadata
            .get("cause")
            .and_then(Value::as_str)
            .is_some_and(|cause| OWNER_CHANGE_CAUSES.contains(&cause)),
        "request.resolved" => {
            !(metadata.get("kind").and_then(Value::as_str) == Some("ownership")
                && metadata.get("resolution").and_then(Value::as_str) == Some("accept_goal"))
        }
        "finding.added" => {
            if metadata.get("kind").and_then(Value::as_str) == Some("target") {
                return Some((kind, "check_reading"));
            }
            metadata.get("from") != metadata.get("to")
        }
        "task.finished" if after == Some("failed") => return Some((kind, "task_failed")),
        "task.finished" => after == Some("done"),
        "task.claimed" => matches!(before, Some("planned" | "done")) && after == Some("working"),
        "task.unclaimed" => {
            matches!(before, Some("working" | "waiting")) && after == Some("planned")
        }
        "knowledge.approved" => metadata.get("action").and_then(Value::as_str) != Some("delete"),
        "member.joined" => metadata.get("member_state").and_then(Value::as_str) != Some("pending"),
        "member.changed" => {
            membership_state(event, "before") == Some("pending")
                && membership_state(event, "after") == Some("active")
        }
        "member.left" | "member.removed" | "agent.removed_from_space" => {
            match membership_state(event, "before")
                .or_else(|| metadata.get("before_state").and_then(Value::as_str))
            {
                Some(state) => state == "active",
                None => {
                    event.kind == "member.removed"
                        && event.operation == "RemoveMember"
                        && event
                            .refs
                            .record
                            .as_ref()
                            .is_some_and(|record| record.kind == "person")
                }
            }
        }
        _ => true,
    };
    applies.then_some((kind, subkind))
}

fn membership_state<'a>(event: &'a Event, field: &str) -> Option<&'a str> {
    event.metadata.get(field)?.get("state")?.as_str()
}

fn id(event: &Event, field: &str) -> Option<Uuid> {
    event.metadata.get(field)?.as_str()?.parse().ok()
}

fn source_request(event: &Event) -> Option<Uuid> {
    let record = event.refs.record.as_ref()?;
    if record.kind == "request" {
        Some(record.id)
    } else {
        id(event, "request")
    }
}

pub(super) async fn map(
    db: &impl ConnectionTrait,
    events: &[Event],
) -> Result<Vec<indexed_change::Model>> {
    let mut events: Vec<_> = events
        .iter()
        .filter(|event| event.schema_version == 1 && event.refs.space_id.is_some())
        .cloned()
        .collect();
    resolve_approvals(db, &mut events).await?;
    let request_ids: BTreeSet<_> = events.iter().filter_map(source_request).collect();
    let tasks = request_tasks(db, request_ids).await?;
    let task_ids = events
        .iter()
        .filter_map(|event| anchor_task(event, event.refs.record.as_ref()?, &tasks))
        .collect::<BTreeSet<_>>();
    let goals = task_goals(db, task_ids).await?;
    let versions = Versions::read(db, &events).await?;
    Ok(events
        .iter()
        .filter_map(|event| mapped(event, &tasks, &goals, &versions))
        .collect())
}

async fn request_tasks(db: &impl ConnectionTrait, ids: BTreeSet<Uuid>) -> Result<RequestTargets> {
    if ids.is_empty() {
        return Ok(BTreeMap::new());
    }
    Ok(request::Entity::find()
        .select_only()
        .columns([
            request::Column::Id,
            request::Column::FromTaskId,
            request::Column::GoalId,
        ])
        .filter(request::Column::Id.is_in(ids))
        .into_tuple()
        .all(db)
        .await?
        .into_iter()
        .map(|(id, task, goal)| (id, (task, goal)))
        .collect())
}

async fn task_goals(
    db: &impl ConnectionTrait,
    ids: BTreeSet<Uuid>,
) -> Result<BTreeMap<Uuid, Option<Uuid>>> {
    use crate::entity::space_task as task;
    if ids.is_empty() {
        return Ok(BTreeMap::new());
    }
    Ok(task::Entity::find()
        .select_only()
        .columns([task::Column::Id, task::Column::GoalId])
        .filter(task::Column::Id.is_in(ids))
        .into_tuple()
        .all(db)
        .await?
        .into_iter()
        .collect())
}

async fn resolve_approvals(db: &impl ConnectionTrait, events: &mut [Event]) -> Result<()> {
    let retained = events
        .iter_mut()
        .filter_map(|event| {
            (event.kind == "knowledge.approved" && event.refs.record.as_ref()?.kind == "request")
                .then_some((id(event, "decision")?, event))
        })
        .collect::<Vec<_>>();
    if retained.is_empty() {
        return Ok(());
    }
    let decisions = proposal::Entity::find()
        .select_only()
        .columns([
            proposal::Column::DecisionId,
            proposal::Column::KnowledgeId,
            proposal::Column::RequestId,
            proposal::Column::Action,
            proposal::Column::BaseVersion,
        ])
        .filter(
            proposal::Column::DecisionId.is_in(
                retained
                    .iter()
                    .map(|(decision, _)| *decision)
                    .collect::<BTreeSet<_>>(),
            ),
        )
        .into_tuple::<(Option<Uuid>, Uuid, Uuid, String, Option<i64>)>()
        .all(db)
        .await?
        .into_iter()
        .filter_map(|(decision, entry, request, action, base)| {
            Some((decision?, (entry, request, action, base)))
        })
        .collect::<BTreeMap<_, _>>();
    for (decision, event) in retained {
        let Some((entry, request, action, base)) =
            decisions.get(&decision).filter(|(_, request, _, _)| {
                event
                    .refs
                    .record
                    .as_ref()
                    .is_some_and(|record| record.id == *request)
            })
        else {
            continue;
        };
        event.refs.record = Some(RecordRef::builder().kind("knowledge").id(*entry).build());
        event.refs.version = base.unwrap_or(0).checked_add(1);
        if action == "delete" {
            event.kind = "knowledge.removed".into();
        }
        event.metadata.extend([
            ("request".into(), json!(request)),
            ("action".into(), json!(action)),
        ]);
    }
    Ok(())
}

#[derive(Default)]
struct Versions {
    results: BTreeMap<(Uuid, i64), Uuid>,
    knowledge: BTreeMap<(Uuid, i64), KnowledgeVersion>,
}

struct KnowledgeVersion {
    id: Uuid,
    request: Option<Uuid>,
    kind: String,
}

impl KnowledgeVersion {
    fn for_event(&self, event: &Event, version_id: Option<Uuid>) -> Option<Uuid> {
        if event.kind == "knowledge.removed" && self.kind != "deletion" {
            return None;
        }
        let request = id(event, "request");
        let approval = event.kind == "knowledge.approved";
        if approval && request.is_none() {
            return None;
        }
        // A metadata-only approval can name a version written by another request.
        // Retained approvals without the version UUID still need request linkage.
        let reuses_content_version = approval
            && event.metadata.get("action").and_then(Value::as_str) == Some("change")
            && self.kind == "content"
            && version_id == Some(self.id);
        if request.is_some() && request != self.request && !reuses_content_version {
            return None;
        }
        Some(self.id)
    }
}

impl Versions {
    async fn read(db: &impl ConnectionTrait, events: &[Event]) -> Result<Self> {
        use knowledge::Column as K;
        use result::Column as R;
        let keys = |kind| {
            events
                .iter()
                .filter_map(move |event| {
                    let record = event
                        .refs
                        .record
                        .as_ref()
                        .filter(|record| record.kind == kind)?;
                    classification(event).filter(|(kind, subkind)| versioned(kind, subkind))?;
                    Some((record.id, event.refs.version?))
                })
                .collect::<Vec<_>>()
        };
        let mut versions = Self::default();
        let results = keys("task");
        if !results.is_empty() {
            versions.results = result::Entity::find()
                .select_only()
                .columns([R::TaskId, R::Version, R::Id])
                .filter(R::CheckpointId.is_null())
                .filter(key_filter(R::TaskId, R::Version, results))
                .into_tuple::<(Uuid, i64, Uuid)>()
                .all(db)
                .await?
                .into_iter()
                .map(|(task, version, id)| ((task, version), id))
                .collect();
        }
        let knowledge = keys("knowledge");
        if !knowledge.is_empty() {
            versions.knowledge = knowledge::Entity::find()
                .select_only()
                .columns([
                    K::KnowledgeId,
                    K::Version,
                    K::Id,
                    K::PersonRequestId,
                    K::Kind,
                ])
                .filter(key_filter(K::KnowledgeId, K::Version, knowledge))
                .into_tuple::<(Uuid, i64, Uuid, Option<Uuid>, String)>()
                .all(db)
                .await?
                .into_iter()
                .map(|(entry, version, id, request, kind)| {
                    ((entry, version), KnowledgeVersion { id, request, kind })
                })
                .collect();
        }
        Ok(versions)
    }

    fn resolve(
        &self,
        event: &Event,
        (kind, subkind): (&str, &str),
        record: Uuid,
    ) -> Option<(Option<Uuid>, Option<i64>)> {
        if !versioned(kind, subkind) {
            return Some((None, None));
        }
        let number = event.refs.version?;
        Some((
            Some(self.exact_id(event, kind, record, number)?),
            Some(number),
        ))
    }

    fn exact_id(&self, event: &Event, kind: &str, record: Uuid, number: i64) -> Option<Uuid> {
        let key = (record, number);
        let version_id = id(event, "version_id");
        let matched = if kind == "knowledge" {
            self.knowledge.get(&key)?.for_event(event, version_id)?
        } else {
            *self.results.get(&key)?
        };
        (!event.metadata.contains_key("version_id") || version_id == Some(matched))
            .then_some(matched)
    }
}

fn key_filter<C: ColumnTrait>(id: C, version: C, keys: Vec<(Uuid, i64)>) -> Expr {
    Expr::tuple([Expr::col(id), Expr::col(version)]).is_in(
        keys.into_iter()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .map(|(id, version)| Expr::tuple([Expr::val(id), Expr::val(version)])),
    )
}

fn versioned(kind: &str, subkind: &str) -> bool {
    kind == "knowledge"
        || matches!(
            subkind,
            "result_delivered" | "verdict_accepted" | "verdict_declined" | "task_returned"
        )
}

fn mapped(
    event: &Event,
    tasks: &RequestTargets,
    goals: &BTreeMap<Uuid, Option<Uuid>>,
    versions: &Versions,
) -> Option<indexed_change::Model> {
    let (kind, subkind) = classification(event)?;
    let tenant_id = event.tenant_id?;
    let space_id = event.refs.space_id?;
    let record = event.refs.record.as_ref()?;
    let membership = matches!(subkind, "member_joined" | "member_removed");
    if !valid_record(event, record, membership) {
        return None;
    }
    let task_id = anchor_task(event, record, tasks);
    let goal_id = anchor_goal(event, record, tasks, goals);
    let request_id = (kind == "answers").then_some(record.id);
    let finding = event.kind == "finding.added";
    let (outermost_kind, outermost_id) = outermost(event, task_id, goal_id)?;
    let (version_id, version_number) = if finding {
        (None, Some(event.metadata.get("wording_version")?.as_i64()?))
    } else {
        versions.resolve(event, (kind, subkind), record.id)?
    };
    Some(indexed_change::Model {
        instance_number: LIVE_INSTANCE,
        change_id: event.id,
        tenant_id,
        space_id,
        kind: kind.into(),
        subkind: subkind.into(),
        values: change_values(event),
        task_id,
        goal_id,
        record_kind: if finding {
            "check".into()
        } else {
            record.kind.clone()
        },
        record_id: if finding {
            id(event, "check_id")?
        } else {
            record.id
        },
        version_id,
        version_number,
        outermost_kind,
        outermost_id,
        object_kind: if membership {
            "space".into()
        } else {
            record.kind.clone()
        },
        object_id: if membership { space_id } else { record.id },
        request_id,
        actor_kind: event.actor.as_ref().map(|actor| match actor.kind {
            ActorKind::Agent => "agent".into(),
            ActorKind::Person => "person".into(),
        }),
        actor_person_id: event.actor.as_ref().map(|actor| actor.person_id),
        actor_agent_id: event.actor.as_ref().and_then(|actor| actor.agent_id),
        event_time: event.occurred_at.fixed_offset(),
        card_id: event.id,
        write_order: 0,
    })
}

fn valid_record(event: &Event, record: &RecordRef, membership: bool) -> bool {
    if membership {
        return matches!(record.kind.as_str(), "person" | "agent");
    }
    record.kind == event.object()
        || (record.kind == "goal"
            && matches!(
                event.kind.as_str(),
                "finding.added" | "goal_update.added" | "plan.revised" | "spend_report.added"
            ))
}

fn anchor_goal(
    event: &Event,
    record: &RecordRef,
    tasks: &RequestTargets,
    goals: &BTreeMap<Uuid, Option<Uuid>>,
) -> Option<Uuid> {
    (record.kind == "goal")
        .then_some(record.id)
        .or_else(|| {
            tasks
                .get(&source_request(event)?)
                .and_then(|(_, goal)| *goal)
        })
        .or_else(|| {
            goals
                .get(&anchor_task(event, record, tasks)?)
                .copied()
                .flatten()
        })
}

fn outermost(
    event: &Event,
    task: Option<Uuid>,
    goal: Option<Uuid>,
) -> Option<(Option<String>, Option<Uuid>)> {
    let request = event.refs.record.as_ref()?.kind == "request";
    let kind = event.metadata.get("kind").and_then(Value::as_str);
    Some(
        if event.kind == "finding.added"
            || (request && matches!(kind, Some("achievement" | "blocked_goal" | "ownership")))
        {
            (Some("goal".into()), Some(goal?))
        } else if request && kind == Some("result") {
            (Some("task".into()), Some(task?))
        } else {
            (None, None)
        },
    )
}

fn anchor_task(event: &Event, record: &RecordRef, tasks: &RequestTargets) -> Option<Uuid> {
    if record.kind == "task" {
        Some(record.id)
    } else if event.metadata.contains_key("task_id") {
        id(event, "task_id")
    } else {
        tasks
            .get(&source_request(event)?)
            .and_then(|(task, _)| *task)
    }
}

fn change_values(event: &Event) -> Value {
    let mut values: serde_json::Map<String, Value> = [
        "action",
        "cause",
        "decision",
        "edited",
        "kind",
        "relayed",
        "request",
        "verdict",
        "before",
        "after",
        "finding_id",
        "plan_id",
        "agent_id",
        "from",
        "to",
        "headline",
        "stated_health",
        "health",
        "to_version",
    ]
    .into_iter()
    .filter_map(|field| {
        let value = change_value(event, field)?;
        Some((field.into(), value))
    })
    .collect();
    if event.kind == "member.left" {
        values.insert("left".into(), json!(true));
    }
    if event.kind == "goal.owner_changed" {
        if let Some(owner) = id(event, "to") {
            values.insert("owner".into(), json!(owner));
        }
        if let Some(previous) = id(event, "from") {
            values.insert("previous_owner".into(), json!(previous));
        }
    }
    Value::Object(values)
}

pub(super) fn anchor(change: &indexed_change::Model) -> Anchor {
    if change.subkind == "goal_passed_on"
        && matches!(
            change.values.get("cause").and_then(Value::as_str),
            Some("member_left" | "member_removed" | "person_left" | "person_removed")
        )
    {
        return ("space", change.space_id);
    }
    change
        .goal_id
        .map(|id| ("goal", id))
        .or_else(|| change.task_id.map(|id| ("task", id)))
        .unwrap_or(("space", change.space_id))
}

pub(super) fn scopes(change: &indexed_change::Model) -> impl Iterator<Item = Scope> {
    [
        Some((ScopeKind::Tenant, change.tenant_id)),
        Some((ScopeKind::Space, change.space_id)),
        Some((ScopeKind::Record, change.record_id)),
        change.outermost_id.map(|id| (ScopeKind::Record, id)),
        change.version_id.map(|id| (ScopeKind::Version, id)),
    ]
    .into_iter()
    .flatten()
    .map(|(kind, id)| Scope { kind, id })
}

fn change_value(event: &Event, field: &str) -> Option<Value> {
    let input = event.metadata.get(field)?;
    let value = match field {
        "decision" | "request" | "finding_id" | "plan_id" | "agent_id" => {
            json!(id(event, field)?)
        }
        "headline" => json!(input.as_str()?),
        "cause" => json!(
            input
                .as_str()
                .filter(|cause| OWNER_CHANGE_CAUSES.contains(cause))?
        ),
        "to_version" => json!(input.as_i64()?),
        "health" | "stated_health" => json!(input.as_str().filter(|value| matches!(
            *value,
            "on_track" | "at_risk" | "off_track" | "update_missing" | "blocked_goal"
        ))?),
        "from" | "to" => json!(input.as_str().filter(|value| matches!(
            *value,
            "on_track"
                | "update_missing"
                | "at_risk"
                | "off_track"
                | "not_checked"
                | "claimed_pass"
                | "failed"
                | "passed"
        ))?),
        "edited" | "relayed" => json!(input.as_bool()?),
        "before" | "after" => json!({"rule": input.get("rule")?.as_bool()?}),
        "action" => json!(
            input
                .as_str()
                .filter(|value| matches!(*value, "create" | "change" | "delete"))?
        ),
        "kind" => json!(input.as_str().filter(|value| matches!(
            *value,
            "achievement"
                | "blocked_goal"
                | "ownership"
                | "approval"
                | "proposal"
                | "question"
                | "result"
                | "pass_fail"
                | "target"
                | "judgment"
        ))?),
        "verdict" => json!(input.as_str().filter(|value| matches!(
            *value,
            "accepted" | "declined" | "changes_requested" | "passed" | "failed"
        ))?),
        _ => return None,
    };
    Some(value)
}
