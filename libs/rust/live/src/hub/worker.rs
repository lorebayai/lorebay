use std::future::pending;
use std::sync::{Arc, Weak};

use tokio::task::consume_budget;
use tokio::time::{Instant, sleep_until};
use tracing::warn;
use uuid::Uuid;

use super::presence::Announcements;
use super::{Lifetime, State};
use crate::stream::Mailbox;
use crate::{EndReason, ScopeCheck};

pub(super) struct Worker {
    pub(super) check: Arc<dyn ScopeCheck>,
    pub(super) id: Uuid,
    pub(super) lifetime: Lifetime,
    pub(super) mailbox: Arc<Mailbox>,
    pub(super) presence: Option<Announcements>,
    pub(super) state: Weak<State>,
}

impl Worker {
    pub(super) async fn serve(mut self) {
        let lifetime = self.lifetime.clone();
        let reason = tokio::select! {
            biased;
            reason = lifetime.ended() => reason,
            () = self.run() => Some(EndReason::ScopeLost),
        };
        let Some(reason) = reason else {
            return;
        };
        self.mailbox.push(|queue| queue.end(reason));
        if let Some(state) = self.state.upgrade() {
            state.remove(self.id);
        }
    }

    async fn run(&mut self) {
        loop {
            consume_budget().await;
            let now = Instant::now();
            let renew = self
                .presence
                .as_ref()
                .is_some_and(|presence| presence.due(now));
            let check = self.mailbox.edit(|queue| queue.begin_check(now, renew));
            if let Some(check) = check {
                let scopes = check
                    .targets
                    .iter()
                    .map(|(_, scope)| *scope)
                    .collect::<Vec<_>>();
                let allowed = match self.check.check(&scopes).await {
                    Ok(allowed) if allowed.len() == scopes.len() => Some(allowed),
                    Ok(allowed) => {
                        warn!(
                            expected = scopes.len(),
                            returned = allowed.len(),
                            "live scope check returned the wrong number of answers"
                        );
                        None
                    }
                    Err(cause) => {
                        warn!(%cause, "could not check live scopes");
                        None
                    }
                };
                let completed_at = Instant::now();
                self.mailbox
                    .push(|queue| queue.finish_check(check, allowed, completed_at));
                // Apply the answer to presence before another check can block.
                self.update_presence(completed_at);
                if self.mailbox.edit(|queue| queue.person_lost()) {
                    return;
                }
                continue;
            }

            self.update_presence(now);
            let next_presence = self.presence.as_ref().and_then(Announcements::next);
            let next_check = self.mailbox.edit(|queue| queue.next_check());
            let next = next_check.into_iter().chain(next_presence).min();
            tokio::select! {
                () = self.mailbox.changed.notified() => {}
                () = wait_until(next) => {}
            }
        }
    }

    fn update_presence(&mut self, now: Instant) {
        if let Some(presence) = &mut self.presence {
            let permission = self.mailbox.edit(|queue| queue.presence_permission());
            presence.update(permission, now);
        }
    }
}

pub(super) async fn wait_until(next: Option<Instant>) {
    match next {
        Some(next) => sleep_until(next).await,
        None => pending().await,
    }
}
