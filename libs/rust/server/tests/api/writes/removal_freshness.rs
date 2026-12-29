use lorebay_core::{AllowAll, AskControlOperation, ask_control_operation};
use lorebay_http::TargetNamespace;
use sea_orm::DatabaseTransaction;

use crate::auth_boundary::{SESSION_DEVICE, mounted_body, mounted_request};
use crate::helpers::{approval_of, browser_session_with};

use super::approval_erasure::admit_asking_agent;
use super::*;

#[derive(Default)]
struct FreshRemovalPolicy;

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
        ready(Ok(true)).boxed()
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
}

#[tokio::test]
async fn approved_removal_requires_fresh_sign_in_before_any_change() {
    let test = setup().await;
    let path = test.ask("bob").await;
    let before = test.read(&path).await;
    let approval = approval_of(&before).to_string();
    let change = (path.as_str(), approval.as_str());
    let people = test.people().await;
    let key = Uuid::now_v7().to_string();
    let stale = test.approve(change, &test.alice, Some(&key), 403).await;
    assert_eq!(stale["code"], "session.fresh_sign_in_required");
    let missing = test.approve(change, &test.alice, None, 422).await;
    assert_eq!(missing["code"], "validation.failed");
    assert_eq!(missing["errors"][0]["field"], "Idempotency-Key");
    assert_eq!(missing["errors"][0]["code"], "required");
    assert_eq!(test.read(&path).await, before);
    assert_eq!(test.people().await, people);
    test.bob_access(StatusCode::OK).await;
    let fresh = browser_session_with(test.internal, "alice", stale["challenge"].as_str()).await;
    let wrong_key = Uuid::now_v7().to_string();
    let refused = test.approve(change, &fresh, Some(&wrong_key), 403).await;
    assert_eq!(refused["code"], "session.fresh_sign_in_required");
    let done = test.approve(change, &fresh, Some(&key), 200).await;
    assert_eq!(done["status"], "resolved");
    assert_eq!(test.read(&path).await["status"], "resolved");
    assert_eq!(test.people().await["items"].as_array().unwrap().len(), 1);
    test.bob_access(StatusCode::NOT_FOUND).await;
    assert_eq!(
        test.approve(change, &test.alice, Some(&key), 200).await,
        done
    );
    test.close().await;
}

#[tokio::test]
async fn approved_removal_checks_lost_rights_before_freshness() {
    let test = setup().await;
    let path = test.ask("bob").await;
    let before = test.read(&path).await;
    let approval = approval_of(&before).to_string();
    json_call(
        test.internal,
        (
            "PATCH",
            &format!("/v1/namespaces/team/people/{}", test.ids["alice"]),
        ),
        &test.alice,
        json!({"role":"member"}),
        200,
    )
    .await;
    let refusal = test
        .approve((&path, &approval), &test.alice, None, 403)
        .await;
    assert_eq!(refusal["code"], "access.role_not_allowed");
    assert_eq!(test.read(&path).await, before);
    test.bob_access(StatusCode::OK).await;
    test.close().await;
}

async fn setup() -> RemovalFixture {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let policy = Arc::new(FreshRemovalPolicy);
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
    let people = json_call(
        internal,
        ("GET", "/v1/namespaces/team/people"),
        &alice,
        Value::Null,
        200,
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
    let space = json_call(
        internal,
        ("POST", "/v1/namespaces/team/spaces"),
        &alice,
        json!({"name":"Removal"}),
        201,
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
    let body = json!({
        "name": name, "username": name, "email": email, "password":"test-password",
        "time_zone":"UTC", "code":code,
    });
    let headers = format!(
        "Content-Type: application/json\r\nLorebay-Device: {SESSION_DEVICE}\r\nLorebay-Client-Address: 127.0.0.1\r\n"
    );
    let session = mounted_body(
        &mounted_request(
            internal,
            ("POST", "/v1/me/account", None, &headers, &body.to_string()),
        )
        .await,
        201,
    );
    let bearer = session["access_token"].as_str().unwrap().to_owned();
    json_call(
        internal,
        ("POST", "/v1/namespaces/team/people"),
        &bearer,
        json!({"setup_link":link.id,"revision":link.revision,"code":code}),
        201,
    )
    .await;
    bearer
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

    async fn approve(
        &self,
        (path, approval): (&str, &str),
        bearer: &str,
        key: Option<&str>,
        status: u16,
    ) -> Value {
        let mut headers = "Content-Type: application/json\r\n".to_owned();
        if let Some(key) = key {
            headers.push_str(&format!("Idempotency-Key: {key}\r\n"));
        }
        mounted_body(
            &mounted_request(
                self.internal,
                (
                    "POST",
                    &format!("{path}/approve"),
                    Some(bearer),
                    &headers,
                    approval,
                ),
            )
            .await,
            status,
        )
    }

    async fn read(&self, path: &str) -> Value {
        json_call(self.internal, ("GET", path), &self.alice, Value::Null, 200).await
    }

    async fn people(&self) -> Value {
        json_call(
            self.internal,
            ("GET", "/v1/namespaces/team/people"),
            &self.alice,
            Value::Null,
            200,
        )
        .await
    }

    async fn bob_access(&self, status: StatusCode) {
        json_call(
            self.internal,
            ("GET", "/v1/namespaces/team/people"),
            &self.bob,
            Value::Null,
            status.as_u16(),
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
