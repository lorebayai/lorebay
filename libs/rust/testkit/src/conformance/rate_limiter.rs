/// Expands to `mod rate_limiter_conformance`, the scenarios every rate limiter store passes.
/// `$make` is an `async fn(Arc<dyn Clock>) -> anyhow::Result<([Arc<dyn RateLimitStore>; 2], _)>`:
/// two processes' stores on that clock, one shared value unless it offers `shared`, and a value
/// that keeps their backend for the scenario.
#[macro_export]
macro_rules! conformance_rate_limiter {
    ($make:ident) => {
        mod rate_limiter_conformance {
            use ::std::num::NonZeroU32;
            use ::std::sync::{Arc, Mutex, PoisonError};
            use ::std::time::{Duration, SystemTime, UNIX_EPOCH};

            use ::anyhow::{Context as _, Result};
            use ::futures_util::future::join_all;
            use ::lorebay_http::{AttemptLimit, Decision, DoublingWait, RateLimitStore};
            use ::lorebay_types::Clock;

            use super::$make;

            const KEY: &str = "sign-in:alice";
            const START: Duration = Duration::from_secs(1_800_000_000);

            struct ManualClock(Mutex<SystemTime>);

            impl ManualClock {
                fn advance(&self, by: Duration) {
                    *self.0.lock().unwrap_or_else(PoisonError::into_inner) += by;
                }
            }

            impl Clock for ManualClock {
                fn now(&self) -> SystemTime {
                    *self.0.lock().unwrap_or_else(PoisonError::into_inner)
                }
            }

            #[::tokio::test]
            async fn hit_limits_key_past_its_attempts() -> Result<()> {
                let clock = clock();
                let ([store, _], _backend) = $make(clock.clone()).await?;
                let window = Duration::from_secs(60);
                let limit = limit(3)?;

                for _ in 0..3 {
                    assert_hit(&*store, window, &limit, Decision::Allowed).await?;
                }
                assert_hit(&*store, window, &limit, limited(window)).await?;
                assert_eq!(
                    store.check(KEY).await?,
                    limited(window),
                    "a rejected fixed-window hit waits until the window ends"
                );
                clock.advance(window);
                assert_eq!(store.check(KEY).await?, Decision::Allowed);
                assert_hit(&*store, window, &limit, Decision::Allowed).await
            }

            #[::tokio::test]
            async fn hit_starts_fresh_when_shorter_fixed_window_has_elapsed() -> Result<()> {
                let clock = clock();
                let ([store, _], _backend) = $make(clock.clone()).await?;
                let original = Duration::from_secs(60);
                let shorter = Duration::from_secs(5);
                let limit = limit(1)?;
                assert_hit(&*store, original, &limit, Decision::Allowed).await?;
                assert_hit(&*store, original, &limit, limited(original)).await?;

                clock.advance(Duration::from_secs(10));

                assert_hit(&*store, shorter, &limit, Decision::Allowed).await?;
                assert_hit(&*store, shorter, &limit, limited(shorter)).await
            }

            #[::tokio::test]
            async fn hit_doubles_wait_up_to_cap() -> Result<()> {
                let clock = clock();
                let ([store, _], _backend) = $make(clock.clone()).await?;
                let window = Duration::from_secs(900);
                let limit = doubling_limit(Duration::from_secs(4))?;

                assert_hit(&*store, window, &limit, Decision::Allowed).await?;
                for seconds in [1, 2, 4, 4] {
                    let wait = Duration::from_secs(seconds);
                    assert_hit(&*store, window, &limit, limited(wait)).await?;
                    clock.advance(wait);
                }
                Ok(())
            }

            #[::tokio::test]
            async fn hit_keeps_doubling_across_window_end() -> Result<()> {
                let clock = clock();
                let ([store, _], _backend) = $make(clock.clone()).await?;
                let window = Duration::from_secs(10);
                let limit = doubling_limit(Duration::from_hours(1))?;

                assert_hit(&*store, window, &limit, Decision::Allowed).await?;
                assert_hit(&*store, window, &limit, limited(Duration::from_secs(1))).await?;
                clock.advance(Duration::from_millis(10_500));
                assert_hit(&*store, window, &limit, limited(Duration::from_secs(2))).await?;
                clock.advance(Duration::from_millis(12_500));
                assert_hit(&*store, window, &limit, Decision::Allowed).await
            }

            #[::tokio::test]
            async fn check_counts_nothing_and_reset_clears_key() -> Result<()> {
                let ([store, _], _backend) = $make(clock()).await?;
                let window = Duration::from_secs(60);
                let limit = limit(1)?;

                for _ in 0..5 {
                    let checked = store.check(KEY).await?;
                    assert_eq!(checked, Decision::Allowed, "checks do not start a wait");
                }
                assert_hit(&*store, window, &limit, Decision::Allowed).await?;
                assert_hit(&*store, window, &limit, limited(window)).await?;
                store.reset(KEY).await?;
                let checked = store.check(KEY).await?;
                assert_eq!(checked, Decision::Allowed, "reset clears the active wait");
                assert_hit(&*store, window, &limit, Decision::Allowed).await
            }

            #[::tokio::test]
            async fn hit_shares_counts_between_processes() -> Result<()> {
                let ([first, second], _backend) = $make(clock()).await?;
                let window = Duration::from_secs(60);
                let limit = limit(10)?;
                assert_eq!(
                    first.capabilities().shared,
                    !Arc::ptr_eq(&first, &second),
                    "the set runs two processes exactly where the store offers shared"
                );

                let hits = (0..5).flat_map(|_| {
                    [
                        first.hit(KEY, window, &limit),
                        second.hit(KEY, window, &limit),
                    ]
                });
                for decision in join_all(hits).await {
                    let decision = decision?;
                    assert_eq!(
                        decision,
                        Decision::Allowed,
                        "both processes draw from one allowance"
                    );
                }

                assert_hit(&*second, window, &limit, limited(window)).await?;
                assert_eq!(
                    first.check(KEY).await?,
                    limited(window),
                    "either process sees a wait the other started"
                );
                Ok(())
            }

            async fn assert_hit(
                store: &dyn RateLimitStore,
                window: Duration,
                limit: &AttemptLimit,
                decision: Decision,
            ) -> Result<()> {
                assert_eq!(
                    store.hit(KEY, window, limit).await?,
                    decision,
                    "the attempt count decides the attempt and its wait"
                );
                Ok(())
            }

            fn clock() -> Arc<ManualClock> {
                Arc::new(ManualClock(Mutex::new(UNIX_EPOCH + START)))
            }

            fn doubling_limit(cap: Duration) -> Result<AttemptLimit> {
                let wait = DoublingWait::builder()
                    .first(Duration::from_secs(1))
                    .cap(cap)
                    .build();
                Ok(AttemptLimit::builder()
                    .attempts(attempts(2)?)
                    .wait(Some(wait))
                    .build())
            }

            fn attempts(count: u32) -> Result<NonZeroU32> {
                NonZeroU32::new(count).context("a limit permits at least one attempt")
            }

            fn limit(count: u32) -> Result<AttemptLimit> {
                Ok(AttemptLimit::builder().attempts(attempts(count)?).build())
            }

            fn limited(retry_after: Duration) -> Decision {
                Decision::Limited { retry_after }
            }
        }
    };
}
