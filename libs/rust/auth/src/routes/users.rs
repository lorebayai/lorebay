use std::collections::BTreeSet;

use axum::Json;
use axum::extract::rejection::PathRejection;
use axum::extract::{FromRef, FromRequestParts, Path, State};
use axum::http::request::Parts;
use lorebay_core::{
    ListedDirectoryPerson, OrgRole, PageOptions, PeopleListOptions, PeopleSort, SpaceRoleCap,
    SpaceRoleCaps, read_namespace,
};
use lorebay_http::{
    ApiQuery, ApiTime, PageQuery, ProblemResponse, record_server_error, server_internal,
    validation_failed,
};
use lorebay_messages::{Value as MessageValue, message};
use lorebay_problem::{InvalidField, ProblemDocument};
use serde::Serialize;
use typed_builder::TypedBuilder;
use utoipa::openapi::{ObjectBuilder, RefOr, Schema, SchemaFormat, Type};
use utoipa::{IntoParams, PartialSchema, ToSchema};
use uuid::Uuid;

use crate::AuthState;
use crate::domain::caller::VerifiedCaller;
use crate::domain::list_users;
use crate::domain::stored::stored_id;
use crate::me::namespaces::NamespaceListRole;
use crate::messages;
use crate::problem::{
    invalid_field, name_or_role_message, not_found, org_role_field_message, person_problem,
    tenant_problem,
};

use super::people::{optional_time, required_time};

#[derive(Clone, Debug)]
pub(crate) struct CanonicalUuidParam;

impl PartialSchema for CanonicalUuidParam {
    fn schema() -> RefOr<Schema> {
        ObjectBuilder::new()
            .schema_type(Type::String)
            .format(Some(SchemaFormat::Custom("uuid".into())))
            .pattern(Some(
                "^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$",
            ))
            .into()
    }
}

impl ToSchema for CanonicalUuidParam {}

#[derive(Clone, Copy, Debug, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
#[expect(dead_code, reason = "utoipa query parameter schema")]
pub(crate) enum PeopleSortParam {
    Name,
    Role,
}

#[derive(Clone, Debug, IntoParams, TypedBuilder)]
#[into_params(parameter_in = Query)]
#[builder(field_defaults(setter(into)))]
#[expect(dead_code, reason = "utoipa parameter schema for PeopleListQuery")]
pub(crate) struct PeopleListParams {
    /// Substring match against display name.
    #[builder(default = None)]
    find: Option<String>,
    /// Include former members who left or were removed.
    #[param(required = false)]
    #[builder(default = None)]
    former: Option<bool>,
    /// Filter to canonical lowercase hyphenated person UUIDs (repeatable, 1 to 100 unless the server sets more).
    #[param(required = false, inline, min_items = 1, max_items = 100)]
    #[builder(default = None)]
    person_id: Option<Vec<CanonicalUuidParam>>,
    /// Filter by org role.
    #[param(inline)]
    #[builder(default = None)]
    role: Option<NamespaceListRole>,
    /// Order by `name` (default) or `role`.
    #[param(inline)]
    #[builder(default = None)]
    sort: Option<PeopleSortParam>,
    /// A space's slug or ID: a caller who may add people to it also gets their caps.
    #[builder(default = None)]
    space: Option<String>,
}

#[derive(Clone, Debug)]
pub(crate) struct PeopleListQuery {
    find: Option<String>,
    former: bool,
    page: PageQuery,
    person_ids: Option<BTreeSet<Uuid>>,
    role: Option<OrgRole>,
    sort: PeopleSort,
    space: Option<String>,
}

impl PeopleListQuery {
    fn into_options(self) -> PeopleListOptions {
        PeopleListOptions::builder()
            .former(self.former)
            .find(self.find)
            .role(self.role)
            .person_ids(self.person_ids)
            .sort(self.sort)
            .space(self.space)
            .page(
                PageOptions::builder()
                    .page_size(u64::from(self.page.limit()))
                    .cursor(self.page.cursor().map(str::to_owned))
                    .build(),
            )
            .build()
    }
}

#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct PeopleQueryBuilder {
    #[builder(default = Vec::new())]
    errors: Vec<InvalidField>,
    #[builder(default = None)]
    find: Option<String>,
    #[builder(default = None)]
    former: Option<bool>,
    #[builder(default = 0)]
    person_id_count: usize,
    #[builder(default = BTreeSet::new())]
    person_ids: BTreeSet<Uuid>,
    #[builder(default = None)]
    role: Option<OrgRole>,
    #[builder(default = None)]
    sort: Option<PeopleSort>,
    #[builder(default = None)]
    space: Option<String>,
    #[builder(default = false)]
    too_many_ids: bool,
}

impl PeopleQueryBuilder {
    fn push(&mut self, name: &str, value: String, filter_ids: usize) {
        match name {
            "former" => self.push_former(&value),
            "find" if self.find.is_some() => self.push_duplicate("find"),
            "find" => self.find = Some(value),
            "role" => self.push_role(&value),
            "sort" => self.push_sort(&value),
            "space" if self.space.is_some() => self.push_duplicate("space"),
            "space" => self.space = Some(value),
            "person_id" => self.push_person_id(&value, filter_ids),
            _ => {}
        }
    }

    fn push_duplicate(&mut self, field: &str) {
        self.errors.push(invalid_field(
            field,
            "invalid",
            message!(
                messages,
                "auth-validation-failed-field-once",
                field = MessageValue::Text(field.to_owned())
            ),
        ));
    }

    fn push_former(&mut self, value: &str) {
        if self.former.is_some() {
            return self.push_duplicate("former");
        }
        match value {
            "true" => self.former = Some(true),
            "false" => self.former = Some(false),
            _ => self.errors.push(invalid_field(
                "former",
                "invalid",
                message!(messages, "auth-validation-failed-bool"),
            )),
        }
    }

    fn push_role(&mut self, value: &str) {
        if self.role.is_some() {
            return self.push_duplicate("role");
        }
        match OrgRole::parse(value) {
            Some(role) => self.role = Some(role),
            None => self
                .errors
                .push(invalid_field("role", "invalid", org_role_field_message())),
        }
    }

    fn push_sort(&mut self, value: &str) {
        if self.sort.is_some() {
            return self.push_duplicate("sort");
        }
        match value {
            "name" => self.sort = Some(PeopleSort::Name),
            "role" => self.sort = Some(PeopleSort::Role),
            _ => self
                .errors
                .push(invalid_field("sort", "invalid", name_or_role_message())),
        }
    }

    fn push_person_id(&mut self, value: &str, filter_ids: usize) {
        self.person_id_count += 1;
        if self.person_id_count > filter_ids {
            if !self.too_many_ids {
                self.too_many_ids = true;
                self.errors.push(invalid_field(
                    "person_id",
                    "too_many",
                    message!(
                        messages,
                        "auth-validation-failed-people-filter-ids",
                        max = MessageValue::Count(i64::try_from(filter_ids).unwrap_or(i64::MAX))
                    ),
                ));
            }
            return;
        }
        match stored_id(value) {
            Some(id) => {
                self.person_ids.insert(id);
            }
            None => self.errors.push(invalid_field(
                "person_id",
                "invalid",
                message!(messages, "auth-validation-failed-person-id-uuid"),
            )),
        }
    }

    fn finish(self, page: PageQuery) -> Result<PeopleListQuery, ProblemResponse> {
        if !self.errors.is_empty() {
            return Err(validation_failed(self.errors).into());
        }
        Ok(PeopleListQuery {
            find: self.find,
            former: self.former.unwrap_or(false),
            page,
            person_ids: (self.person_id_count > 0).then_some(self.person_ids),
            role: self.role,
            sort: self.sort.unwrap_or_default(),
            space: self.space,
        })
    }
}

impl<S: Send + Sync> FromRequestParts<S> for PeopleListQuery
where
    AuthState: FromRef<S>,
{
    type Rejection = ProblemResponse;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let page = PageQuery::from_request_parts(parts, state).await?;
        let ApiQuery(values) =
            ApiQuery::<Vec<(String, String)>>::from_request_parts(parts, state).await?;
        let state = AuthState::from_ref(state);
        let filter_ids = state.library.settings().core.filter_ids;
        let mut builder = PeopleQueryBuilder::builder().build();
        for (name, value) in values {
            builder.push(&name, value, filter_ids);
        }
        builder.finish(page)
    }
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PersonRoleCap {
    role: &'static str,
    set_by: String,
}

impl From<SpaceRoleCap> for PersonRoleCap {
    fn from(cap: SpaceRoleCap) -> Self {
        Self::builder()
            .role(cap.role.as_str())
            .set_by(cap.set_by)
            .build()
    }
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PersonListItem {
    id: String,
    username: String,
    name: String,
    #[schema(required = true)]
    role: Option<NamespaceListRole>,
    added_at: ApiTime,
    #[schema(required = true)]
    removed_at: Option<ApiTime>,
    #[schema(required = true)]
    left: Option<bool>,
    agents: u64,
    #[schema(required = true)]
    photo: Option<String>,
    /// The highest Space role the server allows this person, null without a cap; left out unless
    /// the caller is an org admin or may add people to the named space.
    #[serde(skip_serializing_if = "Option::is_none")]
    space_role_cap: Option<Option<PersonRoleCap>>,
    /// This and `takes_ownerless` are sent to an org's admins and their agents only.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    reach: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    takes_ownerless: Option<Option<String>>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PeoplePage {
    items: Vec<PersonListItem>,
    total: u64,
    #[schema(required = true)]
    next_cursor: Option<String>,
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/people",
    operation_id = "list_people",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        PageQuery,
        PeopleListParams,
    ),
    responses(
        (status = 200, body = PeoplePage),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended; agent_sign_in.ended. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "agent.disconnected; agent.no_space; caller.person_only; space.sponsor_removed; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
    ),
)]
pub(crate) async fn list(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
    path: Result<Path<String>, PathRejection>,
    query: Result<PeopleListQuery, ProblemResponse>,
) -> Result<Json<PeoplePage>, ProblemResponse> {
    let Path(namespace) = path.map_err(|_| not_found())?;
    read_namespace(&state.library, &caller.library_caller(), &namespace)
        .await
        .map_err(tenant_problem)?;
    let query = query?;
    let users = list_users(&state, &caller, query.into_options())
        .await
        .map_err(person_problem)?;
    let items = users
        .items
        .into_iter()
        .map(|item| person_list_item(item, users.space_role_caps))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Json(
        PeoplePage::builder()
            .items(items)
            .total(users.total)
            .next_cursor(users.next_cursor)
            .build(),
    ))
}

fn person_list_item(
    item: ListedDirectoryPerson,
    caps: SpaceRoleCaps,
) -> Result<PersonListItem, ProblemResponse> {
    let role = item
        .role
        .as_deref()
        .map(|value| {
            OrgRole::parse(value)
                .map(NamespaceListRole::from)
                .ok_or_else(|| {
                    record_server_error("stored account_person role is invalid", value);
                    ProblemResponse::from(server_internal())
                })
        })
        .transpose()?;
    let left = item.person.removed_at.map(|_| item.person.left);
    Ok(PersonListItem::builder()
        .id(item.person.id)
        .username(item.person.username)
        .name(item.person.name)
        .role(role)
        .added_at(required_time(item.person.created_at)?)
        .removed_at(optional_time(item.person.removed_at)?)
        .left(left)
        .agents(item.agents)
        .photo(None)
        .space_role_cap(caps.field(item.person.space_role_cap.map(PersonRoleCap::from)))
        .reach(item.grants.as_ref().map(|grants| grants.reach))
        .takes_ownerless(item.grants.map(|grants| grants.takes_ownerless))
        .build())
}
