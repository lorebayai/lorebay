/** The refusals that end a recovery's proof, so only a new link goes on. */
export const endedRecovery = new Set([
  "auth.unauthorized",
  "session.ended",
  "session.fresh_sign_in_required",
  "session.provider_sign_in_required",
]);

/** The refusals of a recovery or sign-up link that expired or was used already. */
export const deadLink = new Set(["not_found.generic", "sign_in.failed"]);
