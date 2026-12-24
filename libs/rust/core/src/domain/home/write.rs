use std::collections::HashSet;

use lorebay_storage::{
    ErasureCause, Scope as ErasureScope, ScopeKind, covering_tombstones, guard_tombstones,
};

use sea_orm::sea_query::{LockType, OnConflict};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, DatabaseTransaction, EntityTrait, IntoActiveModel,
    PaginatorTrait, QueryFilter, QuerySelect, Set, prelude::DateTimeWithTimeZone,
};
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::read::{home_answer, pin_rows, widget_rows};
use super::save::{new_widget, save};
use super::target::Targets;
use super::templates::{BALANCED, FOLLOW_ALONG, HomeTemplate, template};
use super::{Home, HomeError, HomeFilters, HomePinKind, invalid, kinds, require_home};
use crate::domain::display_caller::lock_display_caller;
use crate::domain::id::primary_key;
use crate::domain::space_access::check_caller_namespace;
use crate::domain::stored::{require_stored_id, stored_time};
use crate::domain::waiting_requests::count_waiting_requests_in_spaces;
use crate::entity::{
    home_open as open, home_pin as pin, home_state as home, home_widget as widget, member,
    space_goal as goal,
};
use crate::repository::SpaceRepository;
use crate::{CallTarget, Caller, CallerError, Hint, Scope, Write, WriteOperation};

pub(in crate::domain) const MAX_WIDGETS: usize = 50;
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

/// A widget to add; `from_space` is a space's ID or slug.
#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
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
#[serde(deny_unknown_fields)]
pub struct SavedWidget {
    #[schema(value_type = Option<String>, format = "uuid")]
    pub id: Option<Uuid>,
    pub kind: Option<String>,
    pub size: String,
    pub from_space: Option<String>,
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
        /// The template the saved widgets came from, when Edit layout applied one.
        #[serde(default)]
        template: Option<String>,
    },
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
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
        for (place, widget) in (0..).zip(&mut widgets) {
            widget.place = Set(place);
        }
    }
    insert_widgets(tx, widgets).await?;
    let row = actor.home(tx).await?;
    Ok((true, actor.saved(write, row.as_ref(), Vec::new()).await?))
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
    let mut scopes = Vec::new();
    let mut applied = None;
    match change {
        LayoutChange::Save {
            revision,
            widgets,
            pins,
            template: key,
        } => {
            if revision != row.revision {
                return Err(HomeError::LayoutChanged);
            }
            applied = key.as_deref().map(known_template).transpose()?;
            let mut targets = Targets::new(write, caller);
            save(&mut targets, &row, (widgets, pins), actor.now).await?;
            scopes = targets.into_scopes();
        }
        LayoutChange::Add { add } => {
            let widgets = widget_rows(write.transaction(), &row).await?.shown;
            if widgets.len() >= MAX_WIDGETS {
                return Err(HomeError::TooManyWidgets);
            }
            let place = widgets.last().map_or(0, |widget| widget.place + 1);
            let mut targets = Targets::new(write, caller);
            let added = new_widget(&mut targets, &row, add, (place, actor.now)).await?;
            scopes = targets.into_scopes();
            insert_widgets(write.transaction(), vec![added]).await?;
        }
        LayoutChange::Remove { remove } => {
            let widgets = widget_rows(write.transaction(), &row).await?.shown;
            if !widgets.iter().any(|widget| widget.id == remove) {
                return Err(HomeError::NotFound);
            }
            widget::Entity::delete_by_id(remove)
                .exec(write.transaction())
                .await?;
        }
    }
    let row = bump(write, row, applied.map(|chosen| chosen.key)).await?;
    actor.saved(write, Some(&row), scopes).await
}

fn known_template(key: &str) -> Result<&'static HomeTemplate, HomeError> {
    template(key).ok_or_else(|| invalid("template", "Choose a template."))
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
    let chosen = known_template(key)?;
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
            row.updated_at = Set(actor.now);
            row.update(write.transaction()).await?;
            actor.publish(write, Vec::new()).await?;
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
    let pins = pin_rows(write.transaction(), &row).await?;
    let mut scopes = Vec::new();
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
            let mut targets = Targets::new(write, caller);
            let space = targets.pinned(kind, add.id).await?;
            scopes = targets.into_scopes();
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
    actor.saved(write, Some(&row), scopes).await
}

/// Logs the kind of an item opened from Home, which retention keeps 14 days.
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
    open::ActiveModel {
        id: Set(primary_key()),
        tenant_id: Set(actor.tenant),
        home_id: Set(row.id),
        kind: Set(kind.into()),
        opened_at: Set(stored_time(write.now_millis()?)?),
    }
    .insert(write.transaction())
    .await?;
    actor.publish(write, Vec::new()).await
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
        let (state, tx) = (write.state(), write.transaction());
        if !lock_display_caller::<HomeError>(state, tx, caller, actor.account).await? {
            return Err(HomeError::NotFound);
        }
        check_caller_namespace(tx, caller, namespace).await?;
        Ok(actor)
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
        scopes: Vec<ErasureScope>,
    ) -> Result<Home, HomeError> {
        let answer = home_answer(write.transaction(), row).await?;
        self.publish(write, scopes).await?;
        Ok(answer)
    }

    /// Holds off erasures of everything the write touched until it commits, in the one call
    /// that keeps their locks in order.
    async fn guard(
        &self,
        tx: &DatabaseTransaction,
        mut scopes: Vec<ErasureScope>,
    ) -> Result<(), HomeError> {
        let account = ErasureScope {
            kind: ScopeKind::Account,
            id: self.account,
        };
        scopes.push(account);
        scopes.push(ErasureScope {
            kind: ScopeKind::Tenant,
            id: self.tenant,
        });
        guard_tombstones(tx, scopes.iter().copied())
            .await
            .map_err(anyhow::Error::from)?;
        let erased: Vec<_> = covering_tombstones(tx, &scopes)
            .await
            .map_err(anyhow::Error::from)?
            .into_iter()
            .filter(|row| row.cause != ErasureCause::Removal)
            .collect();
        if erased.iter().any(|row| row.scope == account) {
            return Err(CallerError::AccountDeleted.into());
        }
        if !erased.is_empty() {
            return Err(HomeError::NotFound);
        }
        Ok(())
    }

    /// Raises the display revision and hints the person's other devices.
    async fn publish(
        &self,
        write: &mut Write<'_>,
        scopes: Vec<ErasureScope>,
    ) -> Result<(), HomeError> {
        let (state, tx) = (write.state(), write.transaction());
        self.guard(tx, scopes).await?;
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
    actor.saved(write, Some(&row), Vec::new()).await
}
