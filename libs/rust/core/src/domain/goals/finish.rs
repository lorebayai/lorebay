use sea_orm::{IntoActiveModel, Set};
use serde_json::json;

use super::change::{draft, goal_key, lock_owned_goal, next_version, require_state};
use super::health;
use super::input::invalid;
use super::read::render;
use super::{GoalDrop, GoalError, GoalWrite};
use crate::domain::stored::require_stored_id;
use crate::domain::task_input::{TASK_REASON_MAX_CHARACTERS, validate_one_line};
use crate::operation::object_refs;
use crate::repository::GoalRepository;
use crate::{Caller, TextSanitizer, Write, WriteOperation};

/// Drops an active goal only after confirming its preview and one-line reason.
pub async fn drop_goal(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    goal: &str,
    mut input: GoalDrop,
) -> Result<GoalWrite, GoalError> {
    let (authorized, row) =
        lock_owned_goal(write, caller, space, goal, WriteOperation::DropGoal).await?;
    require_state(write, &row).await?;
    TextSanitizer::new().clean(&mut input.reason, "reason");
    validate_one_line(&input.reason, TASK_REASON_MAX_CHARACTERS)
        .map_err(|_| invalid("reason", "Give a one-line reason."))?;
    if !input.confirm {
        return Err(GoalError::DropPreview {
            goal: goal_key(&row),
            preview: Vec::new(),
        });
    }
    let now = health::now(write)?;
    let mut active = row.clone().into_active_model();
    active.state = Set("dropped".into());
    active.finished_at = Set(Some(now.fixed_offset()));
    active.finished_by_person_id = Set(Some(require_stored_id(caller.person_id())?));
    active.drop_reason = Set(Some(input.reason));
    active.revision = Set(row.revision + 1);
    active.updated_at = Set(now.fixed_offset());
    health::apply(
        write,
        &row,
        &mut active,
        health::Derived {
            rules: Vec::new(),
            due_at: None,
        },
    )?;
    let updated = GoalRepository::builder()
        .connection(write.transaction())
        .build()
        .update(active)
        .await?;
    write.record_metadata(
        WriteOperation::DropGoal,
        &caller.tenant_id,
        vec![object_refs("goal", row.id, Some(row.space_id))],
        [].into(),
    );
    render(
        (write.transaction(), write.state(), caller),
        updated,
        &authorized,
        None,
    )
    .await
}

/// Reopens a finished goal at a new terms version with health derived from now.
pub async fn reopen_goal(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    goal: &str,
) -> Result<GoalWrite, GoalError> {
    let (authorized, row) =
        lock_owned_goal(write, caller, space, goal, WriteOperation::ReopenGoal).await?;
    require_state(write, &row).await?;
    let mut draft = draft(write, &row).await?;
    next_version(write, caller, &row, &mut draft).await?;
    let now = health::now(write)?;
    let mut facts = row.clone();
    facts.state = "active".into();
    facts.active_since = now.fixed_offset();
    let derived = health::for_goal(&facts, &draft.terms, now);
    let mut active = row.clone().into_active_model();
    active.state = Set("active".into());
    active.active_since = Set(now.fixed_offset());
    active.terms_version = Set(draft.terms.version);
    active.finished_at = Set(None);
    active.finished_by_person_id = Set(None);
    active.drop_reason = Set(None);
    active.revision = Set(row.revision + 1);
    active.updated_at = Set(now.fixed_offset());
    health::apply(write, &row, &mut active, derived)?;
    let updated = GoalRepository::builder()
        .connection(write.transaction())
        .build()
        .update(active)
        .await?;
    write.record_metadata(
        WriteOperation::ReopenGoal,
        &caller.tenant_id,
        vec![object_refs("goal", row.id, Some(row.space_id))],
        [("version".into(), json!(updated.terms_version))].into(),
    );
    render(
        (write.transaction(), write.state(), caller),
        updated,
        &authorized,
        None,
    )
    .await
}
