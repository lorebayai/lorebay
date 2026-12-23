/** The refusals that end a recovery's proof, so only a new link goes on. */
export const endedRecovery = new Set([
  "session.fresh_sign_in_required",
  "session.provider_sign_in_required",
]);
