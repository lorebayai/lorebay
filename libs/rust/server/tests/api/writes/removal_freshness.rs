use lorebay_core::{AllowAll, AskControlOperation, ask_control_operation};
use lorebay_http::TargetNamespace;
use sea_orm::DatabaseTransaction;

use super::approval_erasure::admit_asking_agent;
use super::*;

#[derive(Default)]
struct FreshRemovalPolicy(AtomicBool);

impl CallerPolicy for FreshRemovalPolicy {
    fn permissions<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        caller: &'a Caller,
    ) -> BoxFuture<'a, anyhow::Result<Vec<String>>> {
        AllowAll.permissions(tx, caller)
    }

    fn allow<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        call: &'a CallContext<'a>,
    ) -> BoxFuture<'a, anyhow::Result<Allowance>> {
        CallerPolicy::allow(&AllowAll, tx, call)
    }

    fn removal_needs_fresh_sign_in<'a>(
        &'a self,
        _: &'a DatabaseTransaction,
        _: &'a Caller,
        _: &'a str,
    ) -> BoxFuture<'a, anyhow::Result<bool>> {
        ready(Ok(self.0.load(Ordering::SeqCst))).boxed()
    }
}

struct RemovalFixture {
    fixture: Fixture,
    internal: SocketAddr,
    serving: JoinHandle<anyhow::Result<()>>,
    state: AppState,
    alice: String,
    bob: String,
    ids: BTreeMap<String, String>,
    agent: Caller,
    policy: Arc<FreshRemovalPolicy>,
}

#[tokio::test]
async fn approved_removal_requires_fresh_sign_in_before_any_change() {
    let test = setup().await;
    let path = test.ask("bob").await;
    let before = test.read(&path).await;
    let people = test.people().await;
    let key = Uuid::now_v7().to_string();
    let stale = test.approve(&path, &test.alice, Some(&key), 403).await;
    assert_eq!(stale["code"], "session.fresh_sign_in_required");
    let missing = test.approve(&path, &test.alice, None, 422).await;
    assert_eq!(missing["code"], "validation.failed");
    assert_eq!(missing["errors"][0]["field"], "Idempotency-Key");
    assert_eq!(missing["errors"][0]["code"], "required");
    assert_eq!(test.read(&path).await, before);
    assert_eq!(test.people().await, people);
    test.bob_access(StatusCode::OK).await;
    let fresh = session(test.internal, stale["challenge"].as_str()).await;
    let wrong_key = Uuid::now_v7().to_string();
    let refused = test.approve(&path, &fresh, Some(&wrong_key), 403).await;
    assert_eq!(refused["code"], "session.fresh_sign_in_required");
    let done = test.approve(&path, &fresh, Some(&key), 200).await;
    assert_eq!(done["status"], "resolved");
    assert_eq!(test.read(&path).await["status"], "resolved");
    assert_eq!(test.people().await["items"].as_array().unwrap().len(), 1);
    test.bob_access(StatusCode::NOT_FOUND).await;
    assert_eq!(
        test.approve(&path, &test.alice, Some(&key), 200).await,
        done
    );
    test.close().await;
}

#[tokio::test]
async fn approved_self_removal_requires_fresh_sign_in_and_answers_the_decision() {
    let test = setup().await;
    let path = test.ask("alice").await;
    let key = Uuid::now_v7().to_string();
    let stale = test.approve(&path, &test.alice, Some(&key), 403).await;
    assert_eq!(stale["code"], "session.fresh_sign_in_required");
    assert_eq!(test.read(&path).await["status"], "pending");
    let fresh = session(test.internal, stale["challenge"].as_str()).await;
    let done = test.approve(&path, &fresh, Some(&key), 200).await;
    assert_eq!(done["status"], "resolved");
    read_problem(
        test.internal,
        (Method::GET, "/v1/namespaces/team/people"),
        None,
        (Some(&fresh), None),
        (StatusCode::NOT_FOUND, "not_found.generic"),
    )
    .await;
    test.close().await;
}

#[tokio::test]
async fn approved_removal_needs_no_key_when_host_requires_no_freshness() {
    let test = setup().await;
    test.policy.0.store(false, Ordering::SeqCst);
    let path = test.ask("bob").await;
    assert_eq!(
        test.approve(&path, &test.alice, None, 200).await["status"],
        "resolved"
    );
    test.bob_access(StatusCode::NOT_FOUND).await;
    test.close().await;
}

#[tokio::test]
async fn approved_removal_checks_lost_rights_before_freshness() {
    let test = setup().await;
    let path = test.ask("bob").await;
    let before = test.read(&path).await;
    read_json(
        test.internal,
        (
            Method::PATCH,
            &format!("/v1/namespaces/team/people/{}", test.ids["alice"]),
        ),
        Some(json!({"role":"member"})),
        (Some(&test.alice), None),
        StatusCode::OK,
    )
    .await;
    let refusal = test.approve(&path, &test.alice, None, 403).await;
    assert_eq!(refusal["code"], "access.role_not_allowed");
    assert_eq!(test.read(&path).await, before);
    test.bob_access(StatusCode::OK).await;
    test.close().await;
}

#[tokio::test]
async fn approved_removal_already_done_resolves_without_freshness() {
    let test = setup().await;
    let first = test.ask("bob").await;
    let second = test.ask("bob").await;
    test.policy.0.store(false, Ordering::SeqCst);
    test.approve(&first, &test.alice, None, 200).await;
    test.policy.0.store(true, Ordering::SeqCst);
    assert_eq!(
        test.approve(&second, &test.alice, None, 200).await["status"],
        "resolved"
    );
    test.close().await;
}

async fn setup() -> RemovalFixture {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let policy = Arc::new(FreshRemovalPolicy(AtomicBool::new(true)));
    let (send, receive) = oneshot::channel();
    let (serving, (_, internal, _)) = serve(
        Server::builder(fixture.config.clone())
            .caller_policy(policy.clone())
            .initialize(move |state| {
                let _ = send.send(state.clone());
                Ok(())
            }),
    )
    .await;
    let state: AppState = receive.await.unwrap();
    let alice = create_person(internal, &state, "alice").await;
    let bob = create_person(internal, &state, "bob").await;
    let people = read_json(
        internal,
        (Method::GET, "/v1/namespaces/team/people"),
        None,
        (Some(&alice), None),
        StatusCode::OK,
    )
    .await;
    let ids = people["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|person| {
            (
                person["username"].as_str().unwrap().to_owned(),
                person["id"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    let space = read_json(
        internal,
        (Method::POST, "/v1/namespaces/team/spaces"),
        Some(json!({"name":"Removal"})),
        (Some(&alice), None),
        StatusCode::CREATED,
    )
    .await;
    let agent = asking_agent(&state, &alice, space["id"].as_str().unwrap()).await;
    RemovalFixture {
        fixture,
        internal,
        serving,
        state,
        alice,
        bob,
        ids,
        agent,
        policy,
    }
}

async fn asking_agent(state: &AppState, alice: &str, space: &str) -> Caller {
    let mut headers = HeaderMap::new();
    headers.insert("authorization", format!("Bearer {alice}").parse().unwrap());
    let mut extensions = Extensions::new();
    extensions.insert(TargetNamespace("team".into()));
    extensions.insert(lorebay_http::ListenerKind::Internal);
    let caller = state
        .caller_resolver()
        .resolve(&headers, &extensions)
        .await
        .unwrap()
        .unwrap();
    admit_asking_agent(state.library(), &caller, space).await
}

async fn create_person(internal: SocketAddr, state: &AppState, name: &str) -> String {
    let auth = AuthState::from_ref(state);
    let email = format!("{name}@example.test");
    let link = lorebay_auth::create_setup_link(
        &auth,
        lorebay_auth::NewSetupLink::builder()
            .tenant_id(auth.org_tenant.get().unwrap().parse::<Uuid>().unwrap())
            .role(OrgRole::Admin)
            .email(Some(email.clone()))
            .build(),
    )
    .await
    .unwrap();
    let code = link.code.as_ref().unwrap().expose();
    let session = device_post(
        internal,
        "/v1/me/account",
        json!({
            "name": name, "username": name, "email": email, "password":"test-password",
            "time_zone":"UTC", "code":code,
        }),
    )
    .await;
    let bearer = session["access_token"].as_str().unwrap().to_owned();
    read_json(
        internal,
        (Method::POST, "/v1/namespaces/team/people"),
        Some(json!({"setup_link":link.id,"revision":link.revision,"code":code})),
        (Some(&bearer), None),
        StatusCode::CREATED,
    )
    .await;
    bearer
}

async fn session(internal: SocketAddr, challenge: Option<&str>) -> String {
    device_post(
        internal,
        "/v1/me/sessions",
        json!({"method":"password", "login":"alice",
        "password":"test-password", "fresh_challenge":challenge}),
    )
    .await["access_token"]
        .as_str()
        .unwrap()
        .to_owned()
}

async fn device_post(internal: SocketAddr, path: &str, body: Value) -> Value {
    let response = reqwest::Client::new()
        .post(format!("http://{internal}{path}"))
        .header("Lorebay-Client-Address", "127.0.0.1")
        .header(
            "Lorebay-Device",
            "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8",
        )
        .json(&body)
        .send()
        .await
        .unwrap();
    let status = response.status();
    let body: Value = response.json().await.unwrap();
    assert_eq!(status, StatusCode::CREATED, "{body}");
    body
}

async fn read_json(
    internal: SocketAddr,
    (method, path): (Method, &str),
    body: Option<Value>,
    (bearer, key): (Option<&str>, Option<&str>),
    expected: StatusCode,
) -> Value {
    let mut request = reqwest::Client::new().request(method, format!("http://{internal}{path}"));
    if let Some(bearer) = bearer {
        request = request.bearer_auth(bearer);
    }
    if let Some(key) = key {
        request = request.header("Idempotency-Key", key);
    }
    if let Some(body) = body {
        request = request.json(&body);
    }
    let response = request.send().await.unwrap();
    let status = response.status();
    let body: Value = response.json().await.unwrap();
    assert_eq!(status, expected, "{path}: {body}");
    body
}

async fn read_problem(
    internal: SocketAddr,
    target: (Method, &str),
    body: Option<Value>,
    auth: (Option<&str>, Option<&str>),
    expected: (StatusCode, &str),
) -> Value {
    let body = read_json(internal, target, body, auth, expected.0).await;
    assert_eq!(body["code"], expected.1);
    body
}

impl RemovalFixture {
    async fn ask(&self, person: &str) -> String {
        let raised = self
            .state
            .library()
            .run_write(async |write| {
                ask_control_operation(
                    write,
                    &self.agent,
                    None,
                    AskControlOperation::builder()
                        .operation("remove_person")
                        .arguments(
                            json!({"person": self.ids[person]})
                                .as_object()
                                .unwrap()
                                .clone(),
                        )
                        .build(),
                )
                .await
            })
            .await
            .unwrap();
        format!("/v1/namespaces/team/requests/{}", raised.request.details.id)
    }

    async fn approve(&self, path: &str, bearer: &str, key: Option<&str>, status: u16) -> Value {
        read_json(
            self.internal,
            (Method::POST, &format!("{path}/approve")),
            Some(json!({})),
            (Some(bearer), key),
            StatusCode::from_u16(status).unwrap(),
        )
        .await
    }

    async fn read(&self, path: &str) -> Value {
        read_json(
            self.internal,
            (Method::GET, path),
            None,
            (Some(&self.alice), None),
            StatusCode::OK,
        )
        .await
    }

    async fn people(&self) -> Value {
        read_json(
            self.internal,
            (Method::GET, "/v1/namespaces/team/people"),
            None,
            (Some(&self.alice), None),
            StatusCode::OK,
        )
        .await
    }

    async fn bob_access(&self, status: StatusCode) {
        read_json(
            self.internal,
            (Method::GET, "/v1/namespaces/team/people"),
            None,
            (Some(&self.bob), None),
            status,
        )
        .await;
    }

    async fn close(self) {
        let database = AuthState::from_ref(&self.state)
            .database
            .connection()
            .clone();
        self.serving.abort();
        let _ = self.serving.await;
        drop(self.state);
        database.close().await.unwrap();
        self.fixture.close().await;
    }
}
