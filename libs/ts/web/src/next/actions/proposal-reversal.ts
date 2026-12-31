import "server-only";

import { writeKeyOutcome } from "../../api/inbox-decisions";
import {
  matchesProposalNotMe,
  type ProposalNotMe,
} from "../../api/proposal-decision";
import type { NotMe } from "../../api/requests";
import { call } from "../../server/caller";

export async function proposalReversalTarget({
  namespace,
  request,
  phase,
  key,
  target,
  current,
}: {
  namespace: string;
  request: string;
  phase: "preview" | "confirm" | "hold" | "undo";
  key: string;
  target: NotMe;
  current: ProposalNotMe | undefined;
}): Promise<ProposalNotMe | undefined> {
  const hold = phase === "hold" || phase === "undo";
  if (target.state !== (phase === "undo" ? "held" : "available")) return;
  if (target.operation === "not_me_knowledge") {
    if (target.version === undefined || hold) return;
  } else if (
    target.operation !== "not_me_request" ||
    target.request.id !== request ||
    (target.mode === "hold") !== hold
  )
    return;
  if (matchesProposalNotMe(current, target)) return target;
  if (phase === "preview") return;

  // A missing key is closed. The write endpoint matches the payload before replaying an accepted key.
  const outcome = await call(writeKeyOutcome, { namespace, write_key: key });
  if (
    outcome.namespace_id === namespace &&
    outcome.key === key &&
    outcome.state === "accepted"
  )
    return target;
}
