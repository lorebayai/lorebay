use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::{IntoActiveModel, Set};
use uuid::Uuid;

use super::super::id::primary_key;
use super::super::key::{KeyKind, format_key};
use super::super::stored::{require_stored_id, stored_time};
use super::read::{kind_key, pin_places, render_pin, visible_pins};
use super::replay::{authorize_pin_write, check_pin_caller};
use super::target::{Resolver, Target};
use super::{Pin, PinCallIds, PinError, PinTargetKind};
use crate::domain::space_access::AuthorizedSpace;
use crate::entity::space_pin;
use crate::operation::{object_ref, object_refs};
use crate::repository::{
    GoalRepository, KnowledgeRepository, MemberRepository, PinLockRepository, PinRepository,
    TaskRepository,
};
use crate::{
    CallTarget, Caller, SpaceAccessError, SpaceEntry, Write, WriteOperation, lock_tenant_for_write,
    open_space,
};

/// Pins a readable target and updates an existing file pin's version in place.
pub async fn add_pin(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    (reference, version): (&str, Option<i64>),
    expected: Option<PinCallIds>,
) -> Result<Pin, PinError> {
    let operation = WriteOperation::AddPin;
    let open = open_for_write(write, caller, space, operation).await?;
    let resolver = resolver(write, caller, space, &open);
    let target = resolver.add(reference, version).await?;
    check_expected(&open, &target, expected)?;
    let tx = write.transaction();
    let repo = PinRepository(tx);
    let existing = repo
        .by_target(open.space.id, kind_key(target.kind), target.id)
        .await?;
    let repeated = existing
        .as_ref()
        .is_some_and(|row| row.version_id == target.version);
    let now = stored_time(write.now_millis()?)?;
    let row = save_pin(
        &repo,
        (open.space.tenant_id, open.space.id),
        require_stored_id(caller.person_id())?,
        (existing, &target, repeated),
        now,
    )
    .await?;
    let visible = visible_pins(tx, write.state(), caller, (space, open.space.id)).await?;
    let (_, place, _) = pin_places(tx, visible, row.id, None).await?;
    let pin = render_pin(
        tx,
        write.state().settings(),
        caller,
        place.ok_or(PinError::NotFound)?,
        row.clone(),
    )
    .await?;
    if repeated {
        write.finish_without_record();
    } else {
        record(write, caller, operation, (&row, target.outer_kind));
    }
    Ok(pin)
}

async fn save_pin(
    repo: &PinRepository<'_>,
    (tenant_id, space_id): (Uuid, Uuid),
    person_id: Uuid,
    (existing, target, repeated): (Option<space_pin::Model>, &Target, bool),
    now: DateTimeWithTimeZone,
) -> Result<space_pin::Model, sea_orm::DbErr> {
    if let Some(row) = existing {
        if repeated {
            return Ok(row);
        }
        let mut row = row.into_active_model();
        row.version_id = Set(target.version);
        row.pinned_by = Set(person_id);
        row.pinned_at = Set(now);
        row.updated_at = Set(now);
        return repo.update(row).await;
    }
    repo.insert(space_pin::ActiveModel {
        id: Set(primary_key()),
        tenant_id: Set(tenant_id),
        space_id: Set(space_id),
        target_kind: Set(kind_key(target.kind).to_owned()),
        target_id: Set(target.id),
        outer_id: Set(target.outer),
        version_id: Set(target.version),
        place: Set(repo.max_place((tenant_id, space_id)).await?.unwrap_or(0) + 1),
        pinned_by: Set(person_id),
        pinned_at: Set(now),
        created_at: Set(now),
        updated_at: Set(now),
    })
    .await
}

/// Moves a pin to a caller-visible place under the space pin lock.
pub async fn move_pin(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    (reference, place): (&str, i64),
    expected: Option<PinCallIds>,
) -> Result<Pin, PinError> {
    let operation = WriteOperation::MovePin;
    let open = open_for_write(write, caller, space, operation).await?;
    let (row, outer_kind) =
        current_pin(resolver(write, caller, space, &open), reference, expected).await?;
    let tx = write.transaction();
    let visible = visible_pins(tx, write.state(), caller, (space, open.space.id)).await?;
    let (count, old, destination) = pin_places(tx, visible, row.id, Some(place)).await?;
    let old = old.ok_or(PinError::NotFound)?;
    let destination = destination.ok_or(PinError::PlaceOutOfRange {
        space: open.space.name,
        count,
    })?;
    if old == place {
        let pin = render_pin(tx, write.state().settings(), caller, place, row).await?;
        write.finish_without_record();
        return Ok(pin);
    }
    let repo = PinRepository(tx);
    repo.move_place(&row, destination).await?;
    let updated = repo
        .by_id(row.space_id, row.id)
        .await?
        .ok_or(PinError::NotFound)?;
    let pin = render_pin(tx, write.state().settings(), caller, place, updated).await?;
    record(write, caller, operation, (&row, outer_kind));
    Ok(pin)
}

/// Removes a readable target's pin and closes the gap in the order.
pub async fn remove_pin(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    reference: &str,
    expected: Option<PinCallIds>,
) -> Result<(), PinError> {
    let operation = WriteOperation::RemovePin;
    let open = open_for_write(write, caller, space, operation).await?;
    let (row, outer_kind) =
        current_pin(resolver(write, caller, space, &open), reference, expected).await?;
    PinRepository(write.transaction())
        .delete_and_compact(&row)
        .await?;
    record(write, caller, operation, (&row, outer_kind));
    Ok(())
}

async fn open_for_write(
    write: &mut Write<'_>,
    caller: &Caller,
    reference: &str,
    operation: WriteOperation,
) -> Result<AuthorizedSpace, PinError> {
    check_pin_caller(write.state(), caller)?;
    write
        .begin_operation(caller, operation, CallTarget::Space(reference))
        .await??;
    let tx = write.transaction();
    lock_tenant_for_write(tx, &caller.tenant_id)
        .await
        .map_err(SpaceAccessError::from)?;
    let open = authorize_pin_write(write.handle(), caller, reference).await?;
    open_space(write, open.space.id, SpaceEntry::Target(open.role)).await?;
    PinLockRepository(tx)
        .lock(open.space.tenant_id, open.space.id)
        .await?;
    MemberRepository::builder()
        .connection(tx)
        .build()
        .share_space(&open.space.id.to_string())
        .await?;
    let current = authorize_pin_write(write.handle(), caller, reference).await?;
    write.check_planned_space(current.space.id)?;
    Ok(current)
}

fn resolver<'a>(
    write: &'a Write<'_>,
    caller: &'a Caller,
    reference: &'a str,
    space: &'a AuthorizedSpace,
) -> Resolver<'a> {
    Resolver {
        handle: write.handle(),
        state: write.state(),
        caller,
        space,
        space_ref: reference,
    }
}

fn check_expected(
    open: &AuthorizedSpace,
    target: &Target,
    expected: Option<PinCallIds>,
) -> Result<(), PinError> {
    if expected.is_some_and(|ids| ids.space_id != open.space.id || ids.target_id != target.id) {
        return Err(PinError::NotFound);
    }
    Ok(())
}

async fn current_pin(
    resolver: Resolver<'_>,
    reference: &str,
    expected: Option<PinCallIds>,
) -> Result<(space_pin::Model, Option<&'static str>), PinError> {
    let target = resolver.record(reference).await?;
    check_expected(resolver.space, &target, expected)?;
    let tx = resolver.handle.transaction();
    if let Some(row) = PinRepository(tx)
        .by_target(resolver.space.space.id, kind_key(target.kind), target.id)
        .await?
    {
        resolver.require_pinned_version(&row).await?;
        return Ok((row, target.outer_kind));
    }
    let mut name = target.name;
    if matches!(target.kind, PinTargetKind::File | PinTargetKind::LiveView) {
        name = match target.outer_kind {
            Some("goal") => GoalRepository::builder()
                .connection(tx)
                .build()
                .by_id(&target.outer.to_string())
                .await?
                .map_or_else(
                    || name.clone(),
                    |goal| format!("{}/{name}", format_key(KeyKind::Goal, goal.number)),
                ),
            Some("knowledge") => KnowledgeRepository::builder()
                .connection(tx)
                .build()
                .in_space_by_id(
                    (resolver.space.space.tenant_id, resolver.space.space.id),
                    target.outer,
                )
                .await?
                .map_or_else(
                    || name.clone(),
                    |entry| format!("{}/{name}", format_key(KeyKind::Knowledge, entry.number)),
                ),
            _ => {
                let task = TaskRepository::builder()
                    .connection(tx)
                    .build()
                    .by_id(&target.outer.to_string())
                    .await?
                    .ok_or(PinError::NotFound)?;
                let key = format_key(KeyKind::Task, task.number);
                if target.kind == PinTargetKind::LiveView {
                    key
                } else {
                    format!("{key}/{name}")
                }
            }
        };
    }
    Err(PinError::NotPinned {
        target: name,
        space: resolver.space.space.name.clone(),
    })
}

fn record(
    write: &mut Write<'_>,
    caller: &Caller,
    operation: WriteOperation,
    (row, outer_kind): (&space_pin::Model, Option<&'static str>),
) {
    let kind = match row.target_kind.as_str() {
        "entry" => "knowledge",
        "file" | "link" => "file",
        "live_view" => "task",
        other => other,
    };
    let mut refs = object_refs(kind, row.target_id, Some(row.space_id));
    if kind == "file" {
        refs.outermost = outer_kind.map(|outer| object_ref(outer, row.outer_id));
    }
    write.record(operation, &caller.tenant_id, vec![refs]);
}
