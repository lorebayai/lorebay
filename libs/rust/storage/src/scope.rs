use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use lorebay_types::Clock;
use sea_orm::prelude::{DateTimeUtc, DateTimeWithTimeZone};
use sea_orm::sea_query::{Expr, ExprTrait, OnConflict};
use sea_orm::{
    ColumnTrait, Condition, ConnectionTrait, DatabaseConnection, DbBackend, EntityTrait,
    IsolationLevel, QueryFilter, QuerySelect, Set, SqliteTransactionMode, TransactionOptions,
    TransactionTrait,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::scope_keys::{self, Column, Entity};
use crate::erasure::{key_tombstones, refuse_tombstones};
use crate::keys::{KEY_LEN, framed, key_call, random_key, storage_error, unwrap_bytes, wrap_bytes};
use crate::{KeyMaterial, KeyProvider, KeyProviderError, RootCache, StorageError, WrappedKey};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum ObjectKind {
    Exports,
    Photos,
    Renditions,
    Texts,
    Versions,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum ScopeKind {
    Account,
    Export,
    File,
    Record,
    Space,
    Tenant,
    Version,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct Location(String);

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Root(String);

/// A root-first chain, with legal parent kinds and no repeated scopes.
#[derive(Clone, Debug)]
pub struct ScopeChain(Vec<Scope>);

/// Exactly 32 key bytes, zeroed on drop; debug output is redacted.
#[derive(Clone, Debug)]
pub struct ScopeKey(pub(crate) KeyMaterial);

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Scope {
    pub kind: ScopeKind,
    pub id: Uuid,
}

/// Persistent scope keys with a root-cache sweep; construction requires a Tokio runtime.
#[derive(Clone)]
pub struct ScopeKeys {
    database: DatabaseConnection,
    provider: Arc<dyn KeyProvider>,
    cache: RootCache,
    clock: Arc<dyn Clock>,
}

impl Location {
    /// Accounts own photos; tenants own exports, renditions, texts and versions.
    pub fn new(
        root: &Root,
        owner: &Scope,
        kind: ObjectKind,
        object_id: Uuid,
    ) -> Result<Self, StorageError> {
        let owners = match (owner.kind, kind) {
            (
                ScopeKind::Tenant,
                ObjectKind::Exports
                | ObjectKind::Renditions
                | ObjectKind::Texts
                | ObjectKind::Versions,
            ) => "tenants",
            (ScopeKind::Account, ObjectKind::Photos) => "accounts",
            _ => {
                return Err(StorageError::InvalidLocation(
                    "accounts own photos; tenants own exports, renditions, texts and versions"
                        .to_owned(),
                ));
            }
        };
        Ok(Self(format!(
            "{}/{owners}/{}/{}/{object_id}",
            root.0,
            owner.id,
            kind.as_str()
        )))
    }

    /// Host locations start with `ext/` and contain no empty, `.` or `..` segment.
    pub fn ext(path: impl Into<String>) -> Result<Self, StorageError> {
        let path = path.into();
        if !path.starts_with("ext/") || !valid_path(&path) {
            return Err(StorageError::InvalidLocation(path));
        }
        Ok(Self(path))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Root {
    /// Reserves `ext/` for the Host and refuses ambiguous path segments.
    pub fn new(root: impl Into<String>) -> Result<Self, StorageError> {
        let root = root.into();
        if root.split('/').next() == Some("ext") || !valid_path(&root) {
            return Err(StorageError::InvalidLocation(root));
        }
        Ok(Self(root))
    }

    pub(crate) fn prefix(&self) -> String {
        format!("{}/", self.0)
    }
}

impl Scope {
    pub(crate) fn context(&self) -> String {
        format!("{}:{}", self.kind.as_str(), self.id)
    }

    fn aad(&self) -> Result<Vec<u8>, StorageError> {
        let mut aad = framed(self.kind.as_str().as_bytes()).map_err(storage_error)?;
        aad.extend_from_slice(self.id.as_bytes());
        Ok(aad)
    }
}

impl ScopeChain {
    pub fn new(scopes: Vec<Scope>) -> Result<Self, StorageError> {
        if !scopes.first().is_some_and(|scope| scope.kind.is_root()) {
            return Err(StorageError::InvalidScope(
                "the first scope must be a tenant or account".to_owned(),
            ));
        }
        let unique: HashSet<_> = scopes.iter().collect();
        if unique.len() != scopes.len()
            || !scopes
                .windows(2)
                .all(|pair| pair[1].kind.accepts_parent(pair[0].kind))
        {
            return Err(StorageError::InvalidScope(
                "invalid or repeated parent scope".to_owned(),
            ));
        }
        Ok(Self(scopes))
    }

    pub(crate) fn scopes(&self) -> &[Scope] {
        &self.0
    }
}

impl ScopeKey {
    pub(crate) fn from_material(key: KeyMaterial) -> Result<Self, StorageError> {
        if key.expose().len() != KEY_LEN {
            return Err(StorageError::Corrupt);
        }
        Ok(Self(key))
    }
}

impl ScopeKeys {
    /// Starts the root-cache sweep on the current Tokio runtime.
    pub fn new(
        database: DatabaseConnection,
        provider: Arc<dyn KeyProvider>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            database,
            cache: RootCache::new(provider.clone(), clock.clone()),
            provider,
            clock,
        }
    }

    /// Creates missing keys in short transactions, refusing any erased key in the chain.
    /// A disagreement with stored parents returns `InvalidScope` before any row is created.
    pub async fn for_write(&self, chain: &ScopeChain) -> Result<ScopeKey, StorageError> {
        refuse_tombstones(&self.database, &chain.0).await?;
        self.checked_rows(chain).await?;
        let mut parent = None;
        // Each key depends on the preceding key and commits under its parent's shared row lock.
        for (index, scope) in chain.0.iter().enumerate() {
            let row = self.ensure_row(chain, index, parent.as_ref()).await?;
            parent = Some(self.open_row(*scope, &row, parent.as_ref()).await?);
        }
        self.for_read(chain).await
    }

    /// Reads the entire chain in a fresh pool statement, independent of caller snapshots.
    pub async fn for_read(&self, chain: &ScopeChain) -> Result<ScopeKey, StorageError> {
        let rows = self.checked_rows(chain).await?;
        let mut parent = None;
        for scope in &chain.0 {
            let row = rows
                .get(&(scope.kind.as_str().to_owned(), scope.id))
                .ok_or_else(|| {
                    if scope.kind.is_root() {
                        self.cache.evict(scope);
                    }
                    StorageError::ScopeErased(*scope)
                })?;
            parent = Some(self.open_row(*scope, row, parent.as_ref()).await?);
        }
        parent.ok_or(StorageError::Corrupt)
    }

    async fn checked_rows(&self, chain: &ScopeChain) -> Result<KeyRows, StorageError> {
        let condition = chain.0.iter().fold(Condition::any(), |condition, scope| {
            condition.add(
                Column::ScopeKind
                    .eq(scope.kind.as_str())
                    .and(Column::ScopeId.eq(scope.id)),
            )
        });
        let rows: KeyRows = Entity::find()
            .filter(condition)
            .filter(Expr::exists(key_tombstones()).not())
            .all(&self.database)
            .await
            .map_err(database_error)?
            .into_iter()
            .map(|row| ((row.scope_kind.clone(), row.scope_id), row))
            .collect();
        for (index, scope) in chain.0.iter().enumerate() {
            let Some(row) = rows.get(&(scope.kind.as_str().to_owned(), scope.id)) else {
                continue;
            };
            if row.wrapped_key.is_none() {
                if scope.kind.is_root() {
                    self.cache.evict(scope);
                }
                return Err(StorageError::ScopeErased(*scope));
            }
            validate_parent(row, index.checked_sub(1).map(|previous| &chain.0[previous]))?;
        }
        Ok(rows)
    }

    async fn open_row(
        &self,
        scope: Scope,
        row: &scope_keys::Model,
        parent: Option<&ScopeKey>,
    ) -> Result<ScopeKey, StorageError> {
        let bytes = row.wrapped_key.as_ref().ok_or_else(|| {
            if scope.kind.is_root() {
                self.cache.evict(&scope);
            }
            StorageError::ScopeErased(scope)
        })?;
        if let Some(parent) = parent {
            let material =
                unwrap_bytes(&parent.0, bytes, &scope.aad()?).map_err(|_| StorageError::Corrupt)?;
            return ScopeKey::from_material(material);
        }
        let wrapped = WrappedKey {
            master_key_id: row.master_key_id.ok_or(StorageError::Corrupt)?,
            bytes: bytes.clone(),
        };
        self.cache.open(&scope, &wrapped).await
    }

    async fn ensure_row(
        &self,
        chain: &ScopeChain,
        index: usize,
        parent: Option<&ScopeKey>,
    ) -> Result<scope_keys::Model, StorageError> {
        let scope = chain.0[index];
        let parent_scope = index.checked_sub(1).map(|previous| chain.0[previous]);
        if let Some(row) = Entity::find_by_id((scope.kind.as_str().to_owned(), scope.id))
            .one(&self.database)
            .await
            .map_err(database_error)?
        {
            validate_parent(&row, parent_scope.as_ref())?;
            return Ok(row);
        }
        // Providers may block; prepare the candidate before taking any database lock.
        if let Some(parent) = parent {
            let bytes = wrap_bytes(
                &parent.0,
                &random_key().map_err(storage_error)?,
                &scope.aad()?,
            )
            .map_err(storage_error)?;
            let model = new_row(
                chain,
                index,
                bytes,
                None,
                DateTimeUtc::from(self.clock.now()).into(),
            );
            self.insert_row(&chain.0[..=index], parent_scope, model)
                .await
        } else {
            self.create_root(chain, index).await
        }
    }

    async fn create_root(
        &self,
        chain: &ScopeChain,
        index: usize,
    ) -> Result<scope_keys::Model, StorageError> {
        let scope = chain.0[index];
        let context = scope.context();
        let generated = key_call(|| self.provider.generate(&context))
            .await
            .map_err(storage_error)?;
        if generated.key.expose().len() != KEY_LEN {
            return Err(storage_error(KeyProviderError::InvalidKey));
        }
        let key = ScopeKey(generated.key);
        let wrapped = generated.wrapped;
        let model = new_row(
            chain,
            index,
            wrapped.bytes.clone(),
            Some(wrapped.master_key_id),
            DateTimeUtc::from(self.clock.now()).into(),
        );
        let row = self.insert_row(&chain.0[..=index], None, model).await?;
        if row.wrapped_key.as_ref() == Some(&wrapped.bytes)
            && row.master_key_id == Some(wrapped.master_key_id)
        {
            self.cache.insert(scope, wrapped, key);
        }
        Ok(row)
    }

    async fn insert_row(
        &self,
        scopes: &[Scope],
        parent: Option<Scope>,
        model: scope_keys::ActiveModel,
    ) -> Result<scope_keys::Model, StorageError> {
        let transaction = self
            .database
            .begin_with_options(TransactionOptions {
                isolation_level: Some(IsolationLevel::ReadCommitted),
                sqlite_transaction_mode: Some(SqliteTransactionMode::Immediate),
                ..Default::default()
            })
            .await
            .map_err(database_error)?;
        refuse_tombstones(&transaction, scopes).await?;
        let scope = scopes.last().copied().ok_or(StorageError::Corrupt)?;
        if let Some(parent) = parent {
            let mut query = Entity::find_by_id((parent.kind.as_str().to_owned(), parent.id));
            if transaction.get_database_backend() == DbBackend::Postgres {
                query = query.lock_shared();
            }
            if query
                .one(&transaction)
                .await
                .map_err(database_error)?
                .is_none_or(|row| row.wrapped_key.is_none())
            {
                transaction.rollback().await.map_err(database_error)?;
                return Err(StorageError::ScopeErased(parent));
            }
        }
        Entity::insert(model)
            .on_conflict(
                OnConflict::columns([Column::ScopeKind, Column::ScopeId])
                    .do_nothing()
                    .to_owned(),
            )
            .try_insert()
            .exec(&transaction)
            .await
            .map_err(database_error)?;
        let row = Entity::find_by_id((scope.kind.as_str().to_owned(), scope.id))
            .one(&transaction)
            .await
            .map_err(database_error)?
            .ok_or(StorageError::ScopeErased(scope))?;
        transaction.commit().await.map_err(database_error)?;
        validate_parent(&row, parent.as_ref())?;
        Ok(row)
    }
}

type KeyRows = HashMap<(String, Uuid), scope_keys::Model>;

impl ObjectKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Exports => "exports",
            Self::Photos => "photos",
            Self::Renditions => "renditions",
            Self::Texts => "texts",
            Self::Versions => "versions",
        }
    }
}

impl ScopeKind {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Account => "account",
            Self::Export => "export",
            Self::File => "file",
            Self::Record => "record",
            Self::Space => "space",
            Self::Tenant => "tenant",
            Self::Version => "version",
        }
    }

    fn is_root(self) -> bool {
        matches!(self, Self::Account | Self::Tenant)
    }

    fn accepts_parent(self, parent: Self) -> bool {
        match self {
            Self::Account | Self::Tenant => false,
            Self::Export | Self::Record => matches!(parent, Self::Tenant | Self::Space),
            Self::File => matches!(parent, Self::Space | Self::Record),
            Self::Space => parent == Self::Tenant,
            Self::Version => parent == Self::File,
        }
    }
}

fn database_error(error: sea_orm::DbErr) -> StorageError {
    StorageError::Other(error.into())
}

fn valid_path(path: &str) -> bool {
    path.split('/')
        .all(|segment| !matches!(segment, "" | "." | "..") && !segment.contains(['\\', '\0']))
}

fn validate_parent(row: &scope_keys::Model, parent: Option<&Scope>) -> Result<(), StorageError> {
    // An erased placeholder may have no parent; it must still refuse every attempted chain.
    if row.wrapped_key.is_none() {
        return Ok(());
    }
    if row.parent_kind.as_deref() != parent.map(|scope| scope.kind.as_str())
        || row.parent_id != parent.map(|scope| scope.id)
    {
        return Err(StorageError::InvalidScope(
            "the chain disagrees with a stored parent".to_owned(),
        ));
    }
    Ok(())
}

fn new_row(
    chain: &ScopeChain,
    index: usize,
    bytes: Vec<u8>,
    master: Option<Uuid>,
    now: DateTimeWithTimeZone,
) -> scope_keys::ActiveModel {
    let scope = chain.0[index];
    let parent = index.checked_sub(1).map(|previous| chain.0[previous]);
    scope_keys::ActiveModel {
        scope_kind: Set(scope.kind.as_str().to_owned()),
        scope_id: Set(scope.id),
        parent_kind: Set(parent.map(|scope| scope.kind.as_str().to_owned())),
        parent_id: Set(parent.map(|scope| scope.id)),
        tenant_id: Set(chain
            .0
            .iter()
            .find(|scope| scope.kind == ScopeKind::Tenant)
            .map(|scope| scope.id)),
        space_id: Set(chain
            .0
            .iter()
            .take(index + 1)
            .find(|scope| scope.kind == ScopeKind::Space)
            .map(|scope| scope.id)),
        wrapped_key: Set(Some(bytes)),
        master_key_id: Set(master),
        created_at: Set(now),
        updated_at: Set(now),
    }
}
