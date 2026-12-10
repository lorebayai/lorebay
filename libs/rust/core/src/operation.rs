use std::collections::HashSet;
use std::fmt;
use std::result::Result;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result as InterfaceResult;
use futures_util::future::BoxFuture;
use http::{Extensions, HeaderMap};
use sea_orm::DatabaseTransaction;
use tokio::sync::Mutex;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::{
    AllowAll, Allowance, CallContext, CallOperation, CallTarget, CallerError, CallerPolicy,
    Entitlements, EventLog, EventWake, FileStorage, OperationWriteRecord, PendingFileDeletions,
    RecordRef, Refs, SpaceRole, StoreAsk, TenantError, TenantKind, WriteAsk, WriteOutcome,
    append_write_events, lock_tenant_for_write, require_live_tenant, space_of_target,
};

#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Caller {
    pub person_id: String,
    pub agent_name: Option<String>,
    pub tenant_id: String,
    pub tenant_kind: TenantKind,
}

impl Caller {
    pub fn person_id(&self) -> &str {
        &self.person_id
    }

    pub fn person(&self) -> Result<(), CallerError> {
        if self.agent_name.is_some() {
            Err(CallerError::PersonRequired)
        } else {
            Ok(())
        }
    }

    pub fn agent(&self) -> Result<&str, CallerError> {
        self.agent_name.as_deref().ok_or(CallerError::AgentRequired)
    }
}

pub trait CallerResolver: Send + Sync {
    fn resolve<'a>(
        &'a self,
        headers: &'a HeaderMap,
        extensions: &'a Extensions,
    ) -> BoxFuture<'a, InterfaceResult<Option<Caller>>>;
}

pub trait DatabaseTransactions: Send + Sync {
    fn begin_read(&self) -> BoxFuture<'_, InterfaceResult<DatabaseTransaction>>;

    fn end_read(&self, transaction: DatabaseTransaction) -> BoxFuture<'_, InterfaceResult<()>>;

    fn begin_write(&self) -> BoxFuture<'_, InterfaceResult<DatabaseTransaction>>;

    fn commit_write<'a>(
        &'a self,
        transaction: DatabaseTransaction,
        records: &'a [WriteRecord<'a>],
    ) -> BoxFuture<'a, InterfaceResult<()>>;

    fn abandon_write(&self, transaction: DatabaseTransaction)
    -> BoxFuture<'_, InterfaceResult<()>>;
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[non_exhaustive]
pub struct LibrarySettings {
    pub public_url: String,
    pub mcp_path: String,
    pub server_name: String,
    pub server_version: String,
    pub authorization_server: String,
    pub upload_size_limit: u64,
    pub upload_url_lifetime: Duration,
    pub download_url_lifetime: Duration,
    pub inline_content_types: Vec<String>,
    pub abandoned_agent_file_lifetime: Duration,
    pub orphaned_file_lifetime: Duration,
}

#[derive(Clone)]
pub struct LibraryState {
    settings: Arc<LibrarySettings>,
    caller: Arc<dyn CallerResolver>,
    caller_policy: Arc<dyn CallerPolicy>,
    database: Arc<dyn DatabaseTransactions>,
    entitlements: Arc<dyn Entitlements>,
    events: EventLog,
    pub(crate) storage: Arc<dyn FileStorage>,
    pub(crate) abandoned_cleanup: Arc<Mutex<()>>,
    pub(crate) orphaned_cleanup: Arc<Mutex<()>>,
}

impl LibraryState {
    pub fn new(settings: LibrarySettings, interfaces: LibraryInterfaces) -> InterfaceResult<Self> {
        anyhow::ensure!(
            settings.abandoned_agent_file_lifetime > settings.upload_url_lifetime
                && settings.orphaned_file_lifetime > settings.upload_url_lifetime,
            "File cleanup ages must exceed the upload URL lifetime"
        );
        Ok(Self {
            settings: Arc::new(settings),
            caller: interfaces.caller,
            caller_policy: interfaces.caller_policy,
            database: interfaces.database,
            entitlements: interfaces.entitlements,
            events: interfaces.events,
            storage: interfaces.storage,
            abandoned_cleanup: Arc::new(Mutex::new(())),
            orphaned_cleanup: Arc::new(Mutex::new(())),
        })
    }

    pub fn settings(&self) -> &LibrarySettings {
        &self.settings
    }

    pub async fn resolve_caller(
        &self,
        headers: &HeaderMap,
        extensions: &Extensions,
    ) -> InterfaceResult<Option<Caller>> {
        self.caller.resolve(headers, extensions).await
    }

    pub async fn run_write<T, E: From<anyhow::Error>>(
        &self,
        write: impl AsyncFnOnce(&mut Write<'_>) -> Result<T, E>,
    ) -> Result<T, E> {
        let transaction = self.database.begin_write().await?;
        let result = self
            .run_write_in_transaction(&transaction, async |context| {
                let value = write(context).await?;
                if context.operations != 1 {
                    return Err(
                        anyhow::anyhow!("A write must run exactly one library operation").into(),
                    );
                }
                Ok(value)
            })
            .await;
        let outcome = match result {
            Ok(outcome) => outcome,
            Err(error) => {
                if let Err(cause) = self.database.abandon_write(transaction).await {
                    tracing::error!(%cause, "could not abandon write");
                }
                return Err(error);
            }
        };
        self.finish_write(
            transaction,
            &outcome.records,
            Some(outcome.pending_deletions),
        )
        .await?;
        Ok(outcome.value)
    }

    /// Appends the records' events, commits the host's original transaction, then performs its pending byte deletions; a failed append abandons the transaction.
    pub async fn finish_write(
        &self,
        transaction: DatabaseTransaction,
        records: &[OperationWriteRecord],
        pending: Option<PendingFileDeletions>,
    ) -> InterfaceResult<()> {
        if let Err(error) = append_write_events(self, &transaction, records).await {
            if let Err(cause) = self.database.abandon_write(transaction).await {
                tracing::error!(%cause, "could not abandon write");
            }
            return Err(error);
        }
        let records: Vec<_> = records
            .iter()
            .map(OperationWriteRecord::as_record)
            .collect();
        self.database.commit_write(transaction, &records).await?;
        if let Some(pending) = pending {
            for location in pending.locations {
                if let Err(cause) = self.storage.delete(&location).await {
                    tracing::warn!(%cause, %location, "could not delete stored file");
                }
            }
        }
        Ok(())
    }

    /// The product owns commit/rollback and must roll back on error.
    /// Call once per transaction; later operations target only tenants or spaces created here.
    pub async fn run_write_in_transaction<T, E: From<anyhow::Error>>(
        &self,
        transaction: &DatabaseTransaction,
        write: impl AsyncFnOnce(&mut Write<'_>) -> Result<T, E>,
    ) -> Result<WriteOutcome<T>, E> {
        let mut context = Write {
            state: self,
            transaction,
            operations: 0,
            created_spaces: HashSet::new(),
            created_tenants: HashSet::new(),
            progress: WriteProgress::Empty,
            caller: None,
            caller_policy_asked: None,
            records: Vec::new(),
            delete: Vec::new(),
        };
        let value = write(&mut context).await?;
        if !matches!(context.progress, WriteProgress::Completed) {
            return Err(anyhow::anyhow!("A write must complete every library operation").into());
        }
        Ok(WriteOutcome {
            value,
            records: context.records,
            pending_deletions: PendingFileDeletions {
                locations: context.delete,
            },
        })
    }

    /// Asks the caller policy inside the read's transaction before the read's first statement.
    /// `operation` is a read's catalog name, or the write a preparing read belongs to.
    pub(crate) async fn run_read<T, E: From<anyhow::Error> + From<CallerError>>(
        &self,
        caller: &Caller,
        operation: impl Into<CallOperation>,
        target: CallTarget<'_>,
        read: impl AsyncFnOnce(OperationHandle<'_>) -> Result<T, E>,
    ) -> Result<T, E> {
        let call = CallContext {
            caller,
            operation: operation.into(),
            target,
        };
        self.run_server_read(async |handle| {
            self.allow_call(handle.transaction(), &call).await??;
            read(handle).await
        })
        .await
    }

    /// A read with no caller, such as a signed address's check or a cleanup batch.
    pub(crate) async fn run_server_read<T, E: From<anyhow::Error>>(
        &self,
        read: impl AsyncFnOnce(OperationHandle<'_>) -> Result<T, E>,
    ) -> Result<T, E> {
        let transaction = self.database.begin_read().await?;
        let result = read(OperationHandle::Read(&transaction)).await;
        match self.database.end_read(transaction).await {
            Err(cause) if result.is_ok() => Err(cause.into()),
            Err(cause) => {
                tracing::error!(%cause, "could not end read");
                result
            }
            Ok(()) => result,
        }
    }

    async fn allow_call(
        &self,
        transaction: &DatabaseTransaction,
        call: &CallContext<'_>,
    ) -> InterfaceResult<Result<(), CallerError>> {
        Ok(allowed(self.caller_policy.allow(transaction, call).await?))
    }

    async fn allow_write(
        &self,
        transaction: &DatabaseTransaction,
        caller: &Caller,
        operation: WriteOperation,
        target: CallTarget<'_>,
    ) -> InterfaceResult<Result<(), CallerError>> {
        if !self
            .entitlements
            .capabilities()
            .operations
            .contains(&operation)
        {
            return Ok(Ok(()));
        }
        let space = space_of_target(transaction, caller, target).await?;
        let ask = WriteAsk {
            operation,
            caller,
            space_id: space.as_ref().map(|space| space.id.as_str()),
        };
        Ok(allowed(self.entitlements.allow(transaction, &ask).await?))
    }

    /// The event log, for a server layer's own events in a write it commits through `finish_write`.
    pub fn events(&self) -> &EventLog {
        &self.events
    }
}

impl fmt::Debug for LibraryState {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LibraryState")
            .finish_non_exhaustive()
    }
}

#[derive(TypedBuilder)]
#[non_exhaustive]
pub struct LibraryInterfaces {
    pub caller: Arc<dyn CallerResolver>,
    #[builder(default = Arc::new(AllowAll))]
    pub caller_policy: Arc<dyn CallerPolicy>,
    pub database: Arc<dyn DatabaseTransactions>,
    #[builder(default = Arc::new(AllowAll))]
    pub entitlements: Arc<dyn Entitlements>,
    #[builder(default = EventLog::new(Vec::new(), EventWake::default()))]
    pub events: EventLog,
    pub storage: Arc<dyn FileStorage>,
}

#[derive(Clone, Copy)]
pub(crate) enum OperationAccess<'a> {
    Read(OperationHandle<'a>),
    Write(&'a Write<'a>),
}

impl<'a> OperationAccess<'a> {
    pub(crate) fn handle(self) -> OperationHandle<'a> {
        match self {
            Self::Read(handle) => handle,
            Self::Write(write) => write.handle(),
        }
    }

    pub(crate) fn is_later_write(self) -> bool {
        matches!(self, Self::Write(write) if write.operations > 1)
    }

    pub(crate) fn check_space(self, space_id: &str) -> InterfaceResult<()> {
        if let Self::Write(write) = self {
            write.check_space(space_id)?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug)]
pub enum OperationHandle<'a> {
    Read(&'a DatabaseTransaction),
    Write(&'a DatabaseTransaction),
}

impl<'a> OperationHandle<'a> {
    pub(crate) async fn check_live_tenant(self, tenant: &str) -> Result<(), TenantError> {
        match self {
            Self::Read(transaction) => require_live_tenant(transaction, tenant).await,
            Self::Write(transaction) => lock_tenant_for_write(transaction, tenant).await,
        }
    }

    pub fn transaction(self) -> &'a DatabaseTransaction {
        match self {
            Self::Read(transaction) | Self::Write(transaction) => transaction,
        }
    }
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Membership {
    pub space_id: String,
    /// When the person joined the space, in milliseconds since the epoch.
    pub joined_at: i64,
    pub role: SpaceRole,
}

#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct MembershipPosition<'a> {
    pub joined_at: i64,
    pub space_id: &'a str,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct MembershipPage<'a> {
    pub person_id: &'a str,
    pub tenant_id: &'a str,
    /// Memberships after this one, ordered by `joined_at` then `space_id`.
    pub after: Option<MembershipPosition<'a>>,
    pub limit: u64,
}

pub struct Write<'a> {
    state: &'a LibraryState,
    transaction: &'a DatabaseTransaction,
    operations: usize,
    created_spaces: HashSet<String>,
    created_tenants: HashSet<String>,
    progress: WriteProgress,
    records: Vec<OperationWriteRecord>,
    caller: Option<Caller>,
    caller_policy_asked: Option<AskedCall>,
    pub(crate) delete: Vec<String>,
}

impl Write<'_> {
    pub fn transaction(&self) -> &DatabaseTransaction {
        self.transaction
    }

    /// Asks the caller policy alone, with no call target, before a server-layer write takes its own locks; the next `begin_operation` for the same caller and operation, with no target, then asks only Entitlements.
    pub async fn ask_caller_policy(
        &mut self,
        caller: &Caller,
        operation: WriteOperation,
    ) -> InterfaceResult<Result<(), CallerError>> {
        anyhow::ensure!(
            self.operations == 0 && self.caller_policy_asked.is_none(),
            "The caller policy must run once before any operation of the write begins"
        );
        let call = CallContext {
            caller,
            operation: CallOperation::Write(operation),
            target: CallTarget::None,
        };
        if let Err(refused) = self.state.allow_call(self.transaction, &call).await? {
            return Ok(Err(refused));
        }
        self.caller_policy_asked = Some(AskedCall {
            caller: caller.clone(),
            operation,
        });
        Ok(Ok(()))
    }

    /// Asks the caller policy unless `ask_caller_policy` already asked for this call, then asks Entitlements, given the target's space ID, for the operations it rules on, before the write's first lock.
    pub async fn begin_operation(
        &mut self,
        caller: &Caller,
        operation: WriteOperation,
        target: CallTarget<'_>,
    ) -> InterfaceResult<Result<(), CallerError>> {
        let asked = self.caller_policy_asked.take();
        self.begin(Some(caller))?;
        let matches_asked = target == CallTarget::None
            && asked.is_some_and(|asked| asked.caller == *caller && asked.operation == operation);
        if !matches_asked {
            let call = CallContext {
                caller,
                operation: CallOperation::Write(operation),
                target,
            };
            if let Err(refused) = self.state.allow_call(self.transaction, &call).await? {
                return Ok(Err(refused));
            }
        }
        self.state
            .allow_write(self.transaction, caller, operation, target)
            .await
    }

    /// Begins a write no caller makes, such as the users file's or a cleanup's; it asks nothing.
    pub(crate) fn begin_server_operation(&mut self) -> InterfaceResult<()> {
        self.begin(None)
    }

    fn begin(&mut self, caller: Option<&Caller>) -> InterfaceResult<()> {
        self.caller_policy_asked = None;
        let can_begin = !matches!(self.progress, WriteProgress::Pending);
        self.progress = WriteProgress::Pending;
        anyhow::ensure!(can_begin, "A write cannot start another library operation");
        self.operations += 1;
        self.caller = caller.cloned();
        Ok(())
    }

    pub fn record(&mut self, operation: WriteOperation, tenant: &str, refs: Vec<Refs>) {
        self.record_scoped(operation, WriteScope::Tenant(tenant.to_owned()), refs);
    }

    pub(crate) fn record_system(&mut self, operation: WriteOperation, refs: Vec<Refs>) {
        self.record_scoped(operation, WriteScope::SystemCleanup, refs);
    }

    fn record_scoped(&mut self, operation: WriteOperation, scope: WriteScope, refs: Vec<Refs>) {
        let space_id = refs
            .first()
            .and_then(|refs| refs.space_id)
            .filter(|id| refs.iter().all(|refs| refs.space_id == Some(*id)))
            .map(|id| id.to_string());
        if let (WriteOperation::CreateSpace, Some(id)) = (operation, space_id.as_ref()) {
            self.created_spaces.insert(id.clone());
        }
        self.records.push(OperationWriteRecord {
            operation,
            caller: self.caller.clone(),
            scope,
            space_id,
            refs,
        });
        self.progress = WriteProgress::Completed;
    }

    pub(crate) async fn check_store(
        &self,
        caller: &Caller,
        store_id: Uuid,
        size: u64,
    ) -> InterfaceResult<Result<(), CallerError>> {
        Ok(allowed(
            self.state
                .entitlements
                .check_store(
                    self.transaction,
                    &StoreAsk {
                        store_id,
                        size,
                        caller,
                    },
                )
                .await?,
        ))
    }

    pub(crate) async fn settle_store(
        &self,
        store_id: Uuid,
        size: Option<u64>,
    ) -> InterfaceResult<()> {
        self.state
            .entitlements
            .settle_store(self.transaction, store_id, size)
            .await
    }

    pub(crate) fn access(&self) -> OperationAccess<'_> {
        OperationAccess::Write(self)
    }

    pub(crate) fn require_first_operation(&self) -> InterfaceResult<()> {
        anyhow::ensure!(
            self.operations == 1,
            "This operation must be the first library operation in the transaction"
        );
        Ok(())
    }

    pub(crate) fn created_tenant(&mut self, tenant_id: &str) {
        self.created_tenants.insert(tenant_id.to_owned());
    }

    pub(crate) fn check_tenant(&self, tenant_id: &str) -> InterfaceResult<()> {
        anyhow::ensure!(
            self.operations <= 1 || self.created_tenants.contains(tenant_id),
            "A later library operation must target a tenant created by this transaction"
        );
        Ok(())
    }

    pub(crate) fn handle(&self) -> OperationHandle<'_> {
        OperationHandle::Write(self.transaction)
    }

    pub(crate) fn finish_without_record(&mut self) {
        self.progress = WriteProgress::Completed;
    }

    pub(crate) fn state(&self) -> &LibraryState {
        self.state
    }

    fn check_space(&self, space_id: &str) -> InterfaceResult<()> {
        anyhow::ensure!(
            self.operations <= 1
                || self.created_spaces.contains(space_id)
                || self
                    .caller
                    .as_ref()
                    .is_some_and(|caller| self.created_tenants.contains(&caller.tenant_id)),
            "A later library operation must target a space created by this transaction or a tenant created by it"
        );
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WriteOperation {
    AddCheckpoint,
    AddMember,
    AddPerson,
    ApprovePersonRequest,
    ChangeKnowledgeEntry,
    ChangeMember,
    ChangePerson,
    ChangeProfile,
    ChangeSpace,
    ChangeTask,
    ChangeTenant,
    ClaimTask,
    CompleteAgentFile,
    CreateAccount,
    CreateCliSignIn,
    CreateKnowledgeEntry,
    CreateSession,
    CreateSpace,
    CreateTask,
    CreateTenant,
    DeleteAccount,
    DeleteAgentFile,
    DeleteCheckpoint,
    DeleteExpiredAuthorizationCodes,
    DeleteExpiredDeviceSignInRequests,
    DeleteExpiredSignIns,
    DeleteKnowledgeEntry,
    DeleteReplacedRefreshTokens,
    DeleteTask,
    DeleteTenant,
    DeleteUnusedClients,
    EndAbandonedStores,
    RefuseAgentFile,
    RegisterAgentFile,
    RejectPersonRequest,
    ReleaseTask,
    RemoveAbandonedAgentFiles,
    RemoveMember,
    RemoveOrphanedFiles,
    RemovePerson,
    RevisePersonRequest,
    RollBackKnowledgeEntry,
    StartTask,
    SubmitPersonRequest,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum WriteScope {
    Account(String),
    Server,
    SystemCleanup,
    Tenant(String),
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct WriteRecord<'a> {
    pub operation: WriteOperation,
    pub caller: Option<&'a Caller>,
    pub scope: &'a WriteScope,
    pub space_id: Option<String>,
    pub refs: &'a [Refs],
}

#[derive(Eq, PartialEq)]
struct AskedCall {
    caller: Caller,
    operation: WriteOperation,
}

enum WriteProgress {
    Completed,
    Empty,
    Pending,
}

fn allowed(allowance: Allowance) -> Result<(), CallerError> {
    match allowance {
        Allowance::Allowed => Ok(()),
        Allowance::Refused(refusal) => Err(CallerError::Refused(refusal)),
    }
}

pub(crate) fn object_refs(kind: &str, id: Uuid, space_id: Option<Uuid>) -> Refs {
    Refs::builder()
        .space_id(space_id)
        .record(Some(object_ref(kind, id)))
        .build()
}

pub(crate) fn object_ref(kind: &str, id: Uuid) -> RecordRef {
    RecordRef::builder().kind(kind).id(id).build()
}
