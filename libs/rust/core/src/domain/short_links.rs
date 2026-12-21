use sea_orm::{ConnectionTrait, DbErr};

use super::id::{CROCKFORD_ALPHABET, LINK_TOKEN_LENGTH, random_link_token};
use super::space_access::{READ_ROLES, check_space};
use super::spaces::{build_space, person_for};
use super::stored::stored_id;
use crate::operation::OperationAccess;
use crate::repository::{ShortLinkRepository, SpaceRepository};
use crate::{CallTarget, Caller, LibraryState, Space, SpaceAccessError, SpaceError};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LinkKind {
    ConsentHandOff,
    Goal,
    Space,
}

pub enum FoundLink {
    ConsentHandOff,
    Space { tenant_id: String },
}

/// Accepts exactly eight lowercase Crockford Base32 characters.
pub fn valid_link_token(token: &str) -> bool {
    token.len() == LINK_TOKEN_LENGTH && token.bytes().all(|byte| CROCKFORD_ALPHABET.contains(&byte))
}

/// Reserves a token across all link kinds in the caller's transaction.
pub async fn reserve_link_token<C: ConnectionTrait>(
    connection: &C,
    kind: LinkKind,
) -> Result<String, DbErr> {
    let reservations = ShortLinkRepository::builder()
        .connection(connection)
        .build();
    for _ in 0..ALLOCATION_ATTEMPTS {
        let token = random_link_token()
            .map_err(|error| DbErr::Custom(format!("Could not generate short link: {error}")))?;
        if reservations.reserve(&token, kind.letter()).await? {
            return Ok(token);
        }
    }
    Err(DbErr::Custom(
        "Could not reserve a unique short link".into(),
    ))
}

/// Reads the kind and a space's tenant, or `None` for an unknown token or deleted space.
pub async fn find_link<C: ConnectionTrait>(
    connection: &C,
    token: &str,
) -> Result<Option<FoundLink>, DbErr> {
    let reservations = ShortLinkRepository::builder()
        .connection(connection)
        .build();
    match reservations.kind_of(token).await?.as_deref() {
        Some("c") => Ok(Some(FoundLink::ConsentHandOff)),
        Some("s") => Ok(SpaceRepository::builder()
            .connection(connection)
            .build()
            .by_link_token(token)
            .await?
            .map(|space| FoundLink::Space {
                tenant_id: space.tenant_id.to_string(),
            })),
        _ => Ok(None),
    }
}

pub fn short_link_address(web_base: &str, kind: LinkKind, token: &str) -> String {
    format!(
        "{}/{}/{token}",
        web_base.trim_end_matches('/'),
        kind.letter()
    )
}

/// Resolves a space token under the caller's current read access in their tenant.
pub async fn read_space_link(
    state: &LibraryState,
    caller: &Caller,
    token: &str,
) -> Result<Space, SpaceError> {
    if !valid_link_token(token) {
        return Err(SpaceAccessError::NotFound.into());
    }
    state
        .run_read(
            caller,
            "get_link",
            CallTarget::ShortLink(token),
            async |handle| {
                let space = SpaceRepository::builder()
                    .connection(handle.transaction())
                    .build()
                    .by_link_token(token)
                    .await?
                    .filter(|space| Some(space.tenant_id) == stored_id(&caller.tenant_id))
                    .ok_or(SpaceAccessError::NotFound)?;
                let authorized = check_space(
                    OperationAccess::Read(handle),
                    caller,
                    &space.id.to_string(),
                    READ_ROLES,
                )
                .await?;
                let caller_person = person_for(handle, caller).await?;
                build_space(
                    handle.transaction(),
                    state.settings(),
                    &caller.tenant_id,
                    authorized,
                    caller_person,
                )
                .await
            },
        )
        .await
}

impl LinkKind {
    const fn letter(self) -> &'static str {
        match self {
            Self::ConsentHandOff => "c",
            Self::Goal => "g",
            Self::Space => "s",
        }
    }
}

const ALLOCATION_ATTEMPTS: usize = 4;
