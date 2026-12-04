use std::num::NonZeroU32;
use std::time::Duration;

use futures_util::future::join_all;
use lorebay_http::{
    AttemptLimit, DatabaseRateLimitStore, Decision, DoublingWait, MemoryRateLimitStore,
    RateLimitStore,
};

use crate::helpers::{RateLimitDatabase, rate_limit_database};

#[tokio::test]
async fn hit_limits_key_past_its_attempts() {
    let fixture = rate_limit_database().await;
    let window = Duration::from_secs(60);
    let limit = AttemptLimit::builder().attempts(attempts(3)).build();
    for store in stores(&fixture).await {
        for _ in 0..3 {
            assert_hit(store.as_ref(), window, &limit, Decision::Allowed).await;
        }
        assert_hit(store.as_ref(), window, &limit, limited(window)).await;
        assert_eq!(
            store
                .check(KEY)
                .await
                .expect("checks can read an active wait"),
            limited(window),
            "a rejected fixed-window hit waits until the window ends"
        );
        fixture.clock.advance(window);
        assert_hit(store.as_ref(), window, &limit, Decision::Allowed).await;
    }
}

#[tokio::test]
async fn hit_starts_fresh_when_shorter_fixed_window_has_elapsed() {
    let fixture = rate_limit_database().await;
    let original_window = Duration::from_secs(60);
    let shorter_window = Duration::from_secs(5);
    let limit = AttemptLimit::builder().attempts(attempts(1)).build();
    let stores = stores(&fixture).await;
    for store in &stores {
        assert_hit(store.as_ref(), original_window, &limit, Decision::Allowed).await;
        assert_hit(
            store.as_ref(),
            original_window,
            &limit,
            limited(original_window),
        )
        .await;
    }

    fixture.clock.advance(Duration::from_secs(10));
    let decisions = join_all(
        stores
            .iter()
            .map(|store| store.hit(KEY, shorter_window, &limit)),
    )
    .await;
    assert_eq!(
        decisions
            .into_iter()
            .map(|decision| decision.map_err(|error| error.to_string()))
            .collect::<Vec<_>>(),
        [Ok(Decision::Allowed), Ok(Decision::Allowed)],
        "both stores restore the allowance when the shortened window has elapsed"
    );
    for store in &stores {
        assert_hit(
            store.as_ref(),
            shorter_window,
            &limit,
            limited(shorter_window),
        )
        .await;
    }
}

#[tokio::test]
async fn hit_doubles_wait_up_to_cap() {
    let fixture = rate_limit_database().await;
    let window = Duration::from_secs(900);
    let limit = doubling_limit(Duration::from_secs(4));
    for store in stores(&fixture).await {
        assert_hit(store.as_ref(), window, &limit, Decision::Allowed).await;
        for seconds in [1, 2, 4, 4] {
            let wait = Duration::from_secs(seconds);
            assert_hit(store.as_ref(), window, &limit, limited(wait)).await;
            fixture.clock.advance(wait);
        }
    }
}

#[tokio::test]
async fn hit_keeps_doubling_across_window_end() {
    let fixture = rate_limit_database().await;
    let window = Duration::from_secs(10);
    let limit = doubling_limit(Duration::from_hours(1));
    for store in stores(&fixture).await {
        assert_hit(store.as_ref(), window, &limit, Decision::Allowed).await;
        assert_hit(
            store.as_ref(),
            window,
            &limit,
            limited(Duration::from_secs(1)),
        )
        .await;
        fixture.clock.advance(Duration::from_millis(10_500));
        assert_hit(
            store.as_ref(),
            window,
            &limit,
            limited(Duration::from_secs(2)),
        )
        .await;
        fixture.clock.advance(Duration::from_millis(12_500));
        assert_hit(store.as_ref(), window, &limit, Decision::Allowed).await;
    }
}

#[tokio::test]
async fn check_counts_nothing_and_reset_clears_key() {
    let fixture = rate_limit_database().await;
    let window = Duration::from_secs(60);
    let limit = AttemptLimit::builder().attempts(attempts(1)).build();
    for store in stores(&fixture).await {
        for _ in 0..5 {
            assert_eq!(
                store.check(KEY).await.expect("checks accept an unused key"),
                Decision::Allowed,
                "checks do not start a wait"
            );
        }
        assert_hit(store.as_ref(), window, &limit, Decision::Allowed).await;
        assert_hit(store.as_ref(), window, &limit, limited(window)).await;
        store.reset(KEY).await.expect("a blocked key can be reset");
        assert_eq!(
            store.check(KEY).await.expect("checks accept a reset key"),
            Decision::Allowed,
            "reset clears the active wait"
        );
        assert_hit(store.as_ref(), window, &limit, Decision::Allowed).await;
    }
}

#[tokio::test]
async fn database_store_shares_counts_between_processes() {
    let fixture = rate_limit_database().await;
    let first = DatabaseRateLimitStore::new(fixture.connect().await, fixture.clock.clone());
    let second = DatabaseRateLimitStore::new(fixture.connect().await, fixture.clock.clone());
    let memory = MemoryRateLimitStore::new(fixture.clock.clone());
    let window = Duration::from_secs(60);
    let limit = AttemptLimit::builder().attempts(attempts(10)).build();
    assert!(first.capabilities().shared && second.capabilities().shared);
    assert!(!memory.capabilities().shared);
    let hits = (0..5).flat_map(|_| {
        [
            first.hit(KEY, window, &limit),
            second.hit(KEY, window, &limit),
        ]
    });
    for hit in join_all(hits).await {
        assert_eq!(
            hit.expect("concurrent attempts can update the same key"),
            Decision::Allowed,
            "both stores draw from the same allowance"
        );
    }
    assert_hit(&second, window, &limit, limited(window)).await;
    assert_eq!(
        first
            .check(KEY)
            .await
            .expect("the first store can read the shared wait"),
        limited(window),
        "either store sees a wait started by the other"
    );
}

const KEY: &str = "sign-in:alice";

async fn stores(fixture: &RateLimitDatabase) -> [Box<dyn RateLimitStore>; 2] {
    [
        Box::new(MemoryRateLimitStore::new(fixture.clock.clone())),
        Box::new(DatabaseRateLimitStore::new(
            fixture.connect().await,
            fixture.clock.clone(),
        )),
    ]
}

#[expect(
    clippy::expect_used,
    reason = "a zero threshold invalidates the scenario"
)]
fn attempts(count: u32) -> NonZeroU32 {
    NonZeroU32::new(count).expect("a limit must permit at least one attempt")
}

fn doubling_limit(cap: Duration) -> AttemptLimit {
    AttemptLimit::builder()
        .attempts(attempts(2))
        .wait(Some(
            DoublingWait::builder()
                .first(Duration::from_secs(1))
                .cap(cap)
                .build(),
        ))
        .build()
}

fn limited(retry_after: Duration) -> Decision {
    Decision::Limited { retry_after }
}

#[expect(clippy::expect_used, reason = "a count must produce a decision")]
async fn assert_hit(
    store: &dyn RateLimitStore,
    window: Duration,
    limit: &AttemptLimit,
    decision: Decision,
) {
    assert_eq!(
        store
            .hit(KEY, window, limit)
            .await
            .expect("the store can count this attempt"),
        decision,
        "the attempt count determines the decision and retry delay"
    );
}
