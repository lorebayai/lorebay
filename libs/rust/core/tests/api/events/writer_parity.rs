use crate::helpers::delete_file_version;
use std::collections::{BTreeMap, HashMap};
use std::mem::take;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use lorebay_core::{
    ACCOUNT_STOP_CHANGED, Caller, CancelTaskInput, CreatedTask, Event, FactsReader, LinkAddress,
    NewAgentFileLink, NewKnowledgeEntry, PersonRequestContent, PersonRequestSource, SpaceChanges,
    SpaceRole, SpaceRoleCapInput, TaskCancelCode, TaskCancelReason, TaskReason, TaskTitle,
    TenantKind, add_space_member, approve_person_request, archive_space, ask_question, cancel_task,
    change_space, change_space_role_cap, claim_task, decide_agent_join, link_agent_file,
    moment_facts, plan_task, read_agent_admissions, remove_agent, submit_person_request,
};
use lorebay_storage::{Erasure, ErasureCause, ErasureParts, PurgeClass, Scope, ScopeKind, erase};
use sea_orm::TransactionTrait;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use super::super::helpers::{
    Fixture, Gates, PERSON_ID, SPACE, TENANT_ID, TestCallerResolver, change_space_member_role,
    new_space, new_task, org_member, target, wait_for_events, with_postgres, with_sqlite,
};
use crate::task_claims::StepClock;

#[tokio::test(flavor = "multi_thread")]
async fn writes_keep_events_and_moment_facts() {
    with_sqlite(async |fixture, _| assert_log(fixture).await).await;
    with_postgres(assert_log).await;
}

/// Every event and moment fact of writes that take each path through the writer.
async fn assert_log(fixture: &Fixture) {
    fixture.space().await;
    let resolver = TestCallerResolver::default();
    let (bo, _) = org_member(&fixture.state, &resolver, &fixture.person, "bo", &[]).await;

    fixture
        .state
        .run_write(async |write| new_space(write, &fixture.person, "side").await)
        .await
        .unwrap();
    add_space_member(
        &fixture.state,
        &fixture.person,
        "side",
        "bo",
        SpaceRole::Owner,
    )
    .await
    .unwrap();
    change_members(fixture, &bo).await;
    end_work(fixture, &bo).await;
    decide_joins(fixture).await;
    approve_knowledge(fixture, &bo).await;
    change_files(fixture).await;
    let account = Uuid::from_u128(77);
    fixture
        .state
        .run_write(async |write| write.record_account_stop(account, true))
        .await
        .unwrap();

    assert_eq!(
        render(fixture).await,
        include_str!("../../fixtures/event_writer.txt")
    );
}

async fn change_members(fixture: &Fixture, bo: &Caller) {
    let (state, alice) = (&fixture.state, &fixture.person);
    add_space_member(state, alice, SPACE, "bo", SpaceRole::Contributor)
        .await
        .unwrap();
    for role in [SpaceRole::Owner, SpaceRole::Viewer, SpaceRole::Admin] {
        change_space_member_role(state, alice, SPACE, "bo", role)
            .await
            .unwrap();
    }
    let cap = SpaceRoleCapInput::new(Some(SpaceRole::Viewer), "Access policy").unwrap();
    for cap in [cap, SpaceRoleCapInput::new(None, "Access policy").unwrap()] {
        state
            .run_write(async |write| {
                let (tenant, person) = (&bo.tenant_id, &bo.person_id);
                change_space_role_cap(write, tenant, TenantKind::Org, person, cap, true).await
            })
            .await
            .unwrap();
    }
}

async fn end_work(fixture: &Fixture, bo: &Caller) {
    let (state, alice) = (&fixture.state, &fixture.person);
    let helper = fixture.agent_named(bo, "Helper").await;
    let tree = new_task(state, &helper, "Tree").await;
    for title in ["First step", "Second step"] {
        plan(fixture, &helper, &tree, title).await;
    }
    ask(fixture, &helper, &tree).await;
    let later = SystemTime::now() + Duration::from_secs(12 * 3_600);
    let late = fixture.state_with(Gates {
        clock: Some(Arc::new(StepClock::at(later))),
        ..Gates::default()
    });
    let abandoned = TaskReason::try_from("Abandoned".to_owned()).unwrap();
    let input = CancelTaskInput::builder()
        .reason(TaskCancelReason::Person(abandoned))
        .confirm(true)
        .build();
    late.run_write(async |write| cancel_task(write, alice, target(&tree), input).await)
        .await
        .unwrap();
    let own = new_task(state, &helper, "Own").await;
    let led = fixture.task("Led").await;
    let step = plan(fixture, &fixture.agent, &led, "Another's step").await;
    state
        .run_write(async |write| claim_task(write, &helper, target(&step)).await)
        .await
        .unwrap();
    ask(fixture, &helper, &own).await;
    remove_agent(state, alice, SPACE, helper.agent().unwrap(), true)
        .await
        .unwrap();
}

/// An OK and a decline of a pending join each record a second, membership event.
async fn decide_joins(fixture: &Fixture) {
    let approval = SpaceChanges::new(None, None, None, Some(true), None).unwrap();
    fixture
        .state
        .run_write(async |write| change_space(write, &fixture.person, SPACE, approval).await)
        .await
        .unwrap();
    for (name, approve) in [("Admitted", true), ("Declined", false)] {
        let joining = fixture.agent_named(&fixture.person, name).await;
        let id = joining.agent().unwrap();
        let pending = read_agent_admissions(&fixture.state, &joining, id)
            .await
            .unwrap();
        let request = pending[0].request.as_deref().unwrap();
        decide_agent_join(&fixture.state, &fixture.person, request, approve)
            .await
            .unwrap();
    }
}

async fn approve_knowledge(fixture: &Fixture, bo: &Caller) {
    let entry = NewKnowledgeEntry::new("Guide".into(), None, "Summary".into(), "Text".into());
    let content = PersonRequestContent::Create {
        entry: entry.unwrap(),
        rationale: None,
    };
    let source = PersonRequestSource::Space(SPACE);
    let proposed = fixture
        .state
        .run_write(async |write| submit_person_request(write, bo, source, content).await)
        .await
        .unwrap();
    let proposal = &proposed.person_request.details.proposals[0];
    fixture
        .state
        .run_write(async |write| {
            let content = (proposal.hash.clone(), None);
            approve_person_request(write, &fixture.person, SPACE, &proposal.id, content).await
        })
        .await
        .unwrap();
}

async fn change_files(fixture: &Fixture) {
    let task = fixture.task("Report").await;
    let address = LinkAddress::try_from("https://example.com/report".to_owned()).unwrap();
    let link = NewAgentFileLink::builder().address(address).build();
    let _linked = fixture
        .state
        .run_write(async |write| link_agent_file(write, &fixture.agent, target(&task), link).await)
        .await
        .unwrap()
        .file;
    let file = super::store_replay_file(fixture, &task).await;
    fixture
        .state
        .run_write(async |write| {
            delete_file_version(write, &fixture.person, target(&task), &file.key).await
        })
        .await
        .unwrap();
    archive_space(&fixture.state, &fixture.person, SPACE, true)
        .await
        .unwrap();
}

async fn ask(fixture: &Fixture, agent: &Caller, task: &CreatedTask) {
    let input = json!({"task_id": task.task_id, "question": "Go on?", "wait": false});
    fixture
        .state
        .run_write(async |write| {
            let input = serde_json::from_value(input).unwrap();
            ask_question(write, agent, SPACE, input).await
        })
        .await
        .unwrap();
}

pub(super) async fn plan(
    fixture: &Fixture,
    agent: &Caller,
    parent: &CreatedTask,
    title: &str,
) -> CreatedTask {
    let title = TaskTitle::try_from(title.to_owned()).unwrap();
    fixture
        .state
        .run_write(async |write| {
            plan_task(write, agent, SPACE, parent.task_id.expose(), title).await
        })
        .await
        .unwrap()
}

pub(super) fn stop() -> CancelTaskInput {
    let words = TaskReason::try_from("Stopped".to_owned()).unwrap();
    CancelTaskInput::builder()
        .reason(TaskCancelReason::Agent {
            code: TaskCancelCode::NotNeeded,
            words,
            of: None,
        })
        .confirm(true)
        .build()
}

/// One block per event, in log order, with each ID written as the order it first appears in.
async fn render(fixture: &Fixture) -> String {
    // The account stop is the last write: once its event is readable, every earlier one is.
    let events = wait_for_events(&fixture.database, 1, |event| {
        event.kind == ACCOUNT_STOP_CHANGED.name
    })
    .await
    .unwrap();
    let mut labels = Labels::default();
    let rows: Vec<_> = events.iter().map(|event| labels.event(event)).collect();
    let ids: Vec<_> = events.iter().map(|event| event.id).collect();
    let audit = FactsReader::Audit {
        tenant_id: TENANT_ID.parse().unwrap(),
    };
    let names = moment_facts(&fixture.database, &audit, &ids).await.unwrap();
    let mut objects = labels.objects();
    objects.retain(|id, _| !ids.contains(id));
    let mut scopes = Scopes::new();
    let mut readers = BTreeMap::<Uuid, Vec<String>>::new();
    for (id, label) in &objects {
        for kind in [ScopeKind::File, ScopeKind::Record, ScopeKind::Space] {
            let left = names_without(fixture, (kind, *id), &audit, &ids).await;
            let scope = format!("{}:{label}", kind.as_str());
            add_removed(&mut scopes, &names, &left, &scope);
        }
        let recipient = FactsReader::Recipient {
            account_id: *id,
            person_ids: vec![*id],
        };
        let read = moment_facts(&fixture.database, &recipient, &ids).await;
        for event in read.unwrap().into_keys() {
            readers.entry(event).or_default().push(label.clone());
        }
    }
    let mut out = String::new();
    for (event, row) in events.iter().zip(rows) {
        let mut facts = BTreeMap::new();
        for (id, name) in names.get(&event.id).into_iter().flatten() {
            let mut scopes = scopes.remove(&(event.id, *id)).unwrap_or_default();
            scopes.sort();
            facts.insert(labels.label(*id), json!([name, scopes]));
        }
        let mut read_by = readers.remove(&event.id).unwrap_or_default();
        read_by.sort();
        out += &format!("{row}\n  names {} read_by {read_by:?}\n", json!(facts));
    }
    out
}

/// Adds `scope` to each name that was readable before it was removed and is not now.
fn add_removed(scopes: &mut Scopes, before: &Facts, after: &Facts, scope: &str) {
    for (event, names) in before {
        let left = after.get(event);
        for name in names.keys() {
            if !left.is_some_and(|left| left.contains_key(name)) {
                let removed_by = scopes.entry((*event, *name)).or_default();
                removed_by.push(scope.to_owned());
            }
        }
    }
}

/// The names still readable once `scope` is removed, in a transaction that is rolled back.
async fn names_without(
    fixture: &Fixture,
    (kind, id): (ScopeKind, Uuid),
    reader: &FactsReader,
    events: &[Uuid],
) -> Facts {
    let transaction = fixture.database.begin().await.unwrap();
    let removal = Erasure::builder()
        .scope(Scope::builder().kind(kind).id(id).build())
        .tenant_id(Some(TENANT_ID.parse().unwrap()))
        .space_id(None)
        .cause(ErasureCause::Removal)
        .class(PurgeClass::Hour)
        .build();
    let parts = ErasureParts::new();
    erase(&transaction, &fixture.registry, &[removal], &parts)
        .await
        .unwrap();
    let left = moment_facts(&transaction, reader, events).await.unwrap();
    transaction.rollback().await.unwrap();
    left
}

type Facts = HashMap<Uuid, BTreeMap<Uuid, String>>;
type Scopes = BTreeMap<(Uuid, Uuid), Vec<String>>;

struct Labels(BTreeMap<String, String>);

impl Default for Labels {
    fn default() -> Self {
        Self(BTreeMap::from([
            (PERSON_ID.to_owned(), "alice".to_owned()),
            (TENANT_ID.to_owned(), "tenant".to_owned()),
        ]))
    }
}

impl Labels {
    fn label(&mut self, id: Uuid) -> String {
        self.text(&id.to_string())
    }

    fn text(&mut self, value: &str) -> String {
        let next = format!("#{}", self.0.len());
        self.0.entry(value.to_owned()).or_insert(next).clone()
    }

    fn objects(&self) -> BTreeMap<Uuid, String> {
        self.0
            .iter()
            .filter_map(|(id, label)| Some((id.parse().ok()?, label.clone())))
            .collect()
    }

    fn event(&mut self, event: &Event) -> String {
        let mut value = serde_json::to_value(event).unwrap();
        let fields = value.as_object_mut().unwrap();
        fields.remove("position");
        fields.remove("occurred_at");
        self.replace(&mut value);
        // Recipients are sorted by ID, so their labels are sorted again.
        if let Some(recipients) = value["recipients"].as_array_mut() {
            recipients.sort_by_key(Value::to_string);
        }
        value.to_string()
    }

    fn replace(&mut self, value: &mut Value) {
        match value {
            Value::String(text) if Uuid::parse_str(text).is_ok() => *text = self.text(text),
            // Milliseconds since the epoch.
            Value::Number(number) if number.as_i64().is_some_and(|number| number > 1 << 40) => {
                *value = Value::from("time");
            }
            Value::Array(items) => items.iter_mut().for_each(|item| self.replace(item)),
            Value::Object(fields) => {
                let mut replaced = Map::new();
                for (key, mut field) in take(fields) {
                    // Task public IDs are random.
                    match &mut field {
                        Value::String(text) if key == "target_public_id" => *text = self.text(text),
                        _ => self.replace(&mut field),
                    }
                    replaced.insert(key, field);
                }
                *fields = replaced;
            }
            _ => {}
        }
    }
}
