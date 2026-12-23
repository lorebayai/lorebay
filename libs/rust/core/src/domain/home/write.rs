use std::collections::HashSet;
use std::time::Duration;

use lorebay_storage::{ErasureCause, Scope as ErasureScope, ScopeKind, covering_tombstones};
use sea_orm::sea_query::{LockType, OnConflict};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, DatabaseTransaction, EntityTrait, IntoActiveModel,
    PaginatorTrait, QueryFilter, QuerySelect, Set, prelude::DateTimeWithTimeZone,
};
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::read::{filters_of, home_answer, namespace_refusal, pin_rows, widget_rows};
use super::templates::{BALANCED, FOLLOW_ALONG, HomeTemplate, template};
use super::{Home, HomeError, HomeFilters, HomePinKind, invalid, kinds, require_home};
use crate::domain::id::primary_key;
use crate::domain::space_access::{READ_ROLES, check_caller_namespace, check_space};
use crate::domain::stored::{require_stored_id, stored_time};
use crate::domain::waiting_requests::count_waiting_requests_in_spaces;
use crate::entity::{
    home_open as open, home_pin as pin, home_state as home, home_widget as widget, member,
    space_goal as goal,
};
use crate::repository::{GoalRepository, KnowledgeRepository, PersonRepository, SpaceRepository};
use crate::{
    CallTarget, Caller, CallerError, Hint, OperationAccess, Scope, Write, WriteOperation,
    lock_tenant_for_write,
};

const MAX_WIDGETS: usize = 50;
const MAX_PINS: usize = 100;
const OPEN_KINDS: &[&str] = &[
    "request",
    "goal",
    "task",
    "entry",
    "file",
    "live_view",
    "agent",
    "space",
];
const OPEN_RETENTION: Duration = Duration::from_secs(14 * 24 * 60 * 60);

/// A widget to add; `from_space` is a space's ID or slug.
#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct NewWidget {
    pub kind: String,
    pub size: String,
    pub from_space: Option<String>,
    #[serde(default)]
    pub filters: HomeFilters,
}

/// A widget in a whole save: a saved one by its `id`, or a new one with its `kind`.
#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SavedWidget {
    #[schema(value_type = Option<String>, format = "uuid")]
    pub id: Option<Uuid>,
    pub kind: Option<String>,
    pub size: String,
    pub from_space: Option<String>,
    #[serde(default)]
    pub filters: HomeFilters,
}

/// One of Edit layout's whole save, an added widget or a removed one.
#[derive(Clone, Debug, Deserialize, Serialize, ToSchema)]
#[serde(untagged, deny_unknown_fields)]
pub enum LayoutChange {
    Add {
        add: NewWidget,
    },
    Remove {
        #[schema(value_type = String, format = "uuid")]
        remove: Uuid,
    },
    Save {
        revision: i64,
        widgets: Vec<SavedWidget>,
        #[schema(value_type = Vec<String>)]
        pins: Vec<Uuid>,
    },
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct HomePinTarget {
    pub kind: String,
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
}

/// One of a pin to add or a pin to remove.
#[derive(Clone, Debug, Deserialize, Serialize, ToSchema)]
#[serde(untagged, deny_unknown_fields)]
pub enum PinChange {
    Add {
        add: HomePinTarget,
    },
    Remove {
        #[schema(value_type = String, format = "uuid")]
        remove: Uuid,
    },
}

/// Writes the first visit's template once; `true` when this call created the Home.
pub async fn create_home_layout(
    write: &mut Write<'_>,
    caller: &Caller,
    namespace: &str,
) -> Result<(bool, Home), HomeError> {
    let actor = Actor::begin(write, caller, namespace, WriteOperation::CreateHomeLayout).await?;
    if let Some(row) = actor.home(write.transaction()).await? {
        return Ok((false, actor.unchanged(write, Some(&row)).await?));
    }
    let (first, lead) = first_visit(write.transaction(), caller).await?;
    let tx = write.transaction();
    let id = primary_key();
    let inserted = home::Entity::insert(home::ActiveModel {
        id: Set(id),
        tenant_id: Set(actor.tenant),
        person_id: Set(actor.person),
        account_id: Set(actor.account),
        revision: Set(1),
        template: Set(first.key.into()),
        setup_line_hidden: Set(false),
        created_at: Set(actor.now),
        updated_at: Set(actor.now),
    })
    .on_conflict(
        OnConflict::columns([home::Column::TenantId, home::Column::PersonId])
            .do_nothing()
            .to_owned(),
    )
    .exec_without_returning(tx)
    .await?;
    if inserted == 0 {
        let row = actor.home(tx).await?;
        return Ok((false, actor.unchanged(write, row.as_ref()).await?));
    }
    let mut widgets = template_widgets(&actor, id, first);
    if lead {
        widgets.sort_by_key(|row| row.kind.as_ref() != "since_you_looked");
    }
    insert_widgets(tx, widgets).await?;
    let row = actor.home(tx).await?;
    Ok((true, actor.saved(write, row.as_ref()).await?))
}

/// Applies Edit layout's save, or one widget added or removed, to the person's Home.
pub async fn change_home_layout(
    write: &mut Write<'_>,
    caller: &Caller,
    namespace: &str,
    change: LayoutChange,
) -> Result<Home, HomeError> {
    let operation = WriteOperation::ChangeHomeLayout;
    let actor = Actor::begin(write, caller, namespace, operation).await?;
    let row = actor.existing(write.transaction()).await?;
    let widgets = widget_rows(write.transaction(), &row).await?;
    match change {
        LayoutChange::Save {
            revision,
            widgets: draft,
            pins,
        } => {
            if revision != row.revision {
                return Err(HomeError::LayoutChanged);
            }
            save(write, caller, &actor, (&row, widgets), (draft, pins)).await?;
        }
        LayoutChange::Add { add } => {
            if widgets.len() >= MAX_WIDGETS {
                return Err(HomeError::TooManyWidgets);
            }
            let place = widgets.last().map_or(0, |widget| widget.place + 1);
            let added = new_widget(write, caller, (&actor, row.id), add, place).await?;
            insert_widgets(write.transaction(), vec![added]).await?;
        }
        LayoutChange::Remove { remove } => {
            if !widgets.iter().any(|widget| widget.id == remove) {
                return Err(HomeError::NotFound);
            }
            widget::Entity::delete_by_id(remove)
                .exec(write.transaction())
                .await?;
        }
    }
    let row = bump(write, row, None).await?;
    actor.saved(write, Some(&row)).await
}

/// Replaces the widgets with another template's, keeping the pins.
pub async fn change_home_template(
    write: &mut Write<'_>,
    caller: &Caller,
    namespace: &str,
    key: &str,
) -> Result<Home, HomeError> {
    let operation = WriteOperation::ChangeHomeTemplate;
    let actor = Actor::begin(write, caller, namespace, operation).await?;
    let chosen = template(key).ok_or_else(|| invalid("template", "Choose a template."))?;
    let row = actor.existing(write.transaction()).await?;
    apply(write, &actor, row, chosen).await
}

/// Replaces the widgets with those of the template last applied, keeping the pins.
pub async fn restore_home_layout(
    write: &mut Write<'_>,
    caller: &Caller,
    namespace: &str,
) -> Result<Home, HomeError> {
    let operation = WriteOperation::RestoreHomeLayout;
    let actor = Actor::begin(write, caller, namespace, operation).await?;
    let row = actor.existing(write.transaction()).await?;
    let applied = template(&row.template).ok_or_else(|| anyhow::anyhow!("Unknown template"))?;
    apply(write, &actor, row, applied).await
}

/// Hides for good the set-up line; the switch and gallery suggestions aren't offered yet.
pub async fn hide_home_suggestion(
    write: &mut Write<'_>,
    caller: &Caller,
    namespace: &str,
    suggestion: &str,
) -> Result<(), HomeError> {
    let operation = WriteOperation::HideHomeSuggestion;
    let actor = Actor::begin(write, caller, namespace, operation).await?;
    let known = matches!(suggestion, "setup_line" | "switch")
        || kinds::is_kind(&write.state().settings().widget_kinds, suggestion);
    if !known {
        return Err(invalid("suggestion", "Choose a suggestion Home shows."));
    }
    let row = actor.home(write.transaction()).await?;
    match row.filter(|row| suggestion == "setup_line" && !row.setup_line_hidden) {
        Some(row) => {
            let mut row = row.into_active_model();
            row.setup_line_hidden = Set(true);
            row.update(write.transaction()).await?;
            actor.publish(write).await?;
        }
        None => write.finish_without_record(),
    }
    Ok(())
}

/// Pins a goal or entry the person can read to their Home, or removes a pin.
pub async fn change_home_pins(
    write: &mut Write<'_>,
    caller: &Caller,
    namespace: &str,
    change: PinChange,
) -> Result<Home, HomeError> {
    let operation = WriteOperation::ChangeHomePins;
    let actor = Actor::begin(write, caller, namespace, operation).await?;
    let row = actor.existing(write.transaction()).await?;
    let pins = pin_rows(write.transaction(), row.id).await?;
    match change {
        PinChange::Add { add } => {
            let kind = match add.kind.as_str() {
                "entry" => HomePinKind::Entry,
                "goal" => HomePinKind::Goal,
                _ => {
                    return Err(invalid(
                        "kind",
                        "Home pins hold goals and Knowledge entries.",
                    ));
                }
            };
            if pins
                .iter()
                .any(|pin| pin.object_kind == kind.as_str() && pin.object_id == add.id)
            {
                return actor.unchanged(write, Some(&row)).await;
            }
            if pins.len() >= MAX_PINS {
                return Err(HomeError::TooManyPins);
            }
            let space = pinnable_space(write, caller, kind, add.id).await?;
            pin::ActiveModel {
                id: Set(primary_key()),
                tenant_id: Set(actor.tenant),
                home_id: Set(row.id),
                place: Set(pins.last().map_or(0, |pin| pin.place + 1)),
                object_kind: Set(kind.as_str().into()),
                object_id: Set(add.id),
                space_id: Set(space),
                outer_id: Set(add.id),
                created_at: Set(actor.now),
            }
            .insert(write.transaction())
            .await?;
        }
        PinChange::Remove { remove } => {
            if !pins.iter().any(|pin| pin.id == remove) {
                return Err(HomeError::NotFound);
            }
            pin::Entity::delete_by_id(remove)
                .exec(write.transaction())
                .await?;
        }
    }
    let row = bump(write, row, None).await?;
    actor.saved(write, Some(&row)).await
}

/// Logs the kind of an item opened from Home, kept 14 days.
pub async fn add_home_open(
    write: &mut Write<'_>,
    caller: &Caller,
    namespace: &str,
    kind: &str,
) -> Result<(), HomeError> {
    let actor = Actor::begin(write, caller, namespace, WriteOperation::AddHomeOpen).await?;
    if !OPEN_KINDS.contains(&kind) {
        return Err(invalid("kind", "Choose a kind of item Home opens."));
    }
    let Some(row) = actor.home(write.transaction()).await? else {
        write.finish_without_record();
        return Ok(());
    };
    let now = write.now_millis()?;
    let retention = i64::try_from(OPEN_RETENTION.as_millis()).map_err(anyhow::Error::from)?;
    open::Entity::delete_many()
        .filter(open::Column::TenantId.eq(actor.tenant))
        .filter(open::Column::HomeId.eq(row.id))
        .filter(open::Column::OpenedAt.lt(stored_time(now - retention)?))
        .exec(write.transaction())
        .await?;
    open::ActiveModel {
        id: Set(primary_key()),
        tenant_id: Set(actor.tenant),
        home_id: Set(row.id),
        kind: Set(kind.into()),
        opened_at: Set(stored_time(now)?),
    }
    .insert(write.transaction())
    .await?;
    actor.publish(write).await
}

struct Actor {
    tenant: Uuid,
    person: Uuid,
    account: Uuid,
    now: DateTimeWithTimeZone,
}

impl Actor {
    async fn begin(
        write: &mut Write<'_>,
        caller: &Caller,
        namespace: &str,
        operation: WriteOperation,
    ) -> Result<Self, HomeError> {
        require_home(write.state(), caller)?;
        write
            .begin_operation(caller, operation, CallTarget::None)
            .await??;
        let actor = Self {
            tenant: require_stored_id(&caller.tenant_id)?,
            person: require_stored_id(caller.person_id())?,
            account: require_stored_id(
                caller
                    .account_id
                    .as_deref()
                    .ok_or(CallerError::AccountDeleted)?,
            )?,
            now: stored_time(write.now_millis()?)?,
        };
        actor.lock_caller(write, caller).await?;
        check_caller_namespace(write.transaction(), caller, namespace)
            .await
            .map_err(namespace_refusal)?;
        Ok(actor)
    }

    // The lock order every Display state write takes.
    async fn lock_caller(&self, write: &Write<'_>, caller: &Caller) -> Result<(), HomeError> {
        let (state, tx) = (write.state(), write.transaction());
        state
            .display_accounts()
            .lock_display_account_in_transaction(tx, self.account)
            .await??;
        lock_tenant_for_write(tx, &caller.tenant_id).await?;
        if state.refresh_caller(tx, caller).await?.as_ref() != Some(caller) {
            return Err(HomeError::NotFound);
        }
        let active = PersonRepository::builder()
            .connection(tx)
            .build()
            .share_ids(&caller.tenant_id, &[caller.person_id().to_owned()])
            .await?
            .into_iter()
            .any(|person| person.removed_at.is_none());
        if !active {
            return Err(HomeError::NotFound);
        }
        if deleted(tx, ScopeKind::Account, self.account).await? {
            return Err(CallerError::AccountDeleted.into());
        }
        Ok(())
    }

    async fn home(&self, tx: &DatabaseTransaction) -> Result<Option<home::Model>, HomeError> {
        Ok(home::Entity::find()
            .filter(home::Column::TenantId.eq(self.tenant))
            .filter(home::Column::PersonId.eq(self.person))
            .lock(LockType::NoKeyUpdate)
            .one(tx)
            .await?)
    }

    async fn existing(&self, tx: &DatabaseTransaction) -> Result<home::Model, HomeError> {
        self.home(tx).await?.ok_or(HomeError::NotFound)
    }

    async fn unchanged(
        &self,
        write: &mut Write<'_>,
        row: Option<&home::Model>,
    ) -> Result<Home, HomeError> {
        let answer = home_answer(write.transaction(), row).await?;
        write.finish_without_record();
        Ok(answer)
    }

    async fn saved(
        &self,
        write: &mut Write<'_>,
        row: Option<&home::Model>,
    ) -> Result<Home, HomeError> {
        let answer = home_answer(write.transaction(), row).await?;
        self.publish(write).await?;
        Ok(answer)
    }

    /// Raises the display revision and hints the person's other devices.
    async fn publish(&self, write: &mut Write<'_>) -> Result<(), HomeError> {
        let (state, tx) = (write.state(), write.transaction());
        let revision = state
            .display_accounts()
            .raise_display_revision_in_transaction(tx, self.account)
            .await?;
        if let Some(bus) = &state.live_bus {
            let hint = Hint {
                scope: Scope::Account {
                    account_id: self.account,
                },
                kinds: ["display".into()].into(),
            }
            .with_display_revision(revision);
            bus.publish(tx, &[hint]).await?;
        }
        write.finish_without_record();
        Ok(())
    }
}

async fn deleted(tx: &DatabaseTransaction, kind: ScopeKind, id: Uuid) -> Result<bool, HomeError> {
    Ok(covering_tombstones(tx, &[ErasureScope { kind, id }])
        .await
        .map_err(anyhow::Error::from)?
        .iter()
        .any(|row| row.cause != ErasureCause::Removal))
}

/// The template a first Home takes, and whether Since you looked leads it.
async fn first_visit(
    tx: &DatabaseTransaction,
    caller: &Caller,
) -> Result<(&'static HomeTemplate, bool), HomeError> {
    let tenant = require_stored_id(&caller.tenant_id)?;
    let person = require_stored_id(caller.person_id())?;
    let mut memberships = member::Entity::find()
        .filter(member::Column::TenantId.eq(tenant))
        .filter(member::Column::AccountId.eq(person))
        .filter(member::Column::AgentId.is_null())
        .filter(member::Column::State.eq("active"))
        .all(tx)
        .await?;
    let live: HashSet<_> = SpaceRepository::builder()
        .connection(tx)
        .build()
        .live_by_ids(
            memberships
                .iter()
                .map(|row| row.space_id.to_string())
                .collect(),
        )
        .await?
        .into_iter()
        .map(|space| space.id)
        .collect();
    memberships.retain(|row| live.contains(&row.space_id));
    let viewer = !memberships.is_empty() && memberships.iter().all(|row| row.role == "viewer");
    let key = if viewer { FOLLOW_ALONG } else { BALANCED };
    let chosen = template(key).ok_or_else(|| anyhow::anyhow!("Unknown template"))?;
    let Some(last) = memberships.iter().max_by_key(|row| row.created_at) else {
        return Ok((chosen, false));
    };
    let waiting = count_waiting_requests_in_spaces(tx, caller)
        .await
        .map_err(anyhow::Error::from)?;
    let goals = goal::Entity::find().filter(goal::Column::TenantId.eq(tenant));
    let lead = waiting.is_empty()
        && goals
            .clone()
            .filter(goal::Column::OwnerPersonId.eq(person))
            .count(tx)
            .await?
            == 0
        && goals
            .filter(goal::Column::SpaceId.eq(last.space_id))
            .count(tx)
            .await?
            > 0;
    Ok((chosen, lead))
}

fn template_widgets(actor: &Actor, home: Uuid, chosen: &HomeTemplate) -> Vec<widget::ActiveModel> {
    (0..)
        .zip(chosen.widgets)
        .map(|(place, item)| widget::ActiveModel {
            id: Set(primary_key()),
            tenant_id: Set(actor.tenant),
            home_id: Set(home),
            place: Set(place),
            kind: Set(item.kind.into()),
            size: Set(item.size.into()),
            filters: Set(serde_json::json!({})),
            from_space: Set(None),
            created_at: Set(actor.now),
        })
        .collect()
}

async fn insert_widgets(
    tx: &DatabaseTransaction,
    widgets: Vec<widget::ActiveModel>,
) -> Result<(), HomeError> {
    if !widgets.is_empty() {
        widget::Entity::insert_many(widgets)
            .exec_without_returning(tx)
            .await?;
    }
    Ok(())
}

async fn delete_widgets(tx: &DatabaseTransaction, home: &home::Model) -> Result<(), HomeError> {
    widget::Entity::delete_many()
        .filter(widget::Column::TenantId.eq(home.tenant_id))
        .filter(widget::Column::HomeId.eq(home.id))
        .exec(tx)
        .await?;
    Ok(())
}

async fn bump(
    write: &Write<'_>,
    row: home::Model,
    template: Option<&str>,
) -> Result<home::Model, HomeError> {
    let revision = row.revision + 1;
    let mut row = row.into_active_model();
    row.revision = Set(revision);
    if let Some(template) = template {
        row.template = Set(template.into());
    }
    row.updated_at = Set(stored_time(write.now_millis()?)?);
    Ok(row.update(write.transaction()).await?)
}

async fn apply(
    write: &mut Write<'_>,
    actor: &Actor,
    row: home::Model,
    chosen: &HomeTemplate,
) -> Result<Home, HomeError> {
    delete_widgets(write.transaction(), &row).await?;
    let widgets = template_widgets(actor, row.id, chosen);
    insert_widgets(write.transaction(), widgets).await?;
    let row = bump(write, row, Some(chosen.key)).await?;
    actor.saved(write, Some(&row)).await
}

async fn save(
    write: &mut Write<'_>,
    caller: &Caller,
    actor: &Actor,
    (row, mut current): (&home::Model, Vec<widget::Model>),
    (draft, pins): (Vec<SavedWidget>, Vec<Uuid>),
) -> Result<(), HomeError> {
    if draft.len() > MAX_WIDGETS {
        return Err(HomeError::TooManyWidgets);
    }
    let mut saved = Vec::with_capacity(draft.len());
    for (place, item) in (0..).zip(draft) {
        saved.push(match item.id {
            Some(id) => {
                let index = current
                    .iter()
                    .position(|widget| widget.id == id)
                    .ok_or(HomeError::NotFound)?;
                let old = current.swap_remove(index);
                kept_widget(write, caller, old, (item.size, item.filters), place).await?
            }
            None => {
                let new = NewWidget {
                    kind: item
                        .kind
                        .ok_or_else(|| invalid("kind", "Choose a widget."))?,
                    size: item.size,
                    from_space: item.from_space,
                    filters: item.filters,
                };
                new_widget(write, caller, (actor, row.id), new, place).await?
            }
        });
    }
    delete_widgets(write.transaction(), row).await?;
    insert_widgets(write.transaction(), saved).await?;
    reorder_pins(write.transaction(), row.id, &pins).await
}

/// Revalidates a saved widget only when it changes, so one whose kind is gone never blocks a save.
async fn kept_widget(
    write: &Write<'_>,
    caller: &Caller,
    old: widget::Model,
    (size, mut filters): (String, HomeFilters),
    place: i64,
) -> Result<widget::ActiveModel, HomeError> {
    if size != old.size || filters != filters_of(&old)? {
        let shape = (old.kind.as_str(), size.as_str(), old.from_space.is_some());
        offered(write, shape, &filters)?;
        resolve_spaces(write, caller, &mut filters).await?;
    }
    Ok(widget::ActiveModel {
        id: Set(old.id),
        tenant_id: Set(old.tenant_id),
        home_id: Set(old.home_id),
        place: Set(place),
        kind: Set(old.kind),
        size: Set(size),
        filters: Set(serde_json::to_value(filters).map_err(anyhow::Error::from)?),
        from_space: Set(old.from_space),
        created_at: Set(old.created_at),
    })
}

async fn new_widget(
    write: &Write<'_>,
    caller: &Caller,
    (actor, home): (&Actor, Uuid),
    mut new: NewWidget,
    place: i64,
) -> Result<widget::ActiveModel, HomeError> {
    let shape = (
        new.kind.as_str(),
        new.size.as_str(),
        new.from_space.is_some(),
    );
    offered(write, shape, &new.filters)?;
    let from_space = match &new.from_space {
        Some(space) => Some(readable_space(write, caller, space).await?),
        None => None,
    };
    resolve_spaces(write, caller, &mut new.filters).await?;
    Ok(widget::ActiveModel {
        id: Set(primary_key()),
        tenant_id: Set(actor.tenant),
        home_id: Set(home),
        place: Set(place),
        kind: Set(new.kind),
        size: Set(new.size),
        filters: Set(serde_json::to_value(new.filters).map_err(anyhow::Error::from)?),
        from_space: Set(from_space),
        created_at: Set(actor.now),
    })
}

fn offered(
    write: &Write<'_>,
    shape: (&str, &str, bool),
    filters: &HomeFilters,
) -> Result<(), HomeError> {
    kinds::offers(&write.state().settings().widget_kinds, shape, filters).map_err(|field| {
        let message = match field {
            "kind" => "Home doesn't offer this widget.",
            "size" => "This widget doesn't come in that size.",
            _ => "This widget doesn't take those filters.",
        };
        invalid(field, message)
    })
}

async fn resolve_spaces(
    write: &Write<'_>,
    caller: &Caller,
    filters: &mut HomeFilters,
) -> Result<(), HomeError> {
    // Access is checked one space at a time; a widget names at most 50.
    for space in filters.get_mut("spaces").into_iter().flatten() {
        *space = readable_space(write, caller, space).await?.to_string();
    }
    Ok(())
}

async fn readable_space(
    write: &Write<'_>,
    caller: &Caller,
    reference: &str,
) -> Result<Uuid, HomeError> {
    let access = OperationAccess::Read(write.handle());
    Ok(check_space(access, caller, reference, READ_ROLES)
        .await?
        .space
        .id)
}

/// The space of a goal or published entry the person can read.
async fn pinnable_space(
    write: &Write<'_>,
    caller: &Caller,
    kind: HomePinKind,
    id: Uuid,
) -> Result<Uuid, HomeError> {
    let tx = write.transaction();
    let space = match kind {
        HomePinKind::Goal => GoalRepository::builder()
            .connection(tx)
            .build()
            .by_id(&id.to_string())
            .await?
            .map(|goal| goal.space_id),
        HomePinKind::Entry => {
            KnowledgeRepository::builder()
                .connection(tx)
                .build()
                .space_of(&caller.tenant_id, &id.to_string(), true)
                .await?
        }
    }
    .ok_or(HomeError::NotFound)?;
    if deleted(tx, ScopeKind::Record, id).await? {
        return Err(HomeError::NotFound);
    }
    readable_space(write, caller, &space.to_string()).await
}

async fn reorder_pins(
    tx: &DatabaseTransaction,
    home: Uuid,
    order: &[Uuid],
) -> Result<(), HomeError> {
    let rows = pin_rows(tx, home).await?;
    let distinct: HashSet<_> = order.iter().collect();
    if rows.len() != order.len()
        || distinct.len() != order.len()
        || !rows.iter().all(|row| distinct.contains(&row.id))
    {
        return Err(invalid("pins", "Send each of Home's pins once."));
    }
    let moved: Vec<_> = (0..)
        .zip(order)
        .filter_map(|(place, id)| {
            let mut row = rows
                .iter()
                .find(|row| row.id == *id)?
                .clone()
                .into_active_model();
            row.place = Set(place);
            Some(row)
        })
        .collect();
    if moved.is_empty() {
        return Ok(());
    }
    pin::Entity::delete_many()
        .filter(pin::Column::HomeId.eq(home))
        .exec(tx)
        .await?;
    pin::Entity::insert_many(moved)
        .exec_without_returning(tx)
        .await?;
    Ok(())
}
