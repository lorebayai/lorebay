mod knowledge;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime};
use std::{env, fs};

use chrono::{DateTime, FixedOffset};
use lorebay_core::{
    Caller, LibraryState, RemovalConfirmation, SpaceRole, add_space_member, get_personal_context,
};
use lorebay_database::{Database as RuntimeDatabase, DatabaseOptions};
use lorebay_jobs::{InProcessLeases, JobLeases, JobRunner, ProcessRole, RunnerSettings};
use lorebay_storage::Settings as StorageSettings;
use lorebay_storage::{
    DeletionLate, Erasure, ErasureCause, ErasureParts, ErasureRegistry, PurgeClass, PurgeJob,
    Scope, ScopeKind, covering_tombstones, erase, journal_entry, reapply_journal,
};
use opentelemetry::metrics::MeterProvider;
use opentelemetry_sdk::metrics::SdkMeterProvider;
use sea_orm::sea_query::{Alias, Asterisk, Expr, ExprTrait, Query, SelectStatement};
use sea_orm::{ConnectionTrait, DatabaseConnection, TransactionTrait, TryGetable};
use tokio::time::sleep;
use uuid::Uuid;

use super::Harness;
use crate::agent_file_stores::support::FixedClock;
use crate::helpers::{
    Fixture, Gates, JournalingBlobStore, Pc, PersonalContextErasure, SPACE, TestCallerResolver,
    admit, mk_space, org_member, pc_err, rm_person, state as build_state, uid, with_sqlite,
};

#[tokio::test]
async fn backup_restore_reisolates_and_purges_retired_personal_context() {
    if env::var("LOREBAY_TEST_DATABASE").as_deref() != Ok("postgres") {
        with_sqlite(async |f, _| scenario_reisolate_and_purge(f).await).await;
    }
}

#[tokio::test]
async fn backup_restore_purge_preserves_newer_and_sibling_personal_context() {
    if env::var("LOREBAY_TEST_DATABASE").as_deref() != Ok("postgres") {
        with_sqlite(async |f, _| scenario_preserve_newer_and_sibling(f).await).await;
    }
}

#[tokio::test]
async fn backup_restore_replay_is_idempotent_and_honors_account_tombstones() {
    if env::var("LOREBAY_TEST_DATABASE").as_deref() != Ok("postgres") {
        with_sqlite(async |f, _| scenario_idempotent_and_account_tombstone(f).await).await;
    }
}

struct Snaps {
    dir: PathBuf,
    seq: usize,
    blobs: Arc<JournalingBlobStore>,
    reg: ErasureRegistry,
    res: Arc<TestCallerResolver>,
}

impl Drop for Snaps {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

impl Snaps {
    fn setup(fix: &Fixture) -> (Harness, Self) {
        let h = Harness::from(fix, false);
        let dir = env::temp_dir().join(format!("lorebay-pc-br-{}", Uuid::now_v7()));
        fs::create_dir_all(&dir).unwrap();
        let blobs = Arc::new(JournalingBlobStore::default());
        fix.personal_context_erasure
            .attach_journal(fix.runtime.clone(), blobs.clone());
        let (reg, res) = (fix.registry.clone(), h.resolver.clone());
        let snaps = Self {
            dir,
            seq: 0,
            blobs,
            reg,
            res,
        };
        (h, snaps)
    }

    #[expect(clippy::disallowed_methods, reason = "create atomic SQLite snapshot")]
    async fn take(&mut self, db: &DatabaseConnection) -> (RuntimeDatabase, LibraryState) {
        self.seq += 1;
        let path = self.dir.join(format!("snap-{}.db", self.seq));
        let esc = path.to_string_lossy().replace('\'', "''");
        let sql = format!("VACUUM INTO '{esc}'");
        db.execute_unprepared(&sql).await.unwrap();
        let u = format!("sqlite://{}?mode=rwc", path.display());
        let opt = DatabaseOptions::from_url(u.into()).unwrap();
        let rt = RuntimeDatabase::connect(&opt).await.unwrap();
        let er = Arc::new(PersonalContextErasure::new(self.reg.clone()));
        er.attach_journal(rt.clone(), self.blobs.clone());
        let g = Gates {
            caller: Some(self.res.clone()),
            personal_context_erasure: Some(er),
            ..Gates::default()
        };
        let st = build_state(rt.connection().clone(), g);
        (rt, st)
    }

    async fn replay(&self, rt: &RuntimeDatabase) -> u64 {
        let b = self.blobs.as_ref();
        reapply_journal(rt, b, &self.reg).await.unwrap()
    }

    async fn drain(&self, rt: &RuntimeDatabase) {
        let clk = Arc::new(FixedClock(SystemTime::now() + Duration::from_secs(7200)));
        let m = SdkMeterProvider::default().meter("t");
        let job = Arc::new(PurgeJob::new(
            self.blobs.clone(),
            self.reg.clone(),
            clk,
            m,
            (&StorageSettings::default(), DeletionLate::default()),
        ));
        let ls = Arc::new(InProcessLeases::default()) as Arc<dyn JobLeases>;
        let roles = vec![ProcessRole::Work];
        let b = RunnerSettings::builder()
            .parts(Arc::default())
            .database(rt.clone());
        let cfg = b.leases(ls).roles(roles).build();
        let run = JobRunner::start(cfg, vec![job]).await.unwrap();
        for _ in 0..500 {
            if rows(rt, "purge_rows", Some("done_at")).await == 0 {
                break;
            }
            sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(rows(rt, "purge_rows", Some("done_at")).await, 0);
        run.stop().await;
    }
}

async fn q_col<T: TryGetable>(rt: &RuntimeDatabase, q: &SelectStatement) -> T {
    let row = rt.connection().query_one(q).await.unwrap().unwrap();
    row.try_get_by_index(0).unwrap()
}

async fn rows(rt: &RuntimeDatabase, tbl: &str, col: Option<&str>) -> i64 {
    let c = Expr::col(Asterisk).count();
    let mut q = Query::select().expr(c).from(Alias::new(tbl)).to_owned();
    if let Some(c) = col {
        q.and_where(Expr::col(Alias::new(c)).is_null());
    }
    q_col(rt, &q).await
}

async fn updated_at(rt: &RuntimeDatabase, pid: &str) -> String {
    let c = Alias::new("updated_at");
    let mut q = Query::select()
        .column(c)
        .from(Alias::new("member"))
        .to_owned();
    q.and_where(Expr::col(Alias::new("account_id")).eq(uid(pid)));
    q.and_where(Expr::col(Alias::new("agent_id")).is_null());
    q_col::<DateTime<FixedOffset>>(rt, &q).await.to_rfc3339()
}

async fn seed(pc: Pc<'_>, c: &Caller, text: &str) -> String {
    let rev = pc.get(c).await.revision;
    pc.set(c, &rev, text).await.unwrap().revision
}

async fn scenario_reisolate_and_purge(fix: &Fixture) {
    fix.space().await;
    let (h, mut snaps) = Snaps::setup(fix);
    let (s, p, a) = (&h.state, &h.person, &h.agent);
    admit(s, a, SPACE).await;
    let live = Pc(s, SPACE);
    let rev = seed(live, p, "Live base").await;

    let p1 = live.prop(a, &rev, "Decline me").await.unwrap();
    let (rt1, st1) = snaps.take(&fix.database).await;
    live.no(p, &rev, &p1.proposal.id).await.unwrap();
    assert_eq!(snaps.replay(&rt1).await, 1);
    let r1 = Pc(&st1, SPACE);
    let g1 = r1.get(p).await;
    assert_eq!(g1.text.as_deref(), Some("Live base"));
    assert_eq!(g1.proposals, Some(vec![]));
    pc_err(r1.ok(p, &rev, &p1.proposal.id), "not_found.generic").await;
    assert_eq!(rows(&rt1, "space_personal_context_proposal", None).await, 0);
    let p1_new = r1.prop(a, &rev, "Re-proposed after decline").await.unwrap();
    snaps.drain(&rt1).await;
    assert_eq!(rows(&rt1, "space_personal_context_proposal", None).await, 1);
    assert_eq!(r1.get(p).await.proposals.unwrap()[0].id, p1_new.proposal.id);

    let p2 = live.prop(a, &rev, "Approve me").await.unwrap();
    let (rt2, st2) = snaps.take(&fix.database).await;
    let before = updated_at(&rt2, &p.person_id).await;
    let ok = live.ok(p, &rev, &p2.proposal.id).await.unwrap();
    assert!(snaps.replay(&rt2).await >= 1);
    assert_eq!(updated_at(&rt2, &p.person_id).await, before);
    let g2 = Pc(&st2, SPACE).get(p).await;
    assert!(g2.text.is_none() && g2.proposals == Some(vec![]));
    snaps.drain(&rt2).await;
    assert_eq!(rows(&rt2, "space_personal_context", None).await, 0);
    assert_eq!(rows(&rt2, "space_personal_context_proposal", None).await, 0);

    let s2 = mk_space(s, p, "second-space").await;
    let (ben, bid) = org_member(s, &h.resolver, p, "ben", &[SPACE, &s2]).await;
    let (carol, cid) = org_member(s, &h.resolver, p, "carol", &[SPACE]).await;
    seed(Pc(s, SPACE), &ben, "Ben S1").await;
    seed(Pc(s, &s2), &ben, "Ben S2").await;
    let c_rev = seed(Pc(s, SPACE), &carol, "Carol S1").await;

    let (rt, st) = snaps.take(&fix.database).await;
    let (cf, who) = (RemovalConfirmation::Confirmed, ("carol", Some(uid(&cid))));
    live.del(p, &ok.revision).await.unwrap();
    rm_person(s, &p.tenant_id, &bid).await.unwrap();
    live.rm(p, who, cf).await.unwrap();

    assert!(snaps.replay(&rt).await >= 3);
    for (who, sp) in [(p, SPACE), (&ben, SPACE), (&ben, &s2), (&carol, SPACE)] {
        assert_eq!(Pc(&st, sp).get(who).await.text, None);
    }
    let pc = Pc(&st, SPACE);
    let f = pc.set(&carol, &c_rev, "Stale");
    pc_err(f, "knowledge.context_changed").await;
    snaps.drain(&rt).await;
    assert_eq!(rows(&rt, "space_personal_context", None).await, 0);
}

async fn scenario_preserve_newer_and_sibling(fix: &Fixture) {
    fix.space().await;
    let (h, mut snaps) = Snaps::setup(fix);
    let (s, p, a) = (&h.state, &h.person, &h.agent);
    let live = Pc(s, SPACE);
    admit(s, a, SPACE).await;
    let (ben, bid) = org_member(s, &h.resolver, p, "ben", &[SPACE]).await;
    let ba = super::admit_bot(fix, &h, &ben, "ben-bot").await;
    let ar = seed(live, p, "Ana old").await;
    let br = seed(live, &ben, "Ben sibling").await;
    live.prop(a, &ar, "Ana old prop").await.unwrap();
    let (rt, st) = snaps.take(&fix.database).await;
    live.set(p, &ar, "Ana new").await.unwrap();

    assert!(snaps.replay(&rt).await >= 1);
    let r = Pc(&st, SPACE);
    let rep = r.get(p).await;
    assert_eq!(rep.text, None);
    r.set(p, &rep.revision, "Ana fresh").await.unwrap();
    snaps.drain(&rt).await;
    assert_eq!(r.get(p).await.text.as_deref(), Some("Ana fresh"));
    let b = r.get(&ben).await;
    assert_eq!(b.text.as_deref(), Some("Ben sibling"));
    assert_eq!(b.revision, br);

    live.prop(&ba, &br, "Ben old prop").await.unwrap();
    let (rt2, st2) = snaps.take(&fix.database).await;
    live.rm(p, ("ben", Some(uid(&bid))), RemovalConfirmation::Confirmed)
        .await
        .unwrap();
    assert!(snaps.replay(&rt2).await >= 1);
    add_space_member(&st2, p, SPACE, "ben", SpaceRole::Contributor)
        .await
        .unwrap();
    let r2 = Pc(&st2, SPACE);
    let rj = r2.get(&ben).await;
    r2.set(&ben, &rj.revision, "Ben rejoined").await.unwrap();
    snaps.drain(&rt2).await;
    assert_eq!(rows(&rt2, "space_personal_context_proposal", None).await, 0);
    assert_eq!(r2.get(&ben).await.text.as_deref(), Some("Ben rejoined"));
}

async fn scenario_idempotent_and_account_tombstone(fix: &Fixture) {
    fix.space().await;
    let (h, mut snaps) = Snaps::setup(fix);
    let (s, p) = (&h.state, &h.person);
    let rev = seed(Pc(s, SPACE), p, "Before edit").await;
    let (rt, st) = snaps.take(&fix.database).await;
    Pc(s, SPACE).set(p, &rev, "After edit").await.unwrap();
    assert_eq!((snaps.replay(&rt).await, snaps.replay(&rt).await), (1, 0));
    let scope = |kind, id| Scope { kind, id };
    let sc = [scope(ScopeKind::PersonalContext, uid(&rev))];
    let ts = covering_tombstones(rt.connection(), &sc).await.unwrap();
    assert_eq!(ts.len(), 1);

    let aid = Uuid::now_v7();
    let tx = rt.connection().begin().await.unwrap();
    let b = Erasure::builder().scope(scope(ScopeKind::Account, aid));
    let b = b
        .tenant_id(None)
        .space_id(None)
        .cause(ErasureCause::Deletion);
    let er = b.class(PurgeClass::Hour).build();
    let parts = ErasureParts::new();
    let rec = erase(&tx, &fix.registry, &[er], &parts).await.unwrap();
    tx.commit().await.unwrap();
    let blobs = snaps.blobs.as_ref();
    journal_entry(&rt, blobs, StorageSettings::default().storage_timeout, &rec)
        .await
        .unwrap();
    let mut c = p.clone();
    c.account_id = Some(aid.to_string());
    let f = get_personal_context(&st, &c, SPACE);
    pc_err(f, "not_found.generic").await;
}
