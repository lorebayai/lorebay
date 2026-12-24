use std::slice::from_ref;

use chrono::Utc;
use lorebay_http::ApiTime;
use sea_orm::{ColumnTrait, DatabaseTransaction, EntityTrait, QueryFilter};

use super::templates::{self, BALANCED};
use super::{OVERVIEW_PAGE, SpaceLayout, SpaceLayoutError, invalid, require_space_layouts};
use crate::domain::comments::PersonRef;
use crate::domain::space_access::{READ_ROLES, check_caller_namespace, check_space};
use crate::entity::{space, space_layout as layout};
use crate::repository::PinLockRepository;
use crate::{CallTarget, Caller, LibraryState, OperationAccess, SpaceAccessError, people_names};

/// A space's shared layout, which every member may read.
pub async fn get_space_layout(
    state: &LibraryState,
    caller: &Caller,
    namespace: &str,
    space: &str,
    page: &str,
) -> Result<SpaceLayout, SpaceLayoutError> {
    require_space_layouts(state, caller)?;
    state
        .run_read(
            caller,
            "get_space_layout",
            CallTarget::Space(space),
            async |handle| {
                let tx = handle.transaction();
                check_caller_namespace(tx, caller, namespace)
                    .await
                    .map_err(SpaceAccessError::from)?;
                let found =
                    check_space(OperationAccess::Read(handle), caller, space, READ_ROLES).await?;
                check_page(page)?;
                check_live(tx, &found.space).await?;
                let row = find(tx, &found.space).await?;
                answer(tx, caller, row.as_ref()).await
            },
        )
        .await
}

pub(super) fn check_page(page: &str) -> Result<(), SpaceLayoutError> {
    if page != OVERVIEW_PAGE {
        return Err(invalid("page", "Only the Overview has a layout."));
    }
    Ok(())
}

/// Not found once the space or its organization is being erased.
pub(super) async fn check_live(
    tx: &DatabaseTransaction,
    space: &space::Model,
) -> Result<(), SpaceLayoutError> {
    if PinLockRepository(tx)
        .scope_gone(space.tenant_id, space.id)
        .await
        .map_err(anyhow::Error::from)?
    {
        return Err(SpaceAccessError::NotFound.into());
    }
    Ok(())
}

pub(super) async fn find(
    tx: &DatabaseTransaction,
    space: &space::Model,
) -> Result<Option<layout::Model>, SpaceLayoutError> {
    Ok(layout::Entity::find()
        .filter(layout::Column::TenantId.eq(space.tenant_id))
        .filter(layout::Column::SpaceId.eq(space.id))
        .filter(layout::Column::Page.eq(OVERVIEW_PAGE))
        .one(tx)
        .await?)
}

pub(super) async fn answer(
    tx: &DatabaseTransaction,
    caller: &Caller,
    row: Option<&layout::Model>,
) -> Result<SpaceLayout, SpaceLayoutError> {
    let Some(row) = row else {
        return Ok(SpaceLayout {
            page: OVERVIEW_PAGE.to_owned(),
            template: Some(BALANCED.to_owned()),
            widgets: templates::widgets(BALANCED)
                .ok_or_else(|| anyhow::anyhow!("Unknown template"))?,
            revision: 0,
            saved_by: None,
            saved_at: None,
            setup_card: None,
        });
    };
    Ok(SpaceLayout {
        page: row.page.clone(),
        template: row.template.clone(),
        widgets: serde_json::from_value(row.widgets.clone()).map_err(anyhow::Error::from)?,
        revision: row.revision,
        saved_by: Some(saver(tx, caller, row).await?),
        saved_at: Some(ApiTime(row.saved_at.with_timezone(&Utc))),
        setup_card: None,
    })
}

pub(super) async fn saver(
    tx: &DatabaseTransaction,
    caller: &Caller,
    row: &layout::Model,
) -> Result<PersonRef, SpaceLayoutError> {
    let id = row.saved_by.to_string();
    let name = people_names(tx, &caller.tenant_id, from_ref(&id))
        .await?
        .remove(&id)
        .ok_or_else(|| anyhow::anyhow!("Missing layout author"))?;
    Ok(PersonRef {
        id: row.saved_by,
        name,
    })
}
