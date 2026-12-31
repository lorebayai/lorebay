use std::slice::from_ref;

use lorebay_messages::Locale;
use typed_builder::TypedBuilder;

use super::connect_tool::{last_named_tool, name_connect_tool};
use super::join_prompt_connect::{self, ConnectGoal, ConnectMessage, SpaceOrder, SpacePrompt};
use crate::domain::stored::require_stored_id;
use crate::repository::{MemberRepository, SpaceRepository};
use crate::{
    ActorChannel, AgentMembershipError, CallTarget, Caller, ConnectStep, JOIN_PROMPT_TOOLS,
    JoinPromptRequest, LibraryState, NamespaceIdentity, PersonWordPlace, ServerWordsInput,
    SpaceAccessError, ToolNaming,
};

/// What connects a person's tool where no space is named, with no join code.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AccountJoinPrompt {
    pub namespace: NamespaceIdentity,
    pub mcp_address: String,
    /// Asks a connected tool to make a space; absent where the person may not make one.
    pub prompt: Option<String>,
    /// The same for Claude Code, Codex and Antigravity, from before they are connected.
    pub connect_message: Option<String>,
    pub connect_step: Option<String>,
    #[builder(default = None)]
    pub connect_note: Option<String>,
    pub connected_tool: Option<String>,
    /// The tool the person last named here.
    pub last_named_tool: Option<String>,
    pub in_space: bool,
}

/// `live_tools` reads the caller's, most recently used first, and is awaited after the caller checks.
pub async fn get_account_join_prompt(
    state: &LibraryState,
    caller: &Caller,
    request: JoinPromptRequest<'_>,
    live_tools: impl Future<Output = anyhow::Result<Vec<String>>>,
) -> Result<AccountJoinPrompt, AgentMembershipError> {
    caller.person()?;
    let (namespace, may_create, in_space, mut last_named_tool) = read_person(state, caller).await?;
    if request
        .tool
        .is_some_and(|tool| !JOIN_PROMPT_TOOLS.contains(&tool))
    {
        return Err(AgentMembershipError::InvalidTool);
    }
    let live_tools = live_tools.await?;
    let address = state.settings().mcp_address(&namespace.slug, &namespace.id);
    let shown = request
        .tool
        .or_else(|| live_tools.first().map(String::as_str))
        .or(last_named_tool.as_deref())
        .filter(|tool| JOIN_PROMPT_TOOLS.contains(tool));
    let live = shown.is_some_and(|tool| live_tools.iter().any(|live| live == tool));
    let (prompt, connect_message) = if may_create {
        space_words(
            state,
            &namespace,
            &address,
            shown,
            (in_space, request.locale),
        )
    } else {
        (None, None)
    };
    let (connect_step, connect_note) = shown
        .filter(|_| !live || request.connect_step == ConnectStep::Always)
        .map(|tool| {
            join_prompt_connect::connect_step(
                state,
                tool,
                &namespace.slug,
                &address,
                request.locale,
            )
        })
        .map_or((None, None), |(step, note)| (Some(step), note));
    let connected_tool = match request.tool {
        Some(tool) => live.then(|| tool.to_owned()),
        None => live_tools.first().cloned(),
    };
    if let (Some(named), ToolNaming::Keep) = (request.tool, request.naming) {
        name_connect_tool(state, caller, named).await?;
        last_named_tool = Some(named.into());
    }
    Ok(AccountJoinPrompt {
        namespace,
        mcp_address: address,
        prompt,
        connect_message,
        connect_step,
        connect_note: connect_note.filter(|_| caller.channel == Some(ActorChannel::Web)),
        connected_tool,
        last_named_tool,
        in_space,
    })
}

/// The prompt that asks for a space and, for `tool`, the message that does.
fn space_words(
    state: &LibraryState,
    namespace: &NamespaceIdentity,
    address: &str,
    tool: Option<&str>,
    (in_space, locale): (bool, Locale),
) -> (Option<String>, Option<String>) {
    let order = if in_space {
        SpaceOrder::Additional
    } else {
        SpaceOrder::First
    };
    let prompt = join_prompt_connect::create_space_prompt(
        state,
        &SpacePrompt {
            namespace_id: &namespace.id,
            namespace_slug: &namespace.slug,
            address,
            order,
        },
    );
    let input = ServerWordsInput::builder()
        .namespace(namespace.slug.clone())
        .namespace_id(namespace.id.clone())
        .mcp_address(address)
        .in_space(in_space)
        .sponsor_can_create_spaces(true)
        .build();
    let host_prompt = state.settings().server_words.entry_message_words(
        PersonWordPlace::AccountJoinPrompt,
        &input,
        &state.settings().released,
    );
    let english = match host_prompt.as_ref() {
        Some(Some(message)) => Some(message.english()).filter(|text| !text.is_empty()),
        Some(None) => return (None, None),
        None => None,
    };
    let goal = match english.as_deref() {
        Some(prompt) => ConnectGoal::AccountJoin { prompt },
        None if host_prompt.is_some() => return (None, None),
        None => ConnectGoal::CreateSpace(order),
    };
    let message = tool.and_then(|tool| {
        join_prompt_connect::connect_message(
            state,
            tool,
            &ConnectMessage {
                goal,
                namespace_id: &namespace.id,
                namespace_slug: &namespace.slug,
                address,
            },
        )
    });
    let prompt = host_prompt
        .map_or(Some(prompt), |host| {
            host.and_then(|host| host.render(&locale))
        })
        .filter(|words| !words.is_empty());
    (prompt, message)
}

/// The namespace, whether the person may create a space there, whether they are in one, and the
/// tool they last named.
async fn read_person(
    state: &LibraryState,
    caller: &Caller,
) -> Result<(NamespaceIdentity, bool, bool, Option<String>), AgentMembershipError> {
    state
        .run_read(
            caller,
            "get_account_join_prompt",
            CallTarget::None,
            async |handle| {
                let transaction = handle.transaction();
                let tenant = crate::tenants_by_id(transaction, from_ref(&caller.tenant_id))
                    .await
                    .map_err(SpaceAccessError::from)?
                    .remove(&caller.tenant_id)
                    .ok_or(AgentMembershipError::NotFound)?;
                let spaces = MemberRepository::builder()
                    .connection(transaction)
                    .build()
                    .space_ids_of_person(
                        require_stored_id(&caller.tenant_id)?,
                        require_stored_id(caller.person_id())?,
                    )
                    .await?;
                let live = SpaceRepository::builder()
                    .connection(transaction)
                    .build()
                    .live_by_ids(spaces.iter().map(ToString::to_string).collect())
                    .await?;
                let may_create = state.sponsor_can_create_spaces(transaction, caller).await?;
                let namespace = NamespaceIdentity::new(caller.tenant_kind, tenant);
                let last_named = last_named_tool(transaction, caller).await?;
                Ok((namespace, may_create, !live.is_empty(), last_named))
            },
        )
        .await
}
