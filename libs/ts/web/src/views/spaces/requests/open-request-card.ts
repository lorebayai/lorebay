export type ClosedRequestReason = "withdrawn" | "stale" | "resolved";

export type ClosedRequestState = {
  id: string;
  reason: ClosedRequestReason;
  /** Only populated when the server explicitly names who closed the request. */
  by?: string;
};

/** Maps only confirmed unsent closure codes; omits request.already_decided. */
export function closedReasonFromCode(
  code: string | undefined,
): ClosedRequestReason | undefined {
  if (code === "request.already_withdrawn") return "withdrawn";
  if (code === "request.already_stale") return "stale";
  return undefined;
}

export function isKnownUnsentClosure(code: string | undefined): boolean {
  return closedReasonFromCode(code) !== undefined;
}

export function closedRequestMessage(
  closed: ClosedRequestState,
  copy: {
    withdrawnBy: (by: string) => string;
    withdrawn: string;
    stale: string;
    resolved: string;
  },
): string {
  if (closed.reason === "withdrawn") {
    return closed.by ? copy.withdrawnBy(closed.by) : copy.withdrawn;
  }
  if (closed.reason === "stale") return copy.stale;
  return copy.resolved;
}
