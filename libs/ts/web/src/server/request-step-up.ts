import "server-only";

import { getLocale } from "next-intl/server";

import { formats } from "@lorebay/ui/format";
import { getLink } from "../api/keys";
import {
  getPersonRequest,
  type PersonRequestDetail,
  type RequestKnowledgeProposal,
} from "../api/requests";
import { readKnowledgeBatch } from "../next/pages/knowledge-batch";
import { isReleased } from "../capabilities";
import { routePath } from "../routes";
import type {
  RuleStepUpAsker,
  RuleStepUpChange,
  RuleStepUpModel,
} from "../views/spaces/requests/step-up/rule-step-up-model";
import { call } from "./caller";
import { readReleasedSurfaces } from "./discovery";
import { readFrameTimeZone } from "./frame";
import { namesOf } from "./knowledge-review";
import { pageNamespace } from "./namespace";
import { readSpace } from "./space";

export type {
  RuleStepUpAsker,
  RuleStepUpChange,
  RuleStepUpDecidedChange,
  RuleStepUpModel,
  RuleStepUpOpenChange,
  RuleStepUpOpener,
  RuleStepUpUnlistedOpenChange,
} from "../views/spaces/requests/step-up/rule-step-up-model";

const initialsOf = (name: string) =>
  name
    .trim()
    .split(/\s+/)
    .slice(0, 2)
    .map((part) => part[0]?.toUpperCase() ?? "")
    .join("") || "?";

const hasOp = (ops: readonly { operation: string }[], name: string) =>
  ops.some((decision) => decision.operation === name);

function latestDecidedProposalId(
  proposals: readonly RequestKnowledgeProposal[],
): string | undefined {
  let latestMs = -Infinity;
  let winner: string | undefined;
  let tied = false;
  for (const proposal of proposals) {
    if (!proposal.decided_at) continue;
    const ms = Date.parse(proposal.decided_at);
    if (!Number.isFinite(ms)) continue;
    if (ms > latestMs) {
      latestMs = ms;
      winner = proposal.id;
      tied = false;
    } else if (ms === latestMs) {
      tied = true;
    }
  }
  return tied ? undefined : winner;
}

function askerOf(request: PersonRequestDetail): RuleStepUpAsker {
  const asker = request.asker;
  if (asker?.kind === "agent") {
    return {
      kind: "agent",
      id: asker.id,
      name: asker.name,
      sponsorName: request.requested_by,
      harness: asker.vendor?.name,
    };
  }
  if (request.requester_agent_name && request.requester_agent_id) {
    return {
      kind: "agent",
      id: request.requester_agent_id,
      name: request.requester_agent_name,
      sponsorName: request.requested_by,
    };
  }
  const name =
    asker?.kind === "person"
      ? (asker.name ?? request.requested_by)
      : request.requested_by;
  return {
    kind: "person",
    id: asker?.id ?? "",
    name,
    initials: initialsOf(name),
  };
}

export type ResolvedRuleStepUpLink = {
  namespaceId: string;
  namespaceSlug: string;
  spaceId: string;
  spaceSlug: string;
  requestId: string;
};

export async function resolveRuleStepUpLink(
  token: string,
): Promise<ResolvedRuleStepUpLink | undefined> {
  const namespace = await pageNamespace();
  const link = await call(getLink, { namespace: namespace.id, token });
  if (link.kind !== "request" || !link.space) return undefined;
  return {
    namespaceId: link.namespace.id,
    namespaceSlug: link.namespace.slug,
    spaceId: link.space.id,
    spaceSlug: link.space.slug,
    requestId: link.id,
  };
}

function requestAsTitle(proposal: RequestKnowledgeProposal): string {
  const { newName, proposedPath } = namesOf(proposal);
  return newName || proposedPath || proposal.target.title;
}

export async function readRuleStepUp(
  token: string,
  options: { allowClosed?: boolean } = {},
): Promise<RuleStepUpModel | undefined> {
  const [namespace, resolved, released, locale, timeZone] = await Promise.all([
    pageNamespace(),
    resolveRuleStepUpLink(token),
    readReleasedSurfaces(),
    getLocale(),
    readFrameTimeZone(),
  ]);
  if (!resolved) return undefined;

  const request = await call(getPersonRequest, {
    namespace: resolved.namespaceId,
    space: resolved.spaceId,
    request: resolved.requestId,
  });

  if (!options.allowClosed && !request.step_up) return undefined;

  const ruleProposals = request.proposals.filter((item) => item.rule_change);
  if (!options.allowClosed && ruleProposals.length === 0) return undefined;

  const hasPendingRules = ruleProposals.some(
    (item) => item.status === "pending",
  );
  const space = await readSpace(resolved.namespaceId, resolved.spaceId);
  const batch = hasPendingRules
    ? await readKnowledgeBatch(
        resolved.namespaceId,
        space,
        request,
        namespace.person_id,
      )
    : undefined;
  const openById = new Map(
    batch?.kind === "knowledge"
      ? batch.proposals
          .filter((item) => item.rule_change)
          .map((item) => [item.id, item])
      : [],
  );

  const stepUpApprove = (proposalId: string, hash: string) =>
    Boolean(
      request.step_up?.decisions.some(
        (decision) =>
          decision.operation === "approve_knowledge" &&
          decision.bound.proposal === proposalId &&
          decision.bound.hash === hash,
      ),
    );

  const requestResolved =
    request.status === "resolved" ||
    request.status === "approved" ||
    request.status === "rejected";
  const latestDecidedId = latestDecidedProposalId(request.proposals);
  const fmt = formats(locale, timeZone);
  const ageMinutes = Math.max(
    0,
    Math.floor((Date.now() - Date.parse(request.created_at)) / 60_000),
  );

  const changes: RuleStepUpChange[] = ruleProposals.map((item) => {
    if (item.status === "pending") {
      const review = openById.get(item.id);
      if (!review) {
        return {
          kind: "unlisted_open",
          id: item.id,
          title: requestAsTitle(item),
          hash: item.hash,
          rationale: item.rationale,
          outdated: item.outdated === true,
        };
      }
      const isReversal = hasOp(item.decisions, "dismiss_knowledge");
      const canDecline =
        isReversal || hasOp(item.decisions, "decline_knowledge");
      const canApprove =
        hasOp(item.decisions, "approve_knowledge") &&
        stepUpApprove(item.id, item.hash);
      return {
        kind: "open",
        id: item.id,
        title: review.title || requestAsTitle(item),
        hash: item.hash,
        revision: item.revision,
        rationale: review.rationale ?? item.rationale,
        outdated:
          review.out_of_date || item.outdated === true || Boolean(review.unfit),
        isReversal,
        canApprove,
        canDecline,
        proposal: review,
      };
    }

    const channel =
      requestResolved &&
      request.resolution &&
      latestDecidedId === item.id &&
      (!request.resolution.by || request.resolution.by.name === item.decided_by)
        ? request.resolution.channel
        : undefined;
    return {
      kind: "decided",
      id: item.id,
      title: requestAsTitle(item),
      status: item.status,
      decidedBy: item.decided_by ?? request.resolution?.by?.name ?? "",
      decidedAt: item.decided_at,
      time: item.decided_at ? fmt.time(item.decided_at) : "",
      ...(channel ? { channel } : {}),
    };
  });

  const targetHref = isReleased("space_pages", released)
    ? routePath("knowledge", {
        namespace: resolved.namespaceSlug,
        space: space.slug,
      }) + (request.key ? `?request=${encodeURIComponent(request.key)}` : "")
    : undefined;

  return {
    token,
    namespaceId: resolved.namespaceId,
    namespaceSlug: resolved.namespaceSlug,
    spaceId: resolved.spaceId,
    spaceSlug: space.slug,
    spaceName: space.name,
    requestId: request.id,
    requestKey: request.key,
    status: request.status,
    createdAt: request.created_at,
    age: fmt.age(ageMinutes),
    asker: askerOf(request),
    opener: request.step_up?.opener ?? null,
    waitsOnReader:
      request.status === "pending" &&
      Boolean(namespace.person_id) &&
      request.waits_on?.id === namespace.person_id,
    target: {
      title: request.target?.title ?? space.name,
      href: targetHref,
      objectKey: request.key ?? undefined,
      space: space.name,
    },
    inboxHref: isReleased("inbox", released) ? routePath("inbox") : undefined,
    changes,
    released: [...released],
  };
}
