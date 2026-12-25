use std::future::ready;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use anyhow::{Context, Result, bail};
use chrono::{DateTime, Utc};
use futures_util::future::BoxFuture;
use lorebay_auth::{
    AuthState, DeletionCounts, OrgPersonChange, OrgRole, TenantDeletionError, VerifiedCaller,
    change_account_stop, change_org_person_in, delete_org_tenant, delete_org_tenant_in_write,
    preview_delete_tenant,
};
use lorebay_core::{
    AllowAll, Allowance, CallContext, CallOperation, Caller, CallerError, CallerPolicy,
    ChangeConsumer, Entitlements, EntitlementsCapabilities, Event, FreedBytes, KnowledgeTarget,
    Limit, LimitSubject, LinkAddress, NewAgentFileLink, NewSpace, Preview, Refusal, RefusalKind,
    SpaceRole, StorageOrigin, StoreAsk, TaskTarget, TenantError, VersionedKnowledgeTarget,
    WriteAsk, WriteOperation, WriteSubject, add_space_member, create_space_as_owner, create_task,
    delete_knowledge_entry, get_space_join_prompt, link_agent_file, read_namespace, remove_person,
};
use lorebay_database::begin_read;
use lorebay_storage::Settings as StorageSettings;
use lorebay_storage::journal_entry;
use sea_orm::sea_query::Query;
use sea_orm::{ConnectionTrait, DatabaseExecutor as Executor, DatabaseTransaction as Transaction};
use uuid::Uuid;

use super::account_deletion::{org_person_identity, seed_goal};
use super::helpers::{
    AuthHarness, TestDatabase, cli_sign_in, person_id_in, resolve_agent, token, verify_token,
    with_database,
};
use super::named_agents::{connection, join_agent_id, link_second_sign_in, seed_entry};
use super::org_creation::{TestHostRows, create_host_rows, host_row_count};
use super::org_people::make_org;

const HOST_FAILURE: &str = "host deletion write failed";
const HOST_LINE: &str = "The org's host records are removed.";
type Reply<'a, T> = BoxFuture<'a, Result<T>>;

#[derive(Default)]
pub(super) struct DeletionHost {
    allows: AtomicUsize,
    policy_calls: AtomicUsize,
    fail_write: AtomicBool,
}

impl Entitlements for DeletionHost {
    fn allow<'a>(&'a self, _: &'a Transaction, ask: &'a WriteAsk<'a>) -> Reply<'a, Allowance> {
        self.allows.fetch_add(1, Ordering::SeqCst);
        assert!(matches!(ask.subject, Some(WriteSubject::Tenant(_))));
        Box::pin(ready(Ok(Allowance::Allowed)))
    }

    fn capabilities(&self) -> EntitlementsCapabilities {
        EntitlementsCapabilities {
            limits_shown: false,
            operations: &[WriteOperation::DeleteTenant],
        }
    }

    fn audit_enabled<'a>(
        &'a self,
        db: &'a Executor<'a>,
        tenant: Uuid,
        at: DateTime<Utc>,
    ) -> Reply<'a, bool> {
        AllowAll.audit_enabled(db, tenant, at)
    }

    fn limits<'a>(
        &'a self,
        db: &'a Executor<'a>,
        subject: LimitSubject<'a>,
    ) -> Reply<'a, Vec<Limit>> {
        AllowAll.limits(db, subject)
    }

    fn preview<'a>(&'a self, db: &'a Executor<'a>, ask: &'a WriteAsk<'a>) -> Reply<'a, Preview> {
        if ask.operation != WriteOperation::DeleteTenant {
            return AllowAll.preview(db, ask);
        }
        let refusal = refusal("test.retained", "The host must release its records.");
        Box::pin(ready(Ok(Preview {
            lines: vec![HOST_LINE.into()],
            refusal: Some(refusal),
        })))
    }

    fn check_store<'a>(
        &'a self,
        tx: &'a Transaction,
        store: &'a StoreAsk<'a>,
    ) -> Reply<'a, Allowance> {
        AllowAll.check_store(tx, store)
    }

    fn settle_store<'a>(
        &'a self,
        tx: &'a Transaction,
        id: Uuid,
        size: Option<u64>,
        origin: StorageOrigin,
    ) -> Reply<'a, ()> {
        AllowAll.settle_store(tx, id, size, origin)
    }

    fn free_bytes<'a>(
        &'a self,
        tx: &'a Transaction,
        freed: &'a [FreedBytes],
        origin: StorageOrigin,
    ) -> Reply<'a, ()> {
        AllowAll.free_bytes(tx, freed, origin)
    }
}

impl CallerPolicy for DeletionHost {
    fn permissions<'a>(
        &'a self,
        tx: &'a Transaction,
        caller: &'a Caller,
    ) -> Reply<'a, Vec<String>> {
        AllowAll.permissions(tx, caller)
    }

    fn allow<'a>(&'a self, tx: &'a Transaction, call: &'a CallContext<'a>) -> Reply<'a, Allowance> {
        if call.operation != CallOperation::Write(WriteOperation::DeleteTenant) {
            return CallerPolicy::allow(&AllowAll, tx, call);
        }
        self.policy_calls.fetch_add(1, Ordering::SeqCst);
        let answer = if call.caller.org_role == Some(OrgRole::Admin) {
            Allowance::Allowed
        } else {
            Allowance::Refused(refusal(
                "test.admin_only",
                "An org admin must delete the org.",
            ))
        };
        Box::pin(ready(Ok(answer)))
    }
}

impl ChangeConsumer for DeletionHost {
    fn name(&self) -> &str {
        "deletion_host"
    }

    fn in_write<'a>(&'a self, _: &'a Transaction, _: &'a [Event]) -> Reply<'a, ()> {
        Box::pin(async move {
            if self.fail_write.load(Ordering::SeqCst) {
                bail!(HOST_FAILURE);
            }
            Ok(())
        })
    }
}

#[tokio::test]
async fn tenant_deletion_preview_returns_counts_and_host_refusal_and_writes_nothing() -> Result<()>
{
    with_database(async |db| {
        let (harness, state, _, org) = setup(db, &["alice", "bob", "carol"]).await?;
        let cli = cli_sign_in(&state, "alice").await?;
        let owner = caller(&state, token(&cli)?).await?;
        seed_content(&harness, &state, &owner, &cli).await?;
        let carol = person_id_in(&harness, org, "carol").await?.to_string();
        let library = &state.library;
        library
            .run_write(async |w| remove_person(w, &owner.tenant_id, &carol).await)
            .await?;
        let created = make_org(&harness, "alice", "empty-org").await?;
        let empty = Caller {
            tenant_id: created.tenant.id,
            person_id: created.person.id,
            ..owner.clone()
        };
        let database = state.database.connection();
        let read = begin_read(database).await?;
        let preview = preview_delete_tenant(&state, &read, &owner, &owner.tenant_id).await?;
        assert_eq!(
            preview.counts,
            DeletionCounts {
                spaces: 1,
                goals: 1,
                tasks: 1,
                knowledge_entries: 1,
                files: 1,
                people: 2,
                agents: 1
            }
        );
        assert_eq!(preview.host.lines, [HOST_LINE]);
        assert_eq!(preview.host.refusal.as_ref().unwrap().code, "test.retained");
        let empty_preview = preview_delete_tenant(&state, &read, &empty, &empty.tenant_id).await?;
        let expected = DeletionCounts {
            people: 1,
            ..DeletionCounts::default()
        };
        assert_eq!(empty_preview.counts, expected);
        let foreign = preview_delete_tenant(&state, &read, &owner, &empty.tenant_id).await;
        assert!(matches!(
            foreign,
            Err(TenantDeletionError::Tenant(TenantError::NotFound))
        ));
        read.commit().await?;
        let current = read_namespace(library, &owner, "org-a").await?;
        assert_eq!(current.id, owner.tenant_id);
        let read = begin_read(database).await?;
        assert_eq!(
            preview_delete_tenant(&state, &read, &owner, &owner.tenant_id).await?,
            preview
        );
        read.commit().await?;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn delete_org_rolls_back_with_host_rows_when_host_write_fails() -> Result<()> {
    with_database(async |db| {
        let (harness, state, host, org) = setup(db, &["alice", "bob"]).await?;
        let cli = cli_sign_in(&state, "alice").await?;
        let owner = org_person_identity(&state, token(&cli)?, "org-a").await?;
        let library = &state.library;
        let alice = VerifiedCaller::Person(owner.clone()).library_caller();
        create_host_rows(&state).await?;
        host.fail_write.store(true, Ordering::SeqCst);
        let error = delete_with_row(&state, &alice).await.unwrap_err();
        assert!(matches!(error, TenantDeletionError::Unavailable(error) if error.root_cause().to_string() == HOST_FAILURE));
        host.fail_write.store(false, Ordering::SeqCst);
        assert_eq!(host.allows.load(Ordering::SeqCst), 1);
        assert_eq!(host_row_count(&state).await?, 0);
        assert!(verify_token(&harness.parts, token(&cli)?).await?.is_some());
        let namespace = read_namespace(library, &alice, "org-a").await?;
        let bob = person_id_in(&harness, org, "bob").await?;
        let change_role = |role| {
            let change = OrgPersonChange { name: None, role: Some(role) };
            library.run_write(async |write| {
                change_org_person_in(write, &owner, &namespace, bob, change).await
            })
        };
        change_role(OrgRole::Admin).await?;
        let bob_cli = cli_sign_in(&state, "bob").await?;
        let stale = caller(&state, token(&bob_cli)?).await?;
        change_role(OrgRole::Member).await?;
        let before = host.policy_calls.load(Ordering::SeqCst);
        for code in ["test.admin_only", "not_found.generic"] {
            let error = delete_with_row(&state, &stale).await.unwrap_err();
            assert!(matches!(error, TenantDeletionError::Tenant(error) if error.code() == code));
            if code == "test.admin_only" {
                assert_eq!(host.policy_calls.load(Ordering::SeqCst), before + 2);
                read_namespace(library, &alice, "org-a").await?;
                library.run_write(async |w| remove_person(w, &alice.tenant_id, &stale.person_id).await).await?;
            }
        }
        delete_with_row(&state, &alice).await?;
        assert_eq!(host_row_count(&state).await?, 1);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn org_deletion_refuses_a_stopped_account() -> Result<()> {
    with_database(async |db| {
        let (_, state, _, _) = setup(db, &["alice"]).await?;
        let cli = cli_sign_in(&state, "alice").await?;
        let owner = caller(&state, token(&cli)?).await?;
        let account = owner.account_id.as_deref().context("account")?.parse()?;
        state
            .library
            .run_write(async |w| change_account_stop(w, account, true).await)
            .await?;
        let refused = delete_org_tenant(&state, Some(&owner), &owner.tenant_id).await;
        assert!(
            matches!(
                refused,
                Err(TenantDeletionError::Tenant(TenantError::Caller(
                    CallerError::AccountStopped
                )))
            ),
            "{refused:?}"
        );
        Ok(())
    })
    .await
}

pub(super) async fn setup(
    db: &TestDatabase,
    people: &[&str],
) -> Result<(AuthHarness, AuthState, Arc<DeletionHost>, Uuid)> {
    let harness = AuthHarness::with_people(db, people).await?;
    let created = make_org(&harness, "alice", "org-a").await?;
    let org = created.tenant.id.parse()?;
    let (state, _) = harness.apply_org(org, "org-a", people).await?;
    let host = Arc::new(DeletionHost::default());
    let state = harness.with_host(&state, host.clone(), host.clone())?;
    Ok((harness, state, host, org))
}

pub(super) async fn caller(state: &AuthState, bearer: &str) -> Result<Caller> {
    let person = org_person_identity(state, bearer, "org-a").await?;
    Ok(VerifiedCaller::Person(person).library_caller())
}

pub(super) async fn seed_content(
    harness: &AuthHarness,
    state: &AuthState,
    owner: &Caller,
    cli: &serde_json::Value,
) -> Result<()> {
    let library = &state.library;
    create_space_as_owner(library, owner, NewSpace::new("Team".into(), None)?).await?;
    add_space_member(library, owner, "team", "carol", SpaceRole::Contributor).await?;
    seed_goal(state, owner, "team").await?;
    let content = ("runbook", "Release guide", "Ship it.");
    let entry = seed_entry(library, owner, "team", content).await?;
    let entry = VersionedKnowledgeTarget::new(KnowledgeTarget::from_reference(entry.key)?, 1)?;
    library
        .run_write(async |w| delete_knowledge_entry(w, owner, "team", entry).await)
        .await?;
    let prompt = get_space_join_prompt(library, owner, "team").await?;
    let carol = cli_sign_in(state, "carol").await?;
    let carol_sign_in = connection(state, token(&carol)?, "Workbench").await?;
    join_agent_id(state, &prompt, &carol_sign_in, "Lookout").await?;
    let sign_in = connection(state, token(cli)?, "Workbench").await?;
    join_agent_id(state, &prompt, &sign_in, "Harbor").await?;
    link_second_sign_in(state, cli, &prompt, "Harbor").await?;
    let agent = resolve_agent(&harness.parts, token(&sign_in)?)
        .await?
        .context("named agent")?;
    let title = lorebay_core::TaskTitle::try_from("Release task".to_owned())?;
    let task = library
        .run_write(async |write| create_task(write, &agent, "team", title).await)
        .await?;
    let target = TaskTarget {
        path_space: None,
        task_id: task.task_id.expose(),
    };
    let address = LinkAddress::try_from("https://example.com/spec".to_owned())?;
    let link = NewAgentFileLink::builder().address(address).build();
    library
        .run_write(async |write| link_agent_file(write, &agent, target, link).await)
        .await?;
    Ok(())
}

async fn delete_with_row(state: &AuthState, caller: &Caller) -> Result<(), TenantDeletionError> {
    let id = Uuid::parse_str(&caller.tenant_id).map_err(anyhow::Error::from)?;
    let row = Query::insert()
        .into_table(TestHostRows::Table)
        .columns([TestHostRows::Id])
        .values_panic([id.into()])
        .to_owned();
    let tx = state.database.begin_write().await?;
    let outcome = match state
        .library
        .run_write_in_transaction(&tx, async |write| {
            let record =
                delete_org_tenant_in_write(state, write, Some(caller), &caller.tenant_id).await?;
            write.transaction().execute(&row).await?;
            Ok::<_, TenantDeletionError>(record)
        })
        .await
    {
        Ok(outcome) => outcome,
        Err(error) => {
            tx.rollback().await?;
            return Err(error);
        }
    };
    state
        .library
        .finish_write(tx, &outcome.records, outcome.rate_limit_reservation)
        .await?;
    assert!(!outcome.value.tombstone_ids.is_empty());
    journal_entry(
        &state.database,
        state.blobs.as_ref(),
        StorageSettings::default().storage_timeout,
        &outcome.value,
    )
    .await
    .map_err(anyhow::Error::from)?;
    Ok(())
}

fn refusal(code: &'static str, sentence: &str) -> Refusal {
    Refusal::builder()
        .kind(RefusalKind::Rule)
        .code(code)
        .sentence(sentence)
        .build()
}
