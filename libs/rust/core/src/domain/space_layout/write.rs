use std::collections::HashMap;

use chrono::{TimeDelta, Utc};
use lorebay_http::ApiTime;
use lorebay_messages::{Value, message};
use lorebay_types::Released;
use sea_orm::sea_query::OnConflict;
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter, Set};
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::read::{answer, check_page, find, person_ref};
use super::templates::{self, BALANCED};
use super::{
    LayoutWidget, OVERVIEW_PAGE, SpaceLayout, SpaceLayoutError, invalid, require_lead,
    require_space_layouts,
};
use crate::domain::home::offers;
use crate::domain::id::primary_key;
use crate::domain::space_access::{
    AuthorizedSpace, READ_ROLES, check_caller_namespace, check_space,
};
use crate::domain::stored::{require_stored_id, stored_time};
use crate::entity::{space, space_layout as layout};
use crate::repository::MemberRepository;
use crate::{
    CallTarget, Caller, Hint, HomeFilters, OperationAccess, Scope, SpaceAccessError, SpaceEntry,
    SpaceLimits, WidgetKinds, Write, WriteOperation, lock_tenant_for_write, messages, open_space,
};

/// Edit layout's whole save: the widgets in order, from the revision it was opened at.
#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub struct LayoutSave {
    /// `overview`, the default.
    #[builder(default = None)]
    pub page: Option<String>,
    pub revision: i64,
    pub widgets: Vec<LayoutWidget>,
    /// The template the saved widgets started from.
    #[builder(default = None)]
    pub template: Option<String>,
}

/// Saves a space's widgets, their order and sizes, as its Owners and Admins may.
pub async fn change_space_layout(
    write: &mut Write<'_>,
    caller: &Caller,
    at: (&str, &str),
    save: LayoutSave,
) -> Result<SpaceLayout, SpaceLayoutError> {
    let operation = WriteOperation::ChangeSpaceLayout;
    let open = Open::begin(write, caller, at, operation).await?;
    check_page(save.page.as_deref().unwrap_or(OVERVIEW_PAGE))?;
    let released = &write.state().settings().released;
    let template = match save.template {
        Some(code) => known(&code, released).map(|_| code)?,
        None => open.template(),
    };
    open.check_revision(write, caller, save.revision).await?;
    let limits = write.state().settings().core.spaces;
    let widgets = kept(
        &open.widgets(released)?,
        save.widgets,
        &limits,
        write.state().settings().core.texts.name,
    )?;
    open.save(write, caller, (template, widgets)).await
}

/// Replaces a space's widgets with a template's own.
pub async fn change_space_template(
    write: &mut Write<'_>,
    caller: &Caller,
    at: (&str, &str),
    (template, revision): (&str, i64),
) -> Result<SpaceLayout, SpaceLayoutError> {
    let operation = WriteOperation::ChangeSpaceTemplate;
    let open = Open::begin(write, caller, at, operation).await?;
    let widgets = numbered(known(template, &write.state().settings().released)?);
    open.check_revision(write, caller, revision).await?;
    open.save(write, caller, (template.to_owned(), widgets))
        .await
}

/// Returns an edited layout to its template's own; one already there stays as it is.
pub async fn restore_space_layout(
    write: &mut Write<'_>,
    caller: &Caller,
    at: (&str, &str),
    (page, revision): (&str, i64),
) -> Result<SpaceLayout, SpaceLayoutError> {
    let operation = WriteOperation::RestoreSpaceLayout;
    let open = Open::begin(write, caller, at, operation).await?;
    check_page(page)?;
    open.check_revision(write, caller, revision).await?;
    let released = write.state().settings().released.clone();
    let template = open.template();
    let own = known(&template, &released)?;
    let drawn = |widgets: &[LayoutWidget]| -> Vec<(String, String, HomeFilters)> {
        widgets
            .iter()
            .map(|item| (item.kind.clone(), item.size.clone(), item.filters.clone()))
            .collect()
    };
    if drawn(&open.widgets(&released)?) == drawn(&own) {
        let card = Some(&open.space);
        let tx = write.transaction();
        let layout = answer(tx, caller, open.row.as_ref(), card, &released).await?;
        write.finish_without_record();
        return Ok(layout);
    }
    open.save(write, caller, (template, numbered(own))).await
}

/// The layout a lead's write starts from.
struct Open {
    space: space::Model,
    row: Option<layout::Model>,
}

impl Open {
    async fn begin(
        write: &mut Write<'_>,
        caller: &Caller,
        at: (&str, &str),
        operation: WriteOperation,
    ) -> Result<Self, SpaceLayoutError> {
        let space = lead_space(write, caller, at, operation).await?;
        let row = find(write.transaction(), &space).await?;
        Ok(Self { space, row })
    }

    async fn check_revision(
        &self,
        write: &Write<'_>,
        caller: &Caller,
        revision: i64,
    ) -> Result<(), SpaceLayoutError> {
        if revision != self.row.as_ref().map_or(0, |row| row.revision) {
            return Err(self.stale(write, caller).await?);
        }
        Ok(())
    }

    fn template(&self) -> String {
        let saved = self.row.as_ref().and_then(|row| row.template.clone());
        saved.unwrap_or_else(|| BALANCED.to_owned())
    }

    fn widgets(&self, released: &Released) -> Result<Vec<LayoutWidget>, SpaceLayoutError> {
        match &self.row {
            Some(row) => {
                Ok(serde_json::from_value(row.widgets.clone()).map_err(anyhow::Error::from)?)
            }
            None => known(BALANCED, released),
        }
    }

    /// Writes the next revision, unless another write took it, and hints the space's pages.
    async fn save(
        self,
        write: &mut Write<'_>,
        caller: &Caller,
        (template, widgets): (String, Vec<LayoutWidget>),
    ) -> Result<SpaceLayout, SpaceLayoutError> {
        let written = self.store(write, caller, (template, widgets)).await?;
        let tx = write.transaction();
        let row = find(tx, &self.space).await?;
        if written == 0 {
            let winner = Self { row, ..self };
            return Err(winner.stale(write, caller).await?);
        }
        let released = &write.state().settings().released;
        let layout = answer(tx, caller, row.as_ref(), Some(&self.space), released).await?;
        hint_space(write, &self.space).await?;
        write.finish_without_record();
        Ok(layout)
    }

    /// The rows written: none when another write holds the revision.
    async fn store(
        &self,
        write: &Write<'_>,
        caller: &Caller,
        (template, widgets): (String, Vec<LayoutWidget>),
    ) -> Result<u64, SpaceLayoutError> {
        let now = stored_time(write.now_millis()?)?;
        let person = require_stored_id(caller.person_id())?;
        let widgets = serde_json::to_value(widgets).map_err(anyhow::Error::from)?;
        let tx = write.transaction();
        if let Some(row) = &self.row {
            let change = layout::ActiveModel {
                template: Set(Some(template)),
                widgets: Set(widgets),
                revision: Set(row.revision + 1),
                saved_by: Set(person),
                saved_at: Set(now),
                updated_at: Set(now),
                ..Default::default()
            };
            let changed = layout::Entity::update_many()
                .set(change)
                .filter(layout::Column::Id.eq(row.id))
                .filter(layout::Column::Revision.eq(row.revision))
                .exec(tx)
                .await?;
            return Ok(changed.rows_affected);
        }
        let row = layout::ActiveModel {
            id: Set(primary_key()),
            tenant_id: Set(self.space.tenant_id),
            space_id: Set(self.space.id),
            page: Set(OVERVIEW_PAGE.to_owned()),
            template: Set(Some(template)),
            widgets: Set(widgets),
            revision: Set(1),
            saved_by: Set(person),
            saved_at: Set(now),
            created_at: Set(now),
            updated_at: Set(now),
        };
        let taken = OnConflict::columns([
            layout::Column::TenantId,
            layout::Column::SpaceId,
            layout::Column::Page,
        ])
        .do_nothing()
        .to_owned();
        Ok(layout::Entity::insert(row)
            .on_conflict(taken)
            .exec_without_returning(tx)
            .await?)
    }

    /// The refusal that names who saved the layout the caller hasn't seen.
    async fn stale(
        &self,
        write: &Write<'_>,
        caller: &Caller,
    ) -> Result<SpaceLayoutError, SpaceLayoutError> {
        // No row means a revision this space never had.
        let Some(row) = &self.row else {
            return Ok(invalid(
                "revision",
                message!(messages, "core-validation-failed-layout-revision"),
            ));
        };
        let now = stored_time(write.now_millis()?)?;
        Ok(SpaceLayoutError::LayoutChanged {
            saved_by: person_ref(write.transaction(), caller, row.saved_by).await?,
            saved_at: ApiTime(row.saved_at.with_timezone(&Utc)),
            elapsed: now - row.saved_at,
            revision: row.revision,
        })
    }
}

/// Locks a space for a write of the Display state its Owners and Admins share.
pub(super) async fn lead_space(
    write: &mut Write<'_>,
    caller: &Caller,
    (namespace, space): (&str, &str),
    operation: WriteOperation,
) -> Result<space::Model, SpaceLayoutError> {
    require_space_layouts(write.state(), caller)?;
    write
        .begin_operation(caller, operation, CallTarget::Space(space))
        .await??;
    lock_tenant_for_write(write.transaction(), &caller.tenant_id)
        .await
        .map_err(SpaceAccessError::from)?;
    check_caller_namespace(write.transaction(), caller, namespace)
        .await
        .map_err(SpaceAccessError::from)?;
    let found = lead(write, caller, space).await?;
    // The tenant lock holds off every erasure of the space, and opening it reads those made.
    let space_row = open_space(write, found.space.id, SpaceEntry::Target(found.role)).await?;
    // From here the locked space's ID: its address can move to another space while this waits.
    let space = space_row.id.to_string();
    MemberRepository::builder()
        .connection(write.transaction())
        .build()
        .share_space(&space)
        .await?;
    // A role that changed while this waited for the members' rows counts.
    let current = lead(write, caller, &space).await?;
    write.check_planned_space(current.space.id)?;
    Ok(current.space)
}

/// Tells the pages of the space's members to read its Display state again.
pub(super) async fn hint_space(
    write: &Write<'_>,
    space: &space::Model,
) -> Result<(), SpaceLayoutError> {
    if let Some(bus) = &write.state().live_bus {
        let hint = Hint {
            scope: Scope::Space {
                tenant_id: space.tenant_id,
                space_id: space.id,
            },
            kinds: ["display".into()].into(),
        };
        bus.publish(write.transaction(), &[hint]).await?;
    }
    Ok(())
}

async fn lead(
    write: &Write<'_>,
    caller: &Caller,
    space: &str,
) -> Result<AuthorizedSpace, SpaceAccessError> {
    let access = OperationAccess::Read(write.handle());
    let found = check_space(access, caller, space, READ_ROLES).await?;
    require_lead(&found)?;
    Ok(found)
}

fn known(template: &str, released: &Released) -> Result<Vec<LayoutWidget>, SpaceLayoutError> {
    templates::widgets(template, released).ok_or_else(|| {
        invalid(
            "template",
            message!(messages, "core-validation-failed-template"),
        )
    })
}

fn numbered(widgets: Vec<LayoutWidget>) -> Vec<LayoutWidget> {
    widgets
        .into_iter()
        .map(|widget| LayoutWidget {
            instance_id: Some(primary_key()),
            ..widget
        })
        .collect()
}

/// The widgets a save keeps: a saved one under its ID, an added one under a new ID.
fn kept(
    saved: &[LayoutWidget],
    sent: Vec<LayoutWidget>,
    limits: &SpaceLimits,
    name_limit: usize,
) -> Result<Vec<LayoutWidget>, SpaceLayoutError> {
    if sent.len() > limits.home_widgets {
        let count = Value::Count(i64::try_from(limits.home_widgets).unwrap_or(i64::MAX));
        return Err(invalid(
            "widgets",
            message!(
                messages,
                "core-validation-failed-layout-widgets-limit",
                count = count
            ),
        ));
    }
    let mut saved: HashMap<Uuid, &LayoutWidget> = saved
        .iter()
        .filter_map(|widget| Some((widget.instance_id?, widget)))
        .collect();
    sent.into_iter()
        .map(|mut widget| {
            // Taking the entry refuses an ID sent twice.
            let before = widget
                .instance_id
                .map(|id| {
                    saved
                        .remove(&id)
                        .filter(|before| before.kind == widget.kind)
                        .ok_or_else(|| {
                            invalid(
                                "widgets",
                                message!(messages, "core-validation-failed-layout-widgets-held"),
                            )
                        })
                })
                .transpose()?;
            if before
                .is_none_or(|before| before.size != widget.size || before.filters != widget.filters)
            {
                offered(&widget, limits.home_filter_values, name_limit)?;
            }
            widget.instance_id.get_or_insert_with(primary_key);
            Ok(widget)
        })
        .collect()
}

fn offered(
    widget: &LayoutWidget,
    most_values: usize,
    name_limit: usize,
) -> Result<(), SpaceLayoutError> {
    if !widget.filters.is_empty() {
        return Err(invalid(
            "filters",
            message!(messages, "core-validation-failed-layout-filters"),
        ));
    }
    let host = WidgetKinds::default();
    let shape = (widget.kind.as_str(), widget.size.as_str(), true);
    offers(&host, shape, (&widget.filters, most_values, name_limit)).map_err(|field| {
        invalid(
            field,
            message!(messages, "core-validation-failed-layout-widget-offered"),
        )
    })
}

pub(super) enum Elapsed {
    Days(i64),
    Hours(i64),
    JustNow,
    Minutes(i64),
}

impl Elapsed {
    pub(super) fn from_delta(elapsed: TimeDelta) -> Self {
        match elapsed.num_minutes() {
            ..1 => Self::JustNow,
            minutes @ 1..60 => Self::Minutes(minutes),
            minutes @ 60..1440 => Self::Hours(minutes / 60),
            minutes => Self::Days(minutes / 1440),
        }
    }
}

/// A past time in words, such as "11 minutes ago".
pub(crate) fn ago(elapsed: TimeDelta) -> String {
    let (count, unit) = match Elapsed::from_delta(elapsed) {
        Elapsed::JustNow => return "just now".to_owned(),
        Elapsed::Minutes(count) => (count, "minute"),
        Elapsed::Hours(count) => (count, "hour"),
        Elapsed::Days(count) => (count, "day"),
    };
    let plural = if count == 1 { "" } else { "s" };
    format!("{count} {unit}{plural} ago")
}
