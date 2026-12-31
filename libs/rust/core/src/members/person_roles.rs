use sea_orm::{DbErr, Set};

use crate::SpaceRole;
use crate::entity::{member, space_person};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PersonMemberRoles {
    own: SpaceRole,
    authorized: SpaceRole,
    through_reach: bool,
}

impl PersonMemberRoles {
    pub(crate) fn of(person: &space_person::Model, own: SpaceRole) -> Result<Self, DbErr> {
        let cap = person
            .space_role_cap
            .as_deref()
            .map(parse_role)
            .transpose()?;
        Ok(Self {
            own,
            authorized: own.capped(cap),
            through_reach: false,
        })
    }

    pub(crate) fn of_reach_join(person: &space_person::Model) -> Result<Self, DbErr> {
        Ok(Self {
            through_reach: true,
            ..Self::of(person, SpaceRole::Owner)?
        })
    }

    pub(crate) fn own(self) -> SpaceRole {
        self.own
    }

    pub(crate) fn authorized(self) -> SpaceRole {
        self.authorized
    }

    pub(crate) fn through_reach(self) -> bool {
        self.through_reach
    }

    pub(crate) fn set_on(self, model: &mut member::ActiveModel) {
        model.own_role = Set(self.own().as_str().to_owned());
        model.role = Set(self.authorized().as_str().to_owned());
        model.through_reach = Set(self.through_reach());
    }
}

pub(crate) fn parse_role(value: &str) -> Result<SpaceRole, DbErr> {
    SpaceRole::try_from(value).map_err(|error| DbErr::Type(error.to_string()))
}

pub(crate) fn returning_role(
    grant: SpaceRole,
    existing: Option<&member::Model>,
) -> Result<SpaceRole, DbErr> {
    let lowered = existing
        .filter(|row| row.state != "active")
        .and_then(|row| row.lowered_role.as_deref())
        .map(parse_role)
        .transpose()?;
    Ok(grant.capped(lowered))
}
