use std::mem::take;

use lorebay_http::set_openapi_bearer_auth;
use utoipa::OpenApi;
use utoipa::openapi::path::{Operation, ParameterBuilder, ParameterIn};
use utoipa::openapi::schema::{AnyOf, Schema};
use utoipa::openapi::{Object, OpenApi as Document, RefOr, Required, Type};

use crate::{
    comments, exports, feed, figures, files, goals, home, knowledge, mutes, namespaces,
    person_requests, personal_context, pins, search, seen_state, space_layouts, space_members,
    spaces, tasks, view_choices, write_keys,
};

#[derive(OpenApi)]
#[openapi(paths(
    crate::person_requests_actions::offer,
    crate::person_requests_actions::ask_sponsor,
    crate::person_requests_actions::goal_ask_sponsor,
    crate::person_requests_actions::ask,
    crate::person_requests_actions::ask_approval,
    crate::person_requests_actions::ask_approval_in_namespace,
    crate::person_requests_actions::answer,
    crate::person_requests_actions::answer_namespace,
    crate::person_requests_actions::approve,
    crate::person_requests_actions::approve_namespace,
    crate::person_requests_actions::decline,
    crate::person_requests_actions::decline_namespace,
    crate::person_requests_actions::hand_off,
    crate::person_requests_actions::hand_off_namespace,
    crate::person_requests_actions::reassign,
    crate::person_requests_actions::not_me,
    write_keys::outcome,
    comments::list,
    comments::add,
    comments::edit,
    comments::remove,
    comments::remove_text,
    comments::refuse_request,
    goals::writes::change,
    goals::writes::make_standing,
    goals::writes::gates,
    goals::writes::drop,
    goals::writes::reopen,
    goals::writes::confirm,
    goals::writes::ack,
    goals::writes::answer,
    goals::writes::offer,
    goals::writes::accept,
    goals::writes::block,
    goals::writes::not_yet,
    goals::writes::pursue,
    goals::writes::join,
    goals::writes::release,
    goals::findings::add,
    goals::plans::revise,
    goals::rounds::add,
    goals::spend::add,
    goals::updates::add,
    goals::set,
    goals::propose,
    goals::writes::approve,
    goals::writes::edit_review,
    goals::writes::propose_change,
    goals::writes::decline,
    goals::writes::suggest,
    goals::list,
    goals::list_namespace,
    goals::read,
    goals::bearings::bearings,
    goals::history::history,
    goals::outline::outline,
    goals::bearings::dead_ends,
    goals::bearings::done_condition,
    goals::writes::bind,
    crate::preview_grants::issue,
    crate::preview_grants::renew,
    crate::previews::read,
    crate::previews::text,
    crate::previews::listing,
    pins::list,
    pins::add,
    pins::move_to,
    pins::remove,
    search::search,
    namespaces::read,
    spaces::list,
    spaces::create,
    spaces::read,
    spaces::change,
    spaces::join_as_owner,
    spaces::join_prompt,
    spaces::account_join_prompt,
    spaces::rotate_join_code,
    spaces::archive,
    spaces::restore,
    spaces::remove,
    spaces::remove_agent,
    space_members::list,
    space_members::add,
    space_members::change,
    space_members::leave,
    space_members::remove,
    tasks::list,
    tasks::list_namespace,
    tasks::suggest,
    tasks::get_suggestion,
    tasks::withdraw_suggestion,
    tasks::address_suggestion,
    tasks::decline_suggestion,
    tasks::read_back_suggestion,
    tasks::correct_suggestion,
    tasks::create,
    tasks::read,
    tasks::read_by_id,
    tasks::change,
    tasks::claim,
    tasks::append_checkpoint,
    tasks::history,
    tasks::outline,
    tasks::finish,
    tasks::cancel,
    tasks::remove_blocker,
    tasks::review,
    tasks::accept,
    tasks::return_task,
    tasks::not_me_task,
    tasks::decline,
    tasks::verify,
    person_requests::list_namespace,
    person_requests::read_namespace,
    person_requests::list,
    person_requests::read,
    person_requests::revise,
    person_requests::revisions,
    person_requests::withdraw,
    person_requests::withdraw_namespace,
    person_requests::submit,
    person_requests::approve,
    person_requests::decline,
    person_requests::dismiss,
    person_requests::view,
    knowledge::list,
    knowledge::health,
    knowledge::reads,
    knowledge::create,
    knowledge::not_me,
    knowledge::move_entry,
    knowledge::read,
    knowledge::change,
    knowledge::attach,
    knowledge::remove,
    knowledge::history,
    knowledge::erase,
    knowledge::erase_proposal,
    knowledge::erase_version,
    knowledge::restore,
    knowledge::review_date,
    knowledge::rule,
    knowledge::up_to_date,
    knowledge::list_rules,
    knowledge::list_proposals,
    personal_context::read,
    personal_context::set,
    personal_context::delete,
    personal_context::propose_knowledge,
    personal_context::propose,
    personal_context::approve,
    personal_context::decline,
    feed::list,
    mutes::list,
    mutes::add,
    mutes::remove,
    seen_state::read,
    seen_state::mark,
    home::read,
    home::create,
    home::change,
    home::open,
    home::template,
    home::restore,
    home::hide,
    home::pins,
    space_layouts::read,
    space_layouts::change,
    space_layouts::template,
    space_layouts::restore,
    space_layouts::hide,
    view_choices::read,
    view_choices::change,
    exports::create,
    exports::by_scope,
    exports::by_id,
    exports::content,
    figures::read,
    figures::read_returned,
    figures::list_outcomes,
    figures::read_spend,
    files::latest,
    files::list,
    files::read,
    files::remove,
    files::report,
    files::restore,
    files::withdraw_report,
    files::compare,
    files::storage,
    files::tasks,
    files::delete::delete,
    files::trim::trim,
    files::trim::status,
    files::link,
    files::start,
    files::upload,
    files::content,
))]
struct WebApiDocument;

/// Returns the Web API routes under the API base, with the problem codes each answers.
pub fn openapi() -> Document {
    let mut document = WebApiDocument::openapi();
    describe_space_mark(&mut document);
    describe_comments(
        &mut document,
        comments::FILE_ROUTE,
        "file",
        "file",
        "The file's key or ID",
    );
    describe_comments(
        &mut document,
        comments::ENTRY_ROUTE,
        "entry",
        "key",
        "The Knowledge entry's key",
    );
    describe_comments(
        &mut document,
        comments::PROPOSAL_ROUTE,
        "proposal",
        "proposal",
        "The Knowledge proposal's ID",
    );
    if let Some(schema) = document
        .components
        .as_mut()
        .and_then(|c| c.schemas.get_mut("SeenState"))
        && let RefOr::T(Schema::OneOf(alternatives)) = schema
    {
        // Several reads can return the same empty object shape.
        let mut any = AnyOf::new();
        any.items = take(&mut alternatives.items);
        *schema = RefOr::T(Schema::AnyOf(any));
    }
    set_openapi_bearer_auth(&mut document);
    document
}

fn describe_space_mark(document: &mut Document) {
    if let Some(mut space) = document
        .paths
        .paths
        .get("/v1/namespaces/{namespace}/mark-seen")
        .cloned()
        && let Some(mark) = &mut space.post
    {
        mark.operation_id = Some("mark_space_seen".into());
        mark.parameters.get_or_insert_default().push(RefOr::T(
            ParameterBuilder::new()
                .name("space")
                .parameter_in(ParameterIn::Path)
                .required(Required::True)
                .schema(Some(Schema::from(Object::with_type(Type::String))))
                .build(),
        ));
        document.paths.paths.insert(
            "/v1/namespaces/{namespace}/spaces/{space}/mark-seen".into(),
            space,
        );
    }
}

fn describe_comments(
    document: &mut Document,
    route: &str,
    kind: &str,
    parameter: &str,
    description: &str,
) {
    for suffix in ["", "/{comment}", "/{comment}/text"] {
        let Some(mut item) = document
            .paths
            .paths
            .get(&format!("/v1{}{suffix}", comments::RESULT_ROUTE))
            .cloned()
        else {
            continue;
        };
        for operation in [
            &mut item.get,
            &mut item.post,
            &mut item.patch,
            &mut item.delete,
        ]
        .into_iter()
        .flatten()
        {
            describe_comment_operation(operation, kind, parameter, description);
        }
        document
            .paths
            .paths
            .insert(format!("/v1{route}{suffix}"), item);
    }
}

fn describe_comment_operation(
    operation: &mut Operation,
    kind: &str,
    name: &str,
    description: &str,
) {
    if let Some(id) = &mut operation.operation_id {
        *id = id.replace("_result_", &format!("_{kind}_"));
    }
    if let Some(parameters) = &mut operation.parameters {
        for parameter in parameters {
            if let RefOr::T(parameter) = parameter
                && parameter.name == "task"
            {
                parameter.name = name.to_owned();
                parameter.description = Some(description.to_owned());
            }
        }
    }
}
