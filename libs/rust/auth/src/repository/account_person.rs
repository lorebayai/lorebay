use sea_orm::ActiveValue::{Set, Unchanged};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{
    Alias, Cond, Expr, ExprTrait, Func, JoinType, LockType, Order, Query, SelectStatement,
};
use sea_orm::{
    ActiveEnum as _, ActiveModelTrait, ColumnTrait, ConnectionTrait, DbBackend, DbErr, DeriveIden,
    EntityTrait, FromQueryResult, QueryFilter, QueryOrder, QuerySelect,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::{SpaceTenant, live_tenant};
use crate::entity::account_person::{ActiveModel, Column, Entity, Model};
use crate::entity::{account, account_change, account_identity, account_password};
use crate::repository::account_change::AccountChangeKind;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AccountPersonRepository<'a, C> {
    pub connection: &'a C,
}

#[derive(Clone, Debug, FromQueryResult, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PersonLookupRow {
    pub account_id: Uuid,
    pub name: String,
    pub username: String,
    pub org_person_id: Option<Uuid>,
}

#[derive(Clone, Debug, FromQueryResult, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AccountPersonRow {
    pub tenant_id: Uuid,
    pub person_id: Uuid,
    pub role: Option<String>,
    pub removed_at: Option<DateTimeWithTimeZone>,
}

#[derive(Clone, Debug, FromQueryResult)]
pub(crate) struct AccountOrgPersonRow {
    pub tenant_id: Uuid,
    pub person_id: Uuid,
    pub role: Option<String>,
    pub removed_at: Option<DateTimeWithTimeZone>,
    pub name: Option<String>,
}

#[derive(Clone, Debug, FromQueryResult, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct OrgMemberRow {
    pub person_id: Uuid,
    pub role: Option<String>,
    pub email: Option<String>,
    pub email_verified_at: Option<DateTimeWithTimeZone>,
    pub deleting: bool,
}

#[derive(Clone, Debug, FromQueryResult, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct OrgAccountRow {
    pub account_id: Uuid,
    pub role: Option<String>,
    pub email: Option<String>,
    pub email_verified_at: Option<DateTimeWithTimeZone>,
    pub language: Option<String>,
    pub language_detected: Option<String>,
    pub deleting: bool,
}

#[derive(Clone, Debug, FromQueryResult, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct OrgRoleRow {
    pub role: Option<String>,
}

#[derive(Clone, Debug, FromQueryResult, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PersonAccountRow {
    pub person_id: Uuid,
    pub account_id: Uuid,
}

#[derive(Clone, Debug, FromQueryResult, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TenantLinkRow {
    pub account_id: Uuid,
    pub tenant_id: Uuid,
    pub person_id: Uuid,
}

impl<C: ConnectionTrait> AccountPersonRepository<'_, C> {
    pub async fn account_people(&self, account_id: Uuid) -> Result<Vec<AccountPersonRow>, DbErr> {
        // A deleted org's link stays after its person's rows are removed.
        let query = people_select(JoinType::LeftJoin)
            .column((Entity, Column::TenantId))
            .column((SpacePerson::Table, SpacePerson::RemovedAt))
            .and_where(Expr::col((Entity, Column::AccountId)).eq(account_id))
            .order_by((Entity, Column::TenantId), Order::Asc)
            .order_by((Entity, Column::PersonId), Order::Asc)
            .to_owned();
        AccountPersonRow::find_by_statement(self.connection.get_database_backend().build(&query))
            .all(self.connection)
            .await
    }

    pub async fn account_org_people(
        &self,
        account_id: Uuid,
    ) -> Result<Vec<AccountOrgPersonRow>, DbErr> {
        let query = people_select(JoinType::LeftJoin)
            .column((Entity, Column::TenantId))
            .column((SpacePerson::Table, SpacePerson::RemovedAt))
            .column((SpacePerson::Table, SpacePerson::Name))
            .and_where(Expr::col((Entity, Column::AccountId)).eq(account_id))
            .order_by((Entity, Column::TenantId), Order::Asc)
            .order_by((Entity, Column::PersonId), Order::Asc)
            .to_owned();
        AccountOrgPersonRow::find_by_statement(self.connection.get_database_backend().build(&query))
            .all(self.connection)
            .await
    }

    pub async fn active_roles(
        &self,
        tenant: Uuid,
        person: Option<Uuid>,
        role: Option<&str>,
    ) -> Result<Vec<OrgRoleRow>, DbErr> {
        let mut query = active_people_select(tenant);
        if let Some(person) = person {
            query.and_where(Expr::col((Entity, Column::PersonId)).eq(person));
        }
        if let Some(role) = role {
            query.and_where(Expr::col((Entity, Column::Role)).eq(role));
        }
        OrgRoleRow::find_by_statement(self.connection.get_database_backend().build(&query))
            .all(self.connection)
            .await
    }

    pub async fn active_members(&self, tenant: Uuid) -> Result<Vec<OrgMemberRow>, DbErr> {
        let query = active_members_select(tenant);
        OrgMemberRow::find_by_statement(self.connection.get_database_backend().build(&query))
            .all(self.connection)
            .await
    }

    pub async fn active_org_accounts(
        &self,
        tenant: Uuid,
        role: Option<&str>,
    ) -> Result<Vec<OrgAccountRow>, DbErr> {
        let mut query = active_members_select(tenant);
        query.column((Entity, Column::AccountId)).columns([
            (account::Entity, account::Column::Language),
            (account::Entity, account::Column::LanguageDetected),
        ]);
        if let Some(role) = role {
            query.and_where(Expr::col((Entity, Column::Role)).eq(role));
        }
        OrgAccountRow::find_by_statement(self.connection.get_database_backend().build(&query))
            .all(self.connection)
            .await
    }

    pub async fn active_member_by_address(
        &self,
        tenant: Uuid,
        key: &str,
    ) -> Result<Option<OrgMemberRow>, DbErr> {
        let query = active_members_select(tenant)
            .and_where(account::Column::EmailKey.eq(key))
            .and_where(account::Column::EmailVerifiedAt.is_not_null())
            .and_where(live_tenant(tenant))
            .to_owned();
        OrgMemberRow::find_by_statement(self.connection.get_database_backend().build(&query))
            .one(self.connection)
            .await
    }

    pub async fn in_tenant(&self, tenant_id: Uuid) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::TenantId.eq(tenant_id))
            .all(self.connection)
            .await
    }

    pub async fn by_account_and_tenant(
        &self,
        account_id: Uuid,
        tenant_id: Uuid,
    ) -> Result<Option<Model>, DbErr> {
        Entity::find_by_id((account_id, tenant_id))
            .one(self.connection)
            .await
    }

    pub async fn by_account(&self, account_id: Uuid) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::AccountId.eq(account_id))
            .all(self.connection)
            .await
    }

    pub async fn by_person(
        &self,
        tenant_id: Uuid,
        person_id: Uuid,
    ) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::TenantId.eq(tenant_id))
            .filter(Column::PersonId.eq(person_id))
            .one(self.connection)
            .await
    }

    pub async fn lock_share(
        &self,
        account_id: Uuid,
        tenant_id: Uuid,
    ) -> Result<Option<Model>, DbErr> {
        self.lock_link(account_id, tenant_id, LockType::Share).await
    }

    pub async fn lock_no_key_update(
        &self,
        account_id: Uuid,
        tenant_id: Uuid,
    ) -> Result<Option<Model>, DbErr> {
        self.lock_link(account_id, tenant_id, LockType::NoKeyUpdate)
            .await
    }

    pub async fn lock_for_removal(
        &self,
        account_id: Uuid,
        tenant_id: Uuid,
    ) -> Result<Option<Model>, DbErr> {
        self.lock_link(account_id, tenant_id, LockType::Update)
            .await
    }

    pub async fn set_role(
        &self,
        account_id: Uuid,
        tenant_id: Uuid,
        role: &str,
    ) -> Result<Model, DbErr> {
        ActiveModel {
            account_id: Unchanged(account_id),
            tenant_id: Unchanged(tenant_id),
            role: Set(Some(role.to_owned())),
            ..Default::default()
        }
        .update(self.connection)
        .await
    }

    pub async fn insert(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.insert(self.connection).await
    }

    pub async fn delete_by_account(&self, account_id: Uuid) -> Result<(), DbErr> {
        Entity::delete_many()
            .filter(Column::AccountId.eq(account_id))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn accounts_by_persons(
        &self,
        tenant_id: Uuid,
        person_ids: &[Uuid],
    ) -> Result<Vec<PersonAccountRow>, DbErr> {
        Entity::find()
            .select_only()
            .columns([Column::PersonId, Column::AccountId])
            .filter(Column::TenantId.eq(tenant_id))
            .filter(Column::PersonId.is_in(person_ids.iter().copied()))
            .into_model::<PersonAccountRow>()
            .all(self.connection)
            .await
    }

    pub async fn person_identities(
        &self,
        tenant_id: Uuid,
        ids: &[Uuid],
    ) -> Result<Vec<(Uuid, Uuid, Option<String>)>, DbErr> {
        let deleting = Query::select()
            .expr(Expr::val(1))
            .from(account_change::Entity)
            .and_where(
                Expr::col(account_change::Column::AccountId).equals((Entity, Column::AccountId)),
            )
            .and_where(
                Expr::col(account_change::Column::Kind).eq(AccountChangeKind::Deletion.to_value()),
            )
            .to_owned();
        let query = active_people_select(tenant_id)
            .column((Entity, Column::AccountId))
            .and_where(Expr::col((Entity, Column::PersonId)).is_in(ids.iter().copied()))
            .and_where(Expr::exists(deleting).not())
            .to_owned();
        self.connection
            .query_all(&query)
            .await?
            .into_iter()
            .map(|row| {
                Ok((
                    row.try_get("", "person_id")?,
                    row.try_get("", "account_id")?,
                    row.try_get("", "role")?,
                ))
            })
            .collect()
    }

    pub async fn links_by_accounts(
        &self,
        account_ids: &[Uuid],
    ) -> Result<Vec<TenantLinkRow>, DbErr> {
        Entity::find()
            .select_only()
            .columns([Column::AccountId, Column::TenantId, Column::PersonId])
            .filter(Column::AccountId.is_in(account_ids.iter().copied()))
            .order_by_asc(Column::AccountId)
            .order_by_asc(Column::TenantId)
            .order_by_asc(Column::PersonId)
            .into_model::<TenantLinkRow>()
            .all(self.connection)
            .await
    }

    pub async fn lookup_by_folded_name(
        &self,
        org_tenant_id: Uuid,
        folded_name: &str,
    ) -> Result<Vec<PersonLookupRow>, DbErr> {
        let query = lookup_by_folded_name_select(org_tenant_id, folded_name);
        PersonLookupRow::find_by_statement(self.connection.get_database_backend().build(&query))
            .all(self.connection)
            .await
    }

    async fn lock_link(
        &self,
        account_id: Uuid,
        tenant_id: Uuid,
        mode: LockType,
    ) -> Result<Option<Model>, DbErr> {
        let mut query = Entity::find_by_id((account_id, tenant_id));
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock(mode);
        }
        query.one(self.connection).await
    }
}

pub(crate) fn tenant_roles_select(tenant_id: Uuid) -> SelectStatement {
    Query::select()
        .column(Column::PersonId)
        .column(Column::Role)
        .from(Entity)
        .and_where(Column::TenantId.eq(tenant_id))
        .to_owned()
}

pub(crate) fn live_member_ids(tenant: Uuid) -> SelectStatement {
    active_members_select(tenant)
        .clear_selects()
        .clear_order_by()
        .column((Entity, Column::PersonId))
        .and_where(Expr::col((account_change::Entity, account_change::Column::Id)).is_null())
        .to_owned()
}

#[derive(DeriveIden)]
enum SpacePerson {
    Id,
    Name,
    NameFolded,
    RemovedAt,
    Table,
    TenantId,
}

fn lookup_by_folded_name_select(org_tenant_id: Uuid, folded_name: &str) -> SelectStatement {
    let org_link = Alias::new("org_link");
    let org_person = Alias::new("org_person");
    let personal_link = Alias::new("personal_link");
    let personal_person = Alias::new("personal_person");
    let personal_tenant = Alias::new("personal_tenant");
    let deletion = Alias::new("deletion");
    let mut query = Query::select();
    query
        .expr_as(
            Expr::col((account::Entity, account::Column::Id)),
            Alias::new("account_id"),
        )
        .expr_as(
            Func::coalesce([
                Expr::col((org_person.clone(), SpacePerson::Name)),
                Expr::col((personal_person.clone(), SpacePerson::Name)),
            ]),
            Alias::new("name"),
        )
        .expr_as(
            Expr::col((personal_tenant.clone(), SpaceTenant::Slug)),
            Alias::new("username"),
        )
        .expr_as(
            Expr::col((org_person.clone(), SpacePerson::Id)),
            Alias::new("org_person_id"),
        )
        .from(account::Entity);
    join_deletion_and_personal(
        &mut query,
        &deletion,
        &personal_tenant,
        &personal_link,
        &personal_person,
    );
    join_org_person(&mut query, org_tenant_id, &org_link, &org_person);
    query
        .and_where(Expr::col((deletion, account_change::Column::Id)).is_null())
        .and_where(not_unfinished_account())
        .and_where(not_unconfirmed_sign_up())
        .and_where(
            Expr::expr(Func::coalesce([
                Expr::col((org_person, SpacePerson::NameFolded)),
                Expr::col((personal_person, SpacePerson::NameFolded)),
            ]))
            .eq(folded_name),
        )
        .to_owned()
}

fn account_exists<E: EntityTrait + Copy>(col: E::Column) -> SelectStatement {
    Query::select()
        .expr(Expr::val(1))
        .from(E::default())
        .and_where(Expr::col((E::default(), col)).equals((account::Entity, account::Column::Id)))
        .to_owned()
}

fn not_unfinished_account() -> Expr {
    let other_link = Alias::new("other_link");
    let has_other_link = Query::select()
        .expr(Expr::val(1))
        .from_as(Entity, other_link.clone())
        .and_where(
            Expr::col((other_link.clone(), Column::AccountId))
                .equals((account::Entity, account::Column::Id)),
        )
        .and_where(
            Expr::col((other_link, Column::TenantId))
                .not_equals((account::Entity, account::Column::NamespaceTenantId)),
        )
        .to_owned();
    Cond::any()
        .add(Expr::col((account::Entity, account::Column::AddingTenantId)).is_null())
        .add(Expr::col((account::Entity, account::Column::SignedInBefore)).eq(true))
        .add(Expr::exists(account_exists::<account_password::Entity>(
            account_password::Column::AccountId,
        )))
        .add(Expr::exists(account_exists::<account_identity::Entity>(
            account_identity::Column::AccountId,
        )))
        .add(Expr::exists(has_other_link))
        .into()
}

fn not_unconfirmed_sign_up() -> Expr {
    Cond::any()
        .add(Expr::col((account::Entity, account::Column::EmailKey)).is_null())
        .add(Expr::col((account::Entity, account::Column::EmailVerifiedAt)).is_not_null())
        .into()
}

fn join_deletion_and_personal(
    query: &mut SelectStatement,
    deletion: &Alias,
    personal_tenant: &Alias,
    personal_link: &Alias,
    personal_person: &Alias,
) {
    query
        .join_as(
            JoinType::LeftJoin,
            account_change::Entity,
            deletion.clone(),
            Cond::all()
                .add(
                    Expr::col((deletion.clone(), account_change::Column::AccountId))
                        .equals((account::Entity, account::Column::Id)),
                )
                .add(
                    Expr::col((deletion.clone(), account_change::Column::Kind))
                        .eq(AccountChangeKind::Deletion.to_value()),
                ),
        )
        .join_as(
            JoinType::InnerJoin,
            SpaceTenant::Table,
            personal_tenant.clone(),
            Cond::all()
                .add(
                    Expr::col((personal_tenant.clone(), SpaceTenant::Id))
                        .equals((account::Entity, account::Column::NamespaceTenantId)),
                )
                .add(Expr::col((personal_tenant.clone(), SpaceTenant::DeletedAt)).is_null()),
        )
        .join_as(
            JoinType::InnerJoin,
            Entity,
            personal_link.clone(),
            Cond::all()
                .add(
                    Expr::col((personal_link.clone(), Column::AccountId))
                        .equals((account::Entity, account::Column::Id)),
                )
                .add(
                    Expr::col((personal_link.clone(), Column::TenantId))
                        .equals((account::Entity, account::Column::NamespaceTenantId)),
                ),
        )
        .join_as(
            JoinType::InnerJoin,
            SpacePerson::Table,
            personal_person.clone(),
            Cond::all()
                .add(
                    Expr::col((personal_person.clone(), SpacePerson::TenantId))
                        .equals((personal_link.clone(), Column::TenantId)),
                )
                .add(
                    Expr::col((personal_person.clone(), SpacePerson::Id))
                        .equals((personal_link.clone(), Column::PersonId)),
                ),
        );
}

fn join_org_person(
    query: &mut SelectStatement,
    org_tenant_id: Uuid,
    org_link: &Alias,
    org_person: &Alias,
) {
    query
        .join_as(
            JoinType::LeftJoin,
            Entity,
            org_link.clone(),
            Cond::all()
                .add(
                    Expr::col((org_link.clone(), Column::AccountId))
                        .equals((account::Entity, account::Column::Id)),
                )
                .add(Expr::col((org_link.clone(), Column::TenantId)).eq(org_tenant_id)),
        )
        .join_as(
            JoinType::LeftJoin,
            SpacePerson::Table,
            org_person.clone(),
            Cond::all()
                .add(
                    Expr::col((org_person.clone(), SpacePerson::TenantId))
                        .equals((org_link.clone(), Column::TenantId)),
                )
                .add(
                    Expr::col((org_person.clone(), SpacePerson::Id))
                        .equals((org_link.clone(), Column::PersonId)),
                ),
        );
}

fn active_members_select(tenant: Uuid) -> SelectStatement {
    active_people_select(tenant)
        .columns([
            (account::Entity, account::Column::Email),
            (account::Entity, account::Column::EmailVerifiedAt),
        ])
        .expr_as(
            Expr::col((account_change::Entity, account_change::Column::Id)).is_not_null(),
            Alias::new("deleting"),
        )
        .inner_join(
            account::Entity,
            Expr::col((account::Entity, account::Column::Id)).equals((Entity, Column::AccountId)),
        )
        .join(
            JoinType::LeftJoin,
            account_change::Entity,
            Cond::all()
                .add(
                    Expr::col((account_change::Entity, account_change::Column::AccountId))
                        .equals((Entity, Column::AccountId)),
                )
                .add(
                    Expr::col((account_change::Entity, account_change::Column::Kind))
                        .eq(AccountChangeKind::Deletion.to_value()),
                ),
        )
        .to_owned()
}

fn active_people_select(tenant: Uuid) -> SelectStatement {
    people_select(JoinType::InnerJoin)
        .and_where(Expr::col((Entity, Column::TenantId)).eq(tenant))
        .and_where(Expr::col((SpacePerson::Table, SpacePerson::RemovedAt)).is_null())
        .order_by((Entity, Column::PersonId), Order::Asc)
        .to_owned()
}

fn people_select(join: JoinType) -> SelectStatement {
    Query::select()
        .columns([(Entity, Column::PersonId), (Entity, Column::Role)])
        .from(Entity)
        .join(
            join,
            SpacePerson::Table,
            Cond::all()
                .add(
                    Expr::col((SpacePerson::Table, SpacePerson::Id))
                        .equals((Entity, Column::PersonId)),
                )
                .add(
                    Expr::col((SpacePerson::Table, SpacePerson::TenantId))
                        .equals((Entity, Column::TenantId)),
                ),
        )
        .to_owned()
}

pub(super) fn active_tenants_for_account(account: Uuid) -> SelectStatement {
    let mut query = people_select(JoinType::InnerJoin);
    query.clear_selects();
    query
        .column((Entity, Column::TenantId))
        .and_where(Expr::col((Entity, Column::AccountId)).eq(account))
        .and_where(Expr::col((SpacePerson::Table, SpacePerson::RemovedAt)).is_null())
        .to_owned()
}
