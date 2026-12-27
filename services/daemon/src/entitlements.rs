use anyhow::Result;
use chrono::{DateTime, Utc};
use futures_util::future::BoxFuture;
use lorebay_auth::org_person_account;
use lorebay_core::StorageOrigin;
use lorebay_core::{
    Allowance, Entitlements, EntitlementsCapabilities, FreedBytes, Limit, LimitSubject, OrgRole,
    Preview, Refusal, RefusalKind, RoleChange, StoreAsk, Unlimited, WriteAsk, WriteOperation,
    WriteSubject, person_by_id,
};
use lorebay_messages::{Value, message};
use lorebay_server::ServerAdmin;
use sea_orm::{ConnectionTrait, DatabaseExecutor, DatabaseTransaction};
use uuid::Uuid;

use crate::messages;
use crate::repository::users_file_account::UsersFileAccountRepository;

/// `Unlimited`, which also keeps a configured Server admin in the org and in the role.
pub(crate) struct DaemonEntitlements {
    pub(crate) server_admins: Vec<ServerAdmin>,
    pub(crate) unlimited: Unlimited,
}

impl DaemonEntitlements {
    async fn configured_admin_refusal<C: ConnectionTrait>(
        &self,
        connection: &C,
        ask: &WriteAsk<'_>,
    ) -> Result<Option<Refusal>> {
        // A server that isn't set up names no Server admin.
        if self.server_admins.is_empty() {
            return Ok(None);
        }
        let nested;
        let ask = if let (
            WriteOperation::AskApproval,
            Some(WriteSubject::ControlOperation { operation, subject }),
        ) = (ask.operation, ask.subject)
        {
            nested = WriteAsk {
                operation,
                caller: ask.caller,
                space_id: ask.space_id,
                subject: subject.copied(),
            };
            &nested
        } else {
            ask
        };
        let Some(account_id) = ended_account(connection, ask).await? else {
            return Ok(None);
        };
        // By account, so a changed username keeps the protection.
        let names: Vec<_> = self
            .server_admins
            .iter()
            .map(|admin| admin.username.as_str())
            .collect();
        let accounts = UsersFileAccountRepository::builder()
            .connection(connection)
            .build()
            .account_ids_by_names(&names)
            .await?;
        Ok(self
            .server_admins
            .iter()
            .find(|admin| accounts.get(&admin.username) == Some(&account_id))
            .map(|admin| refusal(&admin.name, ask.operation)))
    }
}

/// The account the write would delete, remove from the org or take the admin role from.
async fn ended_account<C: ConnectionTrait>(
    connection: &C,
    ask: &WriteAsk<'_>,
) -> Result<Option<Uuid>> {
    let person_id = match ask.subject {
        Some(WriteSubject::Account(id)) if ask.operation == WriteOperation::DeleteAccount => {
            return Ok(Some(id));
        }
        Some(WriteSubject::Person(id)) if ask.operation == WriteOperation::RemovePerson => id,
        Some(WriteSubject::PersonChange {
            person_id,
            role:
                RoleChange::Changed {
                    before: OrgRole::Admin,
                    ..
                },
        }) if ask.operation == WriteOperation::ChangePerson => person_id,
        Some(
            WriteSubject::Account(_)
            | WriteSubject::AddPerson(_)
            | WriteSubject::ControlOperation { .. }
            | WriteSubject::Person(_)
            | WriteSubject::PersonChange { .. }
            | WriteSubject::SpaceRoleCap { .. }
            | WriteSubject::SpaceVisibility(_)
            | WriteSubject::Tenant(_),
        )
        | None => return Ok(None),
    };
    // An ID that isn't one names nobody, and Core answers for it.
    let (Some(caller), Ok(person_id)) = (ask.caller, Uuid::parse_str(person_id)) else {
        return Ok(None);
    };
    let tenant_id = Uuid::parse_str(&caller.tenant_id)?;
    org_person_account(connection, tenant_id, person_id).await
}

fn refusal(name: &str, operation: WriteOperation) -> Refusal {
    let name = Value::Text(name.to_owned());
    let sentence = if operation == WriteOperation::DeleteAccount {
        message!(
            messages,
            "server-configured-admin-delete-account",
            name = name
        )
    } else {
        message!(messages, "server-configured-admin", name = name)
    };
    Refusal::builder()
        .kind(RefusalKind::Conflict)
        .code("server.configured_admin")
        .sentence(sentence)
        .build()
}

impl Entitlements for DaemonEntitlements {
    fn allow<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        ask: &'a WriteAsk<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        Box::pin(async move {
            match self.configured_admin_refusal(transaction, ask).await? {
                Some(refusal) => Ok(Allowance::Refused(refusal)),
                None => self.unlimited.allow(transaction, ask).await,
            }
        })
    }

    fn audit_enabled<'a>(
        &'a self,
        connection: &'a DatabaseExecutor<'a>,
        tenant_id: Uuid,
        at: DateTime<Utc>,
    ) -> BoxFuture<'a, Result<bool>> {
        self.unlimited.audit_enabled(connection, tenant_id, at)
    }

    fn capabilities(&self) -> EntitlementsCapabilities {
        EntitlementsCapabilities {
            operations: &[
                WriteOperation::AskApproval,
                WriteOperation::ChangePerson,
                WriteOperation::CreateSpace,
                WriteOperation::DeleteAccount,
                WriteOperation::RemovePerson,
                WriteOperation::RestoreSpace,
            ],
            ..self.unlimited.capabilities()
        }
    }

    fn limits<'a>(
        &'a self,
        connection: &'a DatabaseExecutor<'a>,
        subject: LimitSubject<'a>,
    ) -> BoxFuture<'a, Result<Vec<Limit>>> {
        self.unlimited.limits(connection, subject)
    }

    fn preview<'a>(
        &'a self,
        connection: &'a DatabaseExecutor<'a>,
        ask: &'a WriteAsk<'a>,
    ) -> BoxFuture<'a, Result<Preview>> {
        Box::pin(async move {
            let mut preview = self.unlimited.preview(connection, ask).await?;
            preview.refusal = self
                .configured_admin_refusal(connection, ask)
                .await?
                .or(preview.refusal);
            let person = match ask.subject {
                Some(WriteSubject::Person(id)) => Some(id),
                Some(
                    WriteSubject::Account(_)
                    | WriteSubject::AddPerson(_)
                    | WriteSubject::ControlOperation { .. }
                    | WriteSubject::PersonChange { .. }
                    | WriteSubject::SpaceRoleCap { .. }
                    | WriteSubject::SpaceVisibility(_)
                    | WriteSubject::Tenant(_),
                )
                | None => None,
            };
            if let (WriteOperation::RemovePerson, Some(id), Some(caller)) =
                (ask.operation, person, ask.caller)
            {
                let connection = match connection {
                    DatabaseExecutor::Connection(connection) => {
                        DatabaseExecutor::Connection(connection)
                    }
                    DatabaseExecutor::Transaction(transaction) => {
                        DatabaseExecutor::Transaction(transaction)
                    }
                    DatabaseExecutor::OwnedTransaction(transaction) => {
                        DatabaseExecutor::Transaction(transaction)
                    }
                };
                if let Some(person) = person_by_id(connection, &caller.tenant_id, id).await?
                    && person.removed_at.is_none()
                {
                    let line = message!(
                        messages,
                        "server-account-stops-preview",
                        name = Value::Text(person.name),
                        username = Value::Text(person.username)
                    );
                    preview.lines.push(line);
                }
            }
            Ok(preview)
        })
    }

    fn check_store<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        store: &'a StoreAsk<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        self.unlimited.check_store(transaction, store)
    }

    fn settle_store<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        store_id: Uuid,
        size: Option<u64>,
        origin: StorageOrigin,
    ) -> BoxFuture<'a, Result<()>> {
        self.unlimited
            .settle_store(transaction, store_id, size, origin)
    }

    fn free_bytes<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        freed: &'a [FreedBytes],
        origin: StorageOrigin,
    ) -> BoxFuture<'a, Result<()>> {
        self.unlimited.free_bytes(transaction, freed, origin)
    }
}
