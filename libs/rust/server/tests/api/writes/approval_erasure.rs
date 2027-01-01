use jsonwebtoken::dangerous::insecure_decode_claims;
use lorebay_core::{
    ActorChannel, AgentIdentity, AskControlOperation, LibrarySettings, NewSpace,
    PersonalContextAccess, PersonalContextJournal, SetPersonalContextInput, SpaceRole,
    add_space_member, ask_control_operation, set_personal_context,
};
use lorebay_storage::{ErasureRecord, ErasureRegistry};
use sea_orm::DatabaseTransaction;

use super::*;
use crate::helpers::{approval_of, test_interfaces};

struct FailingJournal {
    registry: ErasureRegistry,
    fail: AtomicBool,
    entries: Mutex<Vec<Uuid>>,
}

impl PersonalContextJournal for FailingJournal {
    fn registry(&self) -> &ErasureRegistry {
        &self.registry
    }
    fn journal<'a>(&'a self, record: &'a ErasureRecord) -> BoxFuture<'a, anyhow::Result<()>> {
        async move {
            if self.fail.swap(false, Ordering::SeqCst) {
                anyhow::bail!("journal unavailable");
            }
            self.entries.lock().unwrap().push(record.entry_id);
            Ok(())
        }
        .boxed()
    }
}

struct BrowserCaller(Caller);
impl CallerResolver for BrowserCaller {
    fn resolve<'a>(
        &'a self,
        _: &'a HeaderMap,
        _: &'a Extensions,
    ) -> BoxFuture<'a, anyhow::Result<Option<Caller>>> {
        async { Ok(Some(self.0.clone())) }.boxed()
    }
    fn personal_context_access_in_transaction<'a>(
        &'a self,
        _: &'a DatabaseTransaction,
        _: &'a Caller,
    ) -> BoxFuture<'a, anyhow::Result<PersonalContextAccess>> {
        async { Ok(PersonalContextAccess::Person) }.boxed()
    }
}

#[tokio::test]
async fn approve_request_journals_erasure_before_repeat_answers() {
    let mut fixture = Fixture::new().await;
    let (library, database, alice, bob, streams, journal) = journal_library(&mut fixture).await;
    let (space, request) = removal_with_context(&library, &alice, &bob).await;
    let request_id = Uuid::parse_str(&request).unwrap();
    library
        .run_write(async |write| {
            lorebay_core::create_step_up(
                write,
                &alice,
                lorebay_core::CreateStepUpInput::builder()
                    .request_id(request_id)
                    .goal_id(None)
                    .target(lorebay_core::StepUpTarget::Approval)
                    .build(),
            )
            .await
        })
        .await
        .unwrap();
    let resolver = Arc::new(BrowserCaller(alice));
    let router = test_web_api_router(library, resolver, streams);
    let shown = format!("/namespaces/team/spaces/{space}/requests/{request}");
    let read = expect_json(
        &router,
        (Method::GET, &shown),
        None,
        (None, None),
        StatusCode::OK,
    )
    .await;
    let approval = approval_of(&read);
    let path = format!("{shown}/approve");
    let key = Uuid::now_v7().to_string();
    journal.fail.store(true, Ordering::SeqCst);
    expect_problem(
        &router,
        (Method::POST, &path),
        Some(approval.clone()),
        (None, Some(&key)),
        (StatusCode::INTERNAL_SERVER_ERROR, "server.internal"),
    )
    .await;
    assert!(
        !journal.fail.load(Ordering::SeqCst),
        "approval reached the journal after commit"
    );
    assert!(journal.entries.lock().unwrap().is_empty());
    let repeated = expect_json(
        &router,
        (Method::POST, &path),
        Some(approval.clone()),
        (None, Some(&key)),
        StatusCode::OK,
    )
    .await;
    assert_eq!(repeated["status"], "resolved");
    assert_eq!(journal.entries.lock().unwrap().len(), 1);
    drop(router);
    database.connection().clone().close().await.unwrap();
    fixture.close().await;
}

async fn removal_with_context(
    library: &LibraryState,
    alice: &Caller,
    bob: &Caller,
) -> (String, String) {
    let (space, _) = library
        .run_write(async |write| {
            lorebay_core::create_space(write, alice, NewSpace::new("Team".into(), None).unwrap())
                .await
        })
        .await
        .unwrap();
    add_space_member(
        library,
        alice,
        &space.id,
        &bob.person_id,
        SpaceRole::Contributor,
    )
    .await
    .unwrap();
    let revision = lorebay_core::get_personal_context(library, bob, &space.id)
        .await
        .unwrap()
        .revision;
    library
        .run_write(async |write| {
            set_personal_context(
                write,
                bob,
                &space.id,
                SetPersonalContextInput::builder()
                    .revision(revision)
                    .text("Private notes")
                    .build(),
            )
            .await
        })
        .await
        .unwrap();
    let agent = admit_asking_agent(library, alice, &space.id).await;
    let raised = library
        .run_write(async |write| {
            ask_control_operation(
                write,
                &agent,
                Some(&space.id),
                AskControlOperation::builder()
                    .operation("remove_member")
                    .arguments(json!({"member":bob.person_id}).as_object().unwrap().clone())
                    .build(),
            )
            .await
        })
        .await
        .unwrap();
    (space.id, raised.request.details.id)
}

async fn journal_library(
    fixture: &mut Fixture,
) -> (
    LibraryState,
    Database,
    Caller,
    Caller,
    FileStreams,
    Arc<FailingJournal>,
) {
    let (router, database) = closable_server(signed_in_builder(fixture)).await;
    let token = sign_in_config(fixture.config.clone(), "alice")
        .await
        .unwrap();
    let ids = list_people_ids(&router, &token).await;
    let tenant = expect_json(
        &router,
        (Method::GET, "/api/v1/namespaces/team"),
        None,
        (Some(&token), None),
        StatusCode::OK,
    )
    .await;
    close_server(router, database).await;
    let database = Database::connect(
        &DatabaseOptions::from_url(fixture.config.database_url.clone().unwrap()).unwrap(),
    )
    .await
    .unwrap();
    let claims = insecure_decode_claims::<Value>(&token).unwrap();
    let alice = Caller::builder()
        .account_id(Some(claims["sub"].as_str().unwrap().to_owned()))
        .agent(None)
        .agent_sign_in_id(None)
        .person_id(ids["alice"].clone())
        .tenant_id(tenant["id"].as_str().unwrap())
        .tenant_kind(TenantKind::Org)
        .org_role(Some(OrgRole::Admin))
        .channel(ActorChannel::Web)
        .person_sign_in_id(Some(Uuid::now_v7().to_string()))
        .build();
    let bob = Caller {
        person_id: ids["bob"].clone(),
        org_role: Some(OrgRole::Member),
        ..alice.clone()
    };
    let (library, journal) = journal_state(fixture, &database, &alice).await;
    let streams = journal_streams(fixture, &database).await;
    (library, database, alice, bob, streams, journal)
}

pub(super) async fn admit_asking_agent(
    library: &LibraryState,
    alice: &Caller,
    space: &str,
) -> Caller {
    let agent = Caller {
        agent: Some(AgentIdentity {
            id: Uuid::now_v7().to_string(),
            name: "Scout".into(),
        }),
        ..alice.clone()
    };
    library
        .run_write(async |write| {
            let code =
                lorebay_core::agent_join_code(write.transaction(), &alice.tenant_id, space).await?;
            write.begin_agent_join(&agent, space, "Scout", true).await?;
            lorebay_core::admit_named_agent(
                write,
                &agent,
                lorebay_core::AgentAdmissionInput {
                    graph_changed: false,
                    agent: agent.agent.clone().unwrap(),
                    code,
                    held: None,
                    now: lorebay_types::now_millis()?,
                },
            )
            .await?;
            Ok::<_, anyhow::Error>(())
        })
        .await
        .unwrap();
    agent
}

async fn journal_state(
    fixture: &Fixture,
    database: &Database,
    alice: &Caller,
) -> (LibraryState, Arc<FailingJournal>) {
    let resolver = Arc::new(BrowserCaller(alice.clone()));
    let mut interfaces = test_interfaces(
        fixture,
        database,
        Records::default(),
        Commit::Save,
        resolver,
    )
    .await
    .unwrap();
    let registry = ErasureRegistry::new(lorebay_storage::purge_functions(), Vec::new())
        .unwrap()
        .with_personal_context(lorebay_core::personal_context_purge_function())
        .unwrap();
    let journal = Arc::new(FailingJournal {
        registry,
        fail: AtomicBool::new(false),
        entries: Mutex::new(Vec::new()),
    });
    interfaces.personal_context_erasure = Some(journal.clone());
    let settings = LibrarySettings::builder()
        .web_base("http://localhost")
        .public_url("http://127.0.0.1:8080")
        .mcp_path("/mcp")
        .server_name("test")
        .server_version("0")
        .authorization_server("http://127.0.0.1:8080/api")
        .decision_pages(lorebay_core::DecisionPages {
            step_up: true,
            ..Default::default()
        })
        .released(
            Released::builder()
                .surfaces([
                    lorebay_core::PERSONAL_SPACES_SURFACE,
                    lorebay_core::INBOX_SURFACE,
                    lorebay_core::STEP_UP_SURFACE,
                    lorebay_core::SHORT_LINKS_SURFACE,
                ])
                .build(),
        )
        .build();
    let library = LibraryState::new(settings, interfaces).unwrap();
    (library, journal)
}

async fn journal_streams(fixture: &Fixture, database: &Database) -> FileStreams {
    let mut storage = fixture.config.storage.clone();
    storage.path = Some(fixture.config.data_directory.join("blobs"));
    let blobs = default_blob_store(&storage, &StorageSettings::default())
        .await
        .unwrap();
    let keys = Arc::new(LocalKeyFile::new(Some(
        fixture.config.data_directory.join("master.key"),
    )));
    FileStreams::new(
        blobs,
        ScopeKeys::new(
            database.clone(),
            keys,
            Arc::new(SystemClock),
            &StorageSettings::default(),
        ),
        Root::new(&storage.root).unwrap(),
    )
}
