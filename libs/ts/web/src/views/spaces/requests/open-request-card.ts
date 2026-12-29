export type ClosedRequestReason = "withdrawn" | "stale" | "resolved";

export type ClosedRequestState = {
  id: string;
  reason: ClosedRequestReason;
  /** Whether the user's words are confirmed unsent (false when delivery may have arrived). */
  unsent: boolean;
  /** Which editor's draft was active when the request closed. */
  kind?: "answer" | "decline";
  /** Only populated when the server explicitly names who closed the request. */
  by?: string;
};

/** Maps confirmed closure codes to a read-only card reason. */
export function closedReasonFromCode(
  code: string | undefined,
): ClosedRequestReason | undefined {
  if (code === "request.already_withdrawn") return "withdrawn";
  if (code === "request.already_stale") return "stale";
  if (code === "request.already_decided") return "resolved";
  return undefined;
}

export function closedRequestMessage(
  closed: ClosedRequestState,
  copy: {
    withdrawnBy: (by: string) => string;
    withdrawn: string;
    withdrawnNeutral: string;
    declineWithdrawn: string;
    stale: string;
    declineStale: string;
    resolved: string;
    resolvedNeutral: string;
  },
): string {
  if (closed.reason === "withdrawn") {
    if (closed.by) return copy.withdrawnBy(closed.by);
    if (!closed.unsent) return copy.withdrawnNeutral;
    return closed.kind === "decline" ? copy.declineWithdrawn : copy.withdrawn;
  }
  if (closed.reason === "stale") {
    return closed.kind === "decline" && closed.unsent
      ? copy.declineStale
      : copy.stale;
  }
  return closed.unsent ? copy.resolved : copy.resolvedNeutral;
}
