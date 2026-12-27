//! A password set signed out, on the authority of a setup link that names the account.

use chrono::{DateTime, Utc};
use lorebay_core::WriteOperation;
use lorebay_types::Secret;
use sea_orm::{ConnectionTrait, DatabaseTransaction};
use serde_json::{Map, json};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::account::account_scoped_record;
use super::password_change::{
    PasswordChangeError, ended_counts_of, password_refusal, session_refusal,
};
use super::session::{
    SessionCreated, SessionError, SessionStart, SignInLanguages, write_session_and_device,
};
use super::write::{PreparedWrite, finish_write};
use crate::account_store::EndedCounts;
use crate::database_accounts::{PasswordSet, PreparedPassword, prepare_password, set_password_in};
use crate::entity::setup_link;
use crate::hosted::DeviceHeaders;

use crate::inbound::sessions::{SessionEndDetail, SessionEndInput};
use crate::inbound::{AccountInbound, SessionsEnd};
use crate::repository::account::AccountRepository;
use crate::repository::account_password::AccountPasswordRepository;
use crate::repository::setup_link::{CODE_LABEL, SetupLinkRepository};
use crate::{AccountChangeError, AccountEvent, AccountEventKind, AuthState, append_account_event};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PasswordSetup<'a> {
    pub code: Secret<String>,
    pub password: Secret<String>,
    pub device: DeviceHeaders<'a>,
    #[builder(default)]
    pub languages: SignInLanguages,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PasswordSetUp {
    pub ended: EndedCounts,
    pub session: SessionCreated,
}

/// Sets the password of the account the link names, ends its sign-ins and signs this browser in.
/// The link works once, so a repeat answers that it ended.
pub(crate) async fn set_up_password(
    state: &AuthState,
    input: PasswordSetup<'_>,
) -> Result<PasswordSetUp, PasswordChangeError> {
    let code_hash = state
        .identity
        .hash_key
        .keyed_hash(CODE_LABEL, input.code.expose());
    // A dead code is refused before the cost of hashing.
    let link = links(state.database.connection())
        .by_code_hash(&code_hash)
        .await?;
    let account_id = live_account(state, link.as_ref())?;
    let prepared = prepare_password(state, Some(account_id), input.password.clone())
        .await
        .map_err(password_refusal)?;
    let transaction = state.database.begin_write().await?;
    let link = (account_id, code_hash.as_str());
    let result = set_in_write(
        state,
        &transaction,
        link,
        &prepared,
        (&input.device, &input.languages),
    )
    .await;
    finish_write(&state.library, transaction, result, "password setup").await
}

/// Ends every browser session, CLI sign-in and approved device request; agents keep theirs.
pub(super) async fn end_every_sign_in(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    account_id: Uuid,
) -> Result<SessionEndDetail, SessionError> {
    let end = SessionEndInput {
        account_id,
        except: None,
        reason: SessionsEnd::SetupLinkReset,
        call: None,
        cutoff: None,
    };
    Ok(AccountInbound::new(state.clone())
        .prepare_session_end(transaction, end)
        .await?
        .value)
}

/// Removes the password and ends every sign-in, as giving a link for the account does.
pub(crate) async fn reset_sign_in(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    account_id: Uuid,
) -> anyhow::Result<()> {
    super::account_link::end_password_links_in(transaction, account_id).await?;
    AccountPasswordRepository::builder()
        .connection(transaction)
        .build()
        .delete_by_account(account_id)
        .await?;
    end_every_sign_in(state, transaction, account_id).await?;
    Ok(())
}

fn links<C: ConnectionTrait>(connection: &C) -> SetupLinkRepository<'_, C> {
    SetupLinkRepository::builder()
        .connection(connection)
        .build()
}

/// The account a live link names.
fn live_account(
    state: &AuthState,
    link: Option<&setup_link::Model>,
) -> Result<Uuid, PasswordChangeError> {
    let (link, account_id) = link
        .and_then(|link| Some((link, link.account_id?)))
        .ok_or(PasswordChangeError::NotFound)?;
    if link.used_at.is_some() || link.expires_at <= DateTime::<Utc>::from(state.clock.now()) {
        return Err(PasswordChangeError::LinkEnded);
    }
    Ok(account_id)
}

async fn set_in_write(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    (account_id, code_hash): (Uuid, &str),
    prepared: &PreparedPassword,
    (device, languages): (&DeviceHeaders<'_>, &SignInLanguages),
) -> Result<PreparedWrite<PasswordSetUp>, PasswordChangeError> {
    // The account is locked before its link, as giving a new link locks them.
    AccountRepository::builder()
        .connection(transaction)
        .build()
        .lock_for_no_key_update(account_id)
        .await?
        .ok_or(PasswordChangeError::NotFound)?;
    // A link ended meanwhile is refused as ended, before a Host's rule can say more. The read
    // takes no lock: the Host's rule may lock the tenant, which comes before the link.
    let link = links(transaction).by_code_hash(code_hash).await?;
    live_account(state, link.as_ref())?;
    state
        .library
        .allow_account_write(transaction, account_id, WriteOperation::ChangePassword)
        .await??;
    let link = links(transaction).lock_by_code_hash(code_hash).await?;
    live_account(state, link.as_ref())?;
    if set_password_in(transaction, account_id, prepared).await? == PasswordSet::Unchanged {
        return Err(PasswordChangeError::Store(
            AccountChangeError::PasswordUnchanged,
        ));
    }
    let now = DateTime::<Utc>::from(state.clock.now()).fixed_offset();
    links(transaction).end_for_account(account_id, now).await?;
    // The new session is made after the ending, which would catch it.
    let ended = end_every_sign_in(state, transaction, account_id)
        .await
        .map_err(session_refusal)?;
    let session = write_session_and_device(
        state,
        transaction,
        account_id,
        device,
        SessionStart::builder().languages(languages.clone()).build(),
    )
    .await
    .map_err(session_refusal)?;
    append_password_changed(state, transaction, account_id, &ended).await?;
    Ok(set_up(account_id, ended_counts_of(&ended), session))
}

async fn append_password_changed(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    account_id: Uuid,
    ended: &SessionEndDetail,
) -> Result<(), PasswordChangeError> {
    let mut metadata = Map::new();
    metadata.insert("via".into(), json!("setup_link"));
    metadata.insert("ended".into(), json!(ended.ended_kinds()));
    let event = AccountEvent::builder()
        .account_id(account_id)
        .operation("ChangePassword")
        .kind(AccountEventKind::PasswordChanged)
        .metadata(metadata)
        .occurred_at(DateTime::<Utc>::from(state.clock.now()))
        .build();
    append_account_event(&state.library, transaction, event).await?;
    Ok(())
}

fn set_up(
    account_id: Uuid,
    ended: EndedCounts,
    session: SessionCreated,
) -> PreparedWrite<PasswordSetUp> {
    let records = vec![
        account_scoped_record(
            WriteOperation::ChangePassword,
            account_id,
            "account",
            account_id,
        ),
        account_scoped_record(
            WriteOperation::CreateSession,
            account_id,
            "session",
            session.session_id,
        ),
    ];
    let set_up = PasswordSetUp::builder()
        .ended(ended)
        .session(session)
        .build();
    PreparedWrite::records(set_up, records)
}
