import type { Translate } from "@lorebay/ui/messages";
import { knowledgeErasure } from "../api/requests";
import { agentName } from "../agent-name";
import type { PersonRequestDetail } from "../api/requests";

type RequestAsker = Pick<
  PersonRequestDetail,
  "asker" | "requested_by" | "requester_agent_name"
>;

export function requestAskerName(
  t: Translate,
  request: RequestAsker,
  reader?: string,
) {
  const name = request.requester_agent_name;
  const sponsor =
    request.asker?.kind === "agent" ? request.asker.sponsor : undefined;
  // Titles and lists stay bare; the request page marks the line that names the asker.
  const bare = sponsor && { id: sponsor.id, name: sponsor.name };
  return name ? agentName(t, name, bare, reader) : request.requested_by;
}

/** Counts the Knowledge changes left to decide, or every change once none is. */
export function knowledgeChangeCount(proposals: readonly unknown[]) {
  const open = proposals.filter(
    (proposal) =>
      typeof proposal === "object" &&
      proposal !== null &&
      "status" in proposal &&
      proposal.status === "pending",
  );
  return open.length || proposals.length;
}

/** Names a Knowledge Proposal request by its readable target's path, or a batch by its source task title or, with none, its asker. */
export function knowledgeProposalName(
  t: Translate,
  request: RequestAsker & {
    target: { path: string } | null;
    proposals: readonly unknown[];
    words?: object | null;
    task: { key: string; title?: string } | null;
  },
  reader?: string,
): string {
  const erasedAt =
    request.words && "erased_at" in request.words
      ? request.words.erased_at
      : undefined;
  if (request.proposals.length === 0 && typeof erasedAt === "string")
    return erasedKnowledgeName(t, erasedAt);
  const first = request.proposals[0];
  if (
    request.proposals.length === 1 &&
    first &&
    typeof first === "object" &&
    "erased" in first
  ) {
    const erased = knowledgeErasure.safeParse(first.erased);
    if (erased.success) return erasedProposalName(t, erased.data);
  }
  if (request.target)
    return t("web.requests.name.knowledgeTarget", {
      path: request.target.path,
    });
  const count = knowledgeChangeCount(request.proposals);
  if (request.task?.title)
    return t("web.requests.name.knowledgeChangesFrom", {
      count,
      title: request.task.title,
    });
  const name = requestAskerName(t, request, reader);
  return t("web.requests.name.proposes", { name, count });
}

/** Names a Question or an Approval by its asker, as a request with no target is named. */
export function askedName(
  t: Translate,
  request: RequestAsker & { kind: string },
  reader?: string,
): string | undefined {
  if (request.kind !== "question" && request.kind !== "approval") return;
  return t("web.requests.name.asked", {
    name: requestAskerName(t, request, reader),
    kind: request.kind,
  });
}

/** Names an agent's join request, with the space when it has one. */
export function agentJoinName(
  t: Translate,
  request: RequestAsker & { space: { name: string } | null },
  reader?: string,
): string {
  const name = requestAskerName(t, request, reader);
  return request.space
    ? t("web.requests.name.joinSpace", { name, space: request.space.name })
    : t("web.requests.name.join", { name });
}

/** True when a request read represents a space-lead agent join approval. */
export function isAgentJoinRequest(request: {
  agent_join?: { state: string };
  decisions: readonly { operation: string }[];
  resolution?: { decision: string } | null;
}): boolean {
  return (
    Boolean(request.agent_join) ||
    request.decisions.some(
      ({ operation }) =>
        operation === "ok_agent" || operation === "decline_agent",
    ) ||
    request.resolution?.decision === "ok_agent" ||
    request.resolution?.decision === "decline_agent"
  );
}

export function erasedKnowledgeName(t: Translate, at: string): string {
  return t("web.requests.name.erased", { date: new Date(at) });
}

export function erasedProposalName(
  t: Translate,
  erased: { at: string; by?: { name: string } },
): string {
  const date = new Date(erased.at);
  return erased.by
    ? t("web.requests.name.erasedProposal", { name: erased.by.name, date })
    : t("web.requests.name.erasedProposalUnknown", { date });
}
