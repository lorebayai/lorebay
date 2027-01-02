use chrono::{DateTime, TimeDelta, Timelike, Utc};
use lorebay_core::*;
use lorebay_storage::{ErasureCause, Scope as ErasureScope, ScopeKind};
use serde_json::json;
use uuid::Uuid;

use super::offers::{accept, offer};
use super::*;
use crate::catch_up::*;
use crate::helpers::leave_space_confirmed;
use crate::request_reads::RequestReadExt;

#[tokio::test]
async fn list_feed_shows_set_goal_and_accepted_handover_until_opened() {
    databases(async |f| {
        f.space().await;
        let mut ana = member(f, "ana", SpaceRole::Contributor).await;
        ana.channel = Some(ActorChannel::Web);
        ana.account_id = Some(Uuid::now_v7().to_string());
        let dana = member(f, "dana", SpaceRole::Contributor).await;
        let r = Default::default();
        let out = org_member(&f.state, &r, &f.person, "out", &[]).await.0;
        let goal = set(f, &f.person, SPACE, input()).await.unwrap();
        index_goal_events(f, "goal.set", 1).await;
        let (s0, s1, t1) = seen_pair(f);
        let p = goal_feed(&s0, &ana, None, None).await;
        assert_eq!(p.items[0].record.id, goal.id.to_string());
        assert_eq!(p.items[0].lines.len(), 1);
        has_line(&p, &goal, "goal_set", "Set this goal");
        let actor = p.items[0].lines[0].actor.as_ref().unwrap();
        assert_eq!(actor.id.to_string(), f.person.person_id());
        let v = read_seen(&s0, &ana, goal_live(&goal.key)).await;
        assert_eq!(v["by_subkind"]["goal_set"], 1);
        let v = read_seen(&s0, &ana, space_counts()).await;
        assert_eq!(v["by_kind"]["goal_updates"], 1);
        assert!(goal_feed(&s0, &out, None, None).await.items.is_empty());
        let all = SeenRead::Counts {
            space: None,
            spaces: vec![],
            kinds: Default::default(),
            bars: None,
        };
        assert_eq!(read_seen(&s0, &out, all).await["total"], 0);
        open_goal(&s0, &ana, &goal.key, None).await;
        assert_eq!(read_seen(&s0, &ana, goal_live(&goal.key)).await["total"], 0);

        let offered = offer(&f.state, &f.person, &dana, None).await.unwrap();
        index_goal_events(f, "request.created", 1).await;
        let req = offered.waiting[0].expect_full().request.id;
        open_goal(&s0, &ana, &offered.key, Some(req)).await;
        assert_accepted_handover(f, (&s1, &ana, &dana, t1), &goal).await;
    })
    .await;
}

async fn assert_accepted_handover(
    f: &Fixture,
    (s1, ana, dana, t1): (&LibraryState, &Caller, &Caller, DateTime<Utc>),
    goal: &Goal,
) {
    let acc = accept(s1, dana, None).await.unwrap();
    let evs = index_at(f, "request.resolved", 1, t1).await;
    let p = goal_feed(s1, ana, Some(t1), None).await;
    let (to, from) = (&acc.owner.name, &goal.owner.name);
    let msg = format!("G-1 passed to {to} · handed over by {from}");
    let line = has_line(&p, goal, "goal_passed_on", &msg);
    assert_handover_people(line, Some(&goal.owner), Some(&acc.owner));
    assert_eq!(read_seen(s1, ana, goal_live(&goal.key)).await["total"], 1);
    let v = read_seen(s1, ana, space_counts()).await;
    assert_eq!(v["by_kind"]["goal_updates"], 1);
    let ev = evs.iter().find(|e| e.kind == "goal.owner_changed").unwrap();
    for id in [goal.owner.id, acc.owner.id] {
        let scope = ErasureScope {
            kind: ScopeKind::Record,
            id,
        };
        mark(f, ev, scope, ErasureCause::Removal).await;
    }
    let p = goal_feed(s1, ana, Some(t1), None).await;
    let msg = "G-1 passed to Removed · handed over by Removed";
    assert_handover_people(has_line(&p, goal, "goal_passed_on", msg), None, None);
    assert_eq!(read_seen(s1, ana, goal_live(&goal.key)).await["total"], 1);
    open_goal(s1, ana, &goal.key, None).await;
    assert_eq!(read_seen(s1, ana, goal_live(&goal.key)).await["total"], 0);
}

#[tokio::test]
async fn list_feed_groups_goals_passed_on_after_owner_leaves_into_one_space_card() {
    databases(async |f| {
        f.space().await;
        let mut ana = member(f, "ana", SpaceRole::Contributor).await;
        ana.channel = Some(ActorChannel::Web);
        ana.account_id = Some(Uuid::now_v7().to_string());
        let bob = member(f, "bob", SpaceRole::Contributor).await;
        let g1 = set(f, &bob, SPACE, input()).await.unwrap();
        let g2 = set(f, &bob, SPACE, input()).await.unwrap();
        index_goal_events(f, "goal.set", 2).await;
        let (s0, s1, t1) = seen_pair(f);
        open_goal(&s0, &ana, &g1.key, None).await;
        open_goal(&s0, &ana, &g2.key, None).await;
        leave_space_confirmed(&s1, &bob, SPACE, &LeaveRecipients::default())
            .await
            .unwrap();
        index_at(f, "goal.owner_changed", 2, t1).await;
        let p = goal_feed(&s1, &ana, Some(t1), None).await;
        assert_eq!(p.items[0].record.kind, "space");
        assert_eq!((p.items[0].count, p.items[0].lines.len()), (2, 2));
        let got = get_goal(&s1, &ana, SPACE, &g1.key, None).await.unwrap();
        let to = &got.goal.owner.name;
        for g in [&g1, &g2] {
            let msg = format!("{} passed to {to} · {} left the space", g.key, g.owner.name);
            let line = has_line(&p, g, "goal_passed_on", &msg);
            assert_handover_people(line, Some(&g.owner), Some(&got.goal.owner));
        }
        let fp = goal_feed(&s1, &ana, Some(t1), Some(&g1.key)).await;
        assert_eq!(fp.items[0].id, p.items[0].id);
        assert_eq!(fp.items[0].lines.len(), 1);
        let msg = format!("G-1 passed to {to} · {} left the space", g1.owner.name);
        has_line(&fp, &g1, "goal_passed_on", &msg);
        assert_eq!(read_seen(&s1, &ana, goal_live(&g1.key)).await["total"], 1);
        assert_eq!(read_seen(&s1, &ana, goal_live(&g2.key)).await["total"], 1);
        open_goal(&s1, &ana, &g1.key, None).await;
        assert_eq!(read_seen(&s1, &ana, goal_live(&g1.key)).await["total"], 0);
        assert_eq!(read_seen(&s1, &ana, goal_live(&g2.key)).await["total"], 1);
    })
    .await;
}

fn assert_handover_people(line: &FeedLine, from: Option<&PersonRef>, to: Option<&PersonRef>) {
    assert_eq!(
        (
            line.from.as_ref().map(|p| (p.id, p.name.as_str())),
            line.to.as_ref().map(|p| (p.id, p.name.as_str())),
        ),
        (
            from.map(|p| (p.id, p.name.as_str())),
            to.map(|p| (p.id, p.name.as_str())),
        )
    );
}

fn seen_pair(f: &Fixture) -> (LibraryState, LibraryState, DateTime<Utc>) {
    let t0 = Utc::now().with_nanosecond(0).unwrap() + TimeDelta::seconds(1);
    let t1 = t0 + TimeDelta::seconds(1);
    (seen_at(f, t0), seen_at(f, t1), t1)
}

fn has_line<'a>(p: &'a FeedPage, g: &Goal, sub: &str, text: &str) -> &'a FeedLine {
    assert_eq!((p.total, p.items.len()), (1, 1));
    let (c, id) = (&p.items[0], g.id.to_string());
    let matches: Vec<_> = c
        .lines
        .iter()
        .filter(|l| {
            l.counts.contains_key(sub)
                && (c.record.id == id || l.records.iter().any(|r| r.id == id))
        })
        .collect();
    assert_eq!(matches.len(), 1);
    let l = matches[0];
    assert_eq!((l.kind, l.counts[sub], &*l.text), ("goal_state", 1, text));
    assert!(c.lines.iter().all(|l| !l.counts.contains_key("answer")));
    l
}

async fn index_at(f: &Fixture, k: &str, min: usize, at: DateTime<Utc>) -> Vec<Event> {
    let evs = wait_for_events(&f.database, min, |e| e.kind == k)
        .await
        .unwrap();
    for e in evs
        .iter()
        .filter(|e| e.kind == "goal.owner_changed" || e.kind == "request.resolved")
    {
        index_change_at(f, e, at).await.unwrap();
    }
    evs
}

async fn goal_feed(
    s: &LibraryState,
    c: &Caller,
    t: Option<DateTime<Utc>>,
    k: Option<&str>,
) -> FeedPage {
    let mut flt = k.map(goal_filter).unwrap_or_default();
    flt.since = t;
    list_feed(s, c, "team", flt, Default::default())
        .await
        .unwrap()
}

async fn open_goal(s: &LibraryState, c: &Caller, key: &str, request: Option<Uuid>) {
    let body = json!({"kind": "open", "object": {"kind": "goal", "id": key}, "request": request});
    send_mark(s, c, Some(SPACE), body).await.unwrap();
}
