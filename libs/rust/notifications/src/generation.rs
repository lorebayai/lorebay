use std::collections::BTreeSet;
use std::slice::from_ref;
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Utc};
use lorebay_core::{
    ChangeConsumer, EventError, Hint, LiveBus, Position, RESYNC_KIND, Scope, applied_position,
    head_position, partial_position, register_positions, remove_position, retire_position,
    unapplied_parks,
};
use lorebay_database::{Database, WriteError};
use lorebay_jobs::LeaseKey;
use lorebay_types::Clock;
use sea_orm::{
    ActiveEnum, ConnectionTrait, DatabaseTransaction, DbErr, DeriveActiveEnum, EnumIter, Set,
    Unchanged,
};
use thiserror::Error;
use typed_builder::TypedBuilder;

use crate::entity::notification_generation::{ActiveModel, Model};
use crate::repository::notification_generation::NotificationGenerationRows;
use crate::{
    NOTIFICATIONS_CONSUMER, NOTIFICATIONS_LEASE, NotificationConsumer, PipelineSettings,
    TypeRegistry,
};

/// The library lease of an even generation's consumer instance; odd generations take `NOTIFICATIONS_LEASE`.
pub const NOTIFICATIONS_REBUILD_LEASE: LeaseKey = LeaseKey::new(10);

/// Whether an instance serves the Inbox or builds the next generation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InstanceRole {
    Active,
    Building,
}

/// One notifications consumer instance.
#[derive(Clone, Copy, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Instance {
    pub generation: i32,
    pub role: InstanceRole,
}

/// Why `start_rebuild` started no rebuild.
#[derive(Debug, Error)]
pub enum RebuildError {
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error(transparent)]
    Event(#[from] EventError),
    /// A building generation, or a retired one notifications retention has not yet removed.
    #[error("an earlier rebuild is still pending")]
    Pending,
}

/// Why `switch_generation` refused or failed, or committed but failed to drain its resync.
#[derive(Debug, Error)]
pub enum SwitchError {
    /// The building instance has no position or sits before `active`: the event the active instance
    /// has partly applied, else its applied position, else the log head when `active` is `None`.
    #[error(
        "the rebuild has not reached the event the active instance has partly applied, its position, or the log head when it has none"
    )]
    Behind {
        building: Option<Position>,
        active: Option<Position>,
    },
    #[error(transparent)]
    Database(#[from] DbErr),
    /// The switch committed, but the drain after it failed; a later drain hands out the resync if
    /// this one had not.
    #[error("the switch committed, but draining its resync failed")]
    Drain(#[source] anyhow::Error),
    #[error("no generation is building")]
    NothingBuilding,
    /// The active and building instances' unapplied parks, summed: the fenced instance would lose
    /// the active one's intents, and the new Inbox would miss the rebuild's updates.
    #[error("the active and building instances have {count} parked events not yet applied")]
    ParkedEvents { count: u64 },
    /// Queuing the resync failed, so the switch rolled back.
    #[error("publishing the switch's resync failed")]
    Publish(#[source] anyhow::Error),
}

impl Instance {
    /// `notifications` for generation 1, else `notifications_<generation>`.
    pub fn consumer(&self) -> String {
        if self.generation == FIRST_GENERATION {
            NOTIFICATIONS_CONSUMER.to_owned()
        } else {
            format!("{NOTIFICATIONS_CONSUMER}_{}", self.generation)
        }
    }

    pub fn lease_key(&self) -> LeaseKey {
        // An active generation and its rebuild are consecutive, so the two running instances never share a key.
        if self.generation % 2 == 0 {
            NOTIFICATIONS_REBUILD_LEASE
        } else {
            NOTIFICATIONS_LEASE
        }
    }

    pub(crate) fn job_key(&self) -> &'static str {
        // `job_lease` binds a job key to its lease for good, so every generation in a slot shares one key.
        if self.generation % 2 == 0 {
            NOTIFICATIONS_REBUILD_JOB
        } else {
            NOTIFICATIONS_JOB
        }
    }
}

impl From<WriteError<Self>> for RebuildError {
    fn from(error: WriteError<Self>) -> Self {
        match error {
            WriteError::Database(error) => Self::Database(error),
            WriteError::Operation(error) => error,
            WriteError::Timeout(error) => Self::Database(DbErr::Custom(error.to_string())),
        }
    }
}

impl From<WriteError<Self>> for SwitchError {
    fn from(error: WriteError<Self>) -> Self {
        match error {
            WriteError::Database(error) => Self::Database(error),
            WriteError::Operation(error) => error,
            WriteError::Timeout(error) => Self::Database(DbErr::Custom(error.to_string())),
        }
    }
}

// TODO(#355): build the server's notification consumers from these instances.
/// Lists the active instance, then the building one if any.
/// Each process runs one consumer per instance; a retired one is not listed.
pub async fn notification_instances<C: ConnectionTrait>(db: &C) -> Result<Vec<Instance>, DbErr> {
    // Rows come ordered by state, and `active` sorts before `building`.
    let rows = NotificationGenerationRows::new(db)
        .in_states(&[GenerationState::Active, GenerationState::Building])
        .await?;
    let mut instances = Vec::with_capacity(rows.len());
    for row in rows {
        let role = match GenerationState::try_from_value(&row.state)? {
            GenerationState::Active => InstanceRole::Active,
            GenerationState::Building => InstanceRole::Building,
            GenerationState::Retired => continue,
        };
        instances.push(Instance {
            generation: row.generation,
            role,
        });
    }
    Ok(instances)
}

/// Adds the next generation and saves its instance's first position at the oldest retained event.
/// Keep running the returned consumer: it serves the Inbox once `switch_generation` makes it active.
pub async fn start_rebuild(
    database: &Database,
    registry: Arc<TypeRegistry>,
    settings: PipelineSettings,
    clock: Arc<dyn Clock>,
) -> Result<Arc<NotificationConsumer>, RebuildError> {
    let now = DateTime::<Utc>::from(clock.now());
    let generation = database
        .write(async |transaction| add_building(transaction, now).await)
        .await?;
    let instance = Instance {
        generation,
        role: InstanceRole::Building,
    };
    let consumer = Arc::new(NotificationConsumer::for_instance(
        registry, settings, instance,
    ));
    // A crash before this leaves the row; each process start registers its instances the same way.
    let change: Arc<dyn ChangeConsumer> = consumer.clone();
    register_positions(database, from_ref(&change)).await?;
    Ok(consumer)
}

/// Makes the building generation active and fences the active instance at its next commit, once
/// the building instance has reached the active one and any event it has partly applied, or the
/// log head while the active one has no position, and neither instance has unapplied parks.
/// Once it commits, it resyncs every live stream. Notifications retention then removes the
/// retired generation's updates and position.
pub async fn switch_generation(
    database: &Database,
    bus: &dyn LiveBus,
    clock: Arc<dyn Clock>,
) -> Result<Instance, SwitchError> {
    let now = DateTime::<Utc>::from(clock.now());
    let instance = database
        .write(async |transaction| {
            let instance = switch(transaction, now).await?;
            // Updates the rebuild wrote past the active instance's position published no hint.
            let resync = Hint {
                scope: Scope::All,
                kinds: BTreeSet::from([RESYNC_KIND.to_owned()]),
            };
            bus.publish(transaction, &[resync])
                .await
                .map_err(SwitchError::Publish)?;
            Ok(instance)
        })
        .await?;
    bus.drain(database, Duration::ZERO)
        .await
        .map_err(SwitchError::Drain)?;
    Ok(instance)
}

pub(crate) const FIRST_GENERATION: i32 = 1;
const NOTIFICATIONS_JOB: &str = "events.notifications";
const NOTIFICATIONS_REBUILD_JOB: &str = "events.notifications_rebuild";

#[derive(Clone, Copy, Debug, DeriveActiveEnum, EnumIter, Eq, PartialEq)]
#[sea_orm(rs_type = "String", db_type = "Text")]
pub(crate) enum GenerationState {
    #[sea_orm(string_value = "active")]
    Active,
    #[sea_orm(string_value = "building")]
    Building,
    #[sea_orm(string_value = "retired")]
    Retired,
}

/// Where an instance stands, as its generation row says.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Standing {
    Active,
    /// Building, with the active instance's applied position.
    Building {
        active: Option<Position>,
    },
    /// Retired, or removed by notifications retention.
    Retired,
}

/// The retired generation notifications retention removes next.
pub(crate) struct Retired {
    pub(crate) generation: i32,
    pub(crate) consumer: String,
}

pub(crate) async fn standing<C: ConnectionTrait>(
    db: &C,
    generation: i32,
) -> Result<Standing, DbErr> {
    let row = NotificationGenerationRows::new(db).find(generation).await?;
    standing_of(db, row).await
}

/// Reads like `standing`, holding the generation's row against a switch until the transaction ends.
pub(crate) async fn held_standing(
    transaction: &DatabaseTransaction,
    generation: i32,
) -> Result<Standing, DbErr> {
    let row = NotificationGenerationRows::new(transaction)
        .find_shared(generation)
        .await?;
    standing_of(transaction, row).await
}

pub(crate) async fn retired_generation<C: ConnectionTrait>(
    db: &C,
) -> Result<Option<Retired>, DbErr> {
    Ok(NotificationGenerationRows::new(db)
        .first_in(GenerationState::Retired)
        .await?
        .map(|row| Retired {
            generation: row.generation,
            consumer: row.consumer,
        }))
}

/// Removes the retired generation's row and its instance's position once its updates are gone.
pub(crate) async fn remove_retired(
    transaction: &DatabaseTransaction,
    retired: &Retired,
) -> Result<(), DbErr> {
    NotificationGenerationRows::new(transaction)
        .delete(retired.generation)
        .await?;
    remove_position(transaction, &retired.consumer).await
}

async fn add_building(
    transaction: &DatabaseTransaction,
    now: DateTime<Utc>,
) -> Result<i32, RebuildError> {
    let generations = NotificationGenerationRows::new(transaction);
    let rows = generations.lock_all().await?;
    let active = only_active(&rows)?.ok_or(RebuildError::Pending)?;
    let generation = active
        .generation
        .checked_add(1)
        .ok_or_else(|| DbErr::Custom("notification generations exhausted".into()))?;
    let instance = Instance {
        generation,
        role: InstanceRole::Building,
    };
    generations
        .insert(ActiveModel {
            generation: Set(generation),
            consumer: Set(instance.consumer()),
            state: Set(GenerationState::Building.to_value()),
            created_at: Set(now.fixed_offset()),
            updated_at: Set(now.fixed_offset()),
            switched_at: Set(None),
        })
        .await?;
    Ok(generation)
}

async fn switch(
    transaction: &DatabaseTransaction,
    now: DateTime<Utc>,
) -> Result<Instance, SwitchError> {
    let rows = NotificationGenerationRows::new(transaction)
        .lock_all()
        .await?;
    let active = with_state(&rows, GenerationState::Active)?.ok_or_else(no_active)?;
    let building =
        with_state(&rows, GenerationState::Building)?.ok_or(SwitchError::NothingBuilding)?;
    // Retiring first waits out the active instance's in-flight batch, so the positions and parks read next are final.
    retire_position(transaction, &active.consumer, now).await?;
    // A partly applied event counts as reached: the updates of the recipients applied so far exist only in the retiring
    // generation. The intent, relay item and batching window keys make the rebuild's writes for that event idempotent.
    let active_at = match partial_position(transaction, &active.consumer).await? {
        Some(event) => Some(event),
        None => applied_position(transaction, &active.consumer).await?,
    };
    let building_at = applied_position(transaction, &building.consumer).await?;
    // An active instance with no saved position starts at the log head, as the gate reads it.
    let target = match active_at {
        Some(at) => at,
        None => head_position(transaction).await.map_err(event_error)?,
    };
    if building_at.is_none_or(|building| building < target) {
        return Err(SwitchError::Behind {
            building: building_at,
            active: active_at,
        });
    }
    let count = unapplied_parks(transaction, &active.consumer)
        .await?
        .saturating_add(unapplied_parks(transaction, &building.consumer).await?);
    if count > 0 {
        return Err(SwitchError::ParkedEvents { count });
    }
    // The active row goes first: the active key refuses a second active row at each statement.
    set_state(transaction, active, GenerationState::Retired, now).await?;
    set_state(transaction, building, GenerationState::Active, now).await?;
    Ok(Instance {
        generation: building.generation,
        role: InstanceRole::Active,
    })
}

async fn standing_of<C: ConnectionTrait>(db: &C, row: Option<Model>) -> Result<Standing, DbErr> {
    let Some(row) = row else {
        return Ok(Standing::Retired);
    };
    Ok(match GenerationState::try_from_value(&row.state)? {
        GenerationState::Active => Standing::Active,
        GenerationState::Building => {
            let active = match NotificationGenerationRows::new(db)
                .first_in(GenerationState::Active)
                .await?
            {
                Some(active) => applied_position(db, &active.consumer).await?,
                None => None,
            };
            Standing::Building { active }
        }
        GenerationState::Retired => Standing::Retired,
    })
}

fn only_active(rows: &[Model]) -> Result<Option<&Model>, DbErr> {
    let active = with_state(rows, GenerationState::Active)?.ok_or_else(no_active)?;
    Ok((rows.len() == 1).then_some(active))
}

fn with_state(rows: &[Model], state: GenerationState) -> Result<Option<&Model>, DbErr> {
    for row in rows {
        if GenerationState::try_from_value(&row.state)? == state {
            return Ok(Some(row));
        }
    }
    Ok(None)
}

async fn set_state(
    transaction: &DatabaseTransaction,
    row: &Model,
    state: GenerationState,
    now: DateTime<Utc>,
) -> Result<(), DbErr> {
    let switched_at = if state == GenerationState::Active {
        Set(Some(now.fixed_offset()))
    } else {
        Unchanged(row.switched_at)
    };
    NotificationGenerationRows::new(transaction)
        .update(ActiveModel {
            generation: Unchanged(row.generation),
            state: Set(state.to_value()),
            updated_at: Set(now.fixed_offset()),
            switched_at,
            ..Default::default()
        })
        .await
}

fn event_error(error: EventError) -> DbErr {
    match error {
        EventError::Database(error) => error,
        error => DbErr::Custom(error.to_string()),
    }
}

fn no_active() -> DbErr {
    DbErr::RecordNotFound("no active notification generation".into())
}
