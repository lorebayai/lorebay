import "server-only";

import { host } from "@host";
import { getLocale } from "next-intl/server";

import { formats } from "@lorebay/ui/format";
import { getLink } from "../api/keys";
import { getNamespace } from "../api/namespaces";
import {
  getPersonRequest,
  type PersonRequestDetail,
  type RequestKnowledgeProposal,
} from "../api/requests";
import {
  readKnowledgeBatch,
  withKnowledgeEntryLinks,
} from "../next/pages/knowledge-batch";
import { inboxAddress } from "../next/pages/notice-namespace";
import { isReleased } from "../capabilities";
import { routePath } from "../routes";
import type { RouteNavigation } from "../shell/route-navigation";
import { initials } from "../views/people/members/model";
import type {
  RuleStepUpAsker,
  RuleStepUpChange,
  RuleStepUpHears,
  RuleStepUpModel,
} from "../views/spaces/requests/step-up/rule-step-up-model";
import { webAddress } from "./address";
import { call } from "./caller";
import { readDiscovery, readReleasedSurfaces } from "./discovery";
import { readFrameTimeZone } from "./frame";
import { frameAvailability, spaceModeEntries } from "./frame-counts";
import { namesOf } from "./knowledge-review";
import { pageNamespace, type PageNamespace } from "./namespace";
import { readSpace } from "./space";

export type { RuleStepUpModel } from "../views/spaces/requests/step-up/rule-step-up-model";

const hasOp = (ops: readonly { operation: string }[], name: string) =>
  ops.some((decision) => decision.operation === name);

function latestDecidedProposalId(
  proposals: readonly RequestKnowledgeProposal[],
): string | undefined {
  let latestPersonMs = -Infinity;
  let latestOtherMs = -Infinity;
  let winner: string | undefined;
  let tied = false;
  for (const proposal of proposals) {
    if (!proposal.decided_at) continue;
    const ms = Date.parse(proposal.decided_at);
    if (!Number.isFinite(ms)) continue;
    // A later stale/withdrawn close leaves request.resolution.channel unset, which reads as CLI.
    if (proposal.status === "stale" || proposal.status === "withdrawn") {
      if (ms > latestOtherMs) latestOtherMs = ms;
      continue;
    }
    if (ms > latestPersonMs) {
      latestPersonMs = ms;
      winner = proposal.id;
      tied = false;
    } else if (ms === latestPersonMs) {
      tied = true;
    }
  }
  return tied || latestOtherMs > latestPersonMs ? undefined : winner;
}

function askerOf(request: PersonRequestDetail): RuleStepUpAsker {
  const asker = request.asker;
  if (asker?.kind === "agent") {
    return {
      kind: "agent",
      name: asker.name,
      sponsorName: asker.sponsor.name,
      harness: asker.vendor?.name,
    };
  }
  if (request.requester_agent_name && request.requester_agent_id) {
    return {
      kind: "agent",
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
    name,
    initials: initials(name),
  };
}

function hearsOf(
  request: PersonRequestDetail,
  asker: RuleStepUpAsker,
  changes: readonly RuleStepUpChange[],
  viewerPersonId: string | undefined,
): RuleStepUpHears {
  if (request.status === "withdrawn") return null;
  const open = changes.filter(
    (change) => change.kind === "open" || change.kind === "unlisted_open",
  );
  if (open.length === 0) return null;
  const openDetailed = open.filter((change) => change.kind === "open");
  if (
    openDetailed.length === open.length &&
    openDetailed.every((change) => change.isReversal)
  ) {
    return null;
  }
  if (request.asker?.kind === "agent") {
    if (request.asker.sponsor.id !== viewerPersonId) {
      return {
        kind: "both",
        agent: request.asker.name,
        person: request.asker.sponsor.name,
      };
    }
    return { kind: "one", name: request.asker.name };
  }
  if (asker.kind === "agent") {
    return { kind: "one", name: asker.name };
  }
  if (request.asker?.id && request.asker.id === viewerPersonId) return null;
  return { kind: "one", name: asker.name };
}

export type ResolvedRuleStepUpLink = {
  namespaceId: string;
  namespaceSlug: string;
  spaceId: string;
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
    requestId: link.id,
  };
}

function requestAsTitle(proposal: RequestKnowledgeProposal): string {
  const { newName, proposedPath } = namesOf(proposal);
  return newName || proposedPath || proposal.target.title;
}

export async function readRuleStepUp(
  token: string,
  options: { allowClosed?: boolean; shown?: readonly string[] } = {},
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

  const shown = new Set(options.shown);
  const ruleProposals = request.proposals.filter((item) => item.rule_change);
  if (!options.allowClosed && ruleProposals.length === 0) return undefined;

  const hasPendingRules = ruleProposals.some(
    (item) => item.status === "pending",
  );
  const displayedProposals = request.proposals.filter(
    (item) => item.rule_change || shown.has(item.id),
  );
  const record: PageNamespace =
    resolved.namespaceId === namespace.id
      ? namespace
      : await call(getNamespace, { namespace: resolved.namespaceId }).then(
          (found) => ({
            ...found,
            permissions: new Set(found.permissions),
          }),
        );
  const viewerPersonId = record.person_id;
  const [space, discovery] = await Promise.all([
    readSpace(resolved.namespaceId, resolved.spaceId),
    host.restrictedTo ? readDiscovery() : undefined,
  ]);
  const restrictedTo = discovery
    ? (spaceModeEntries(
        discovery,
        { namespace: record, space, released, locale },
        frameAvailability(discovery, record, locale).restrictedTo,
      ) ?? null)
    : null;
  const spaces = [
    {
      id: space.id,
      href: routePath("space", {
        namespace: resolved.namespaceSlug,
        space: space.slug,
      }),
      lead: space.role === "owner" || space.role === "admin",
    },
  ];
  const rawBatch = hasPendingRules
    ? await readKnowledgeBatch(
        resolved.namespaceId,
        space,
        request,
        viewerPersonId,
      )
    : undefined;
  const linkNavigation: RouteNavigation = {
    namespace: resolved.namespaceSlug,
    namespaceId: resolved.namespaceId,
    released,
    permissions: new Set(record.permissions),
    restrictedTo,
    spaces,
  };
  const batch = await withKnowledgeEntryLinks(
    { id: resolved.namespaceId, slug: resolved.namespaceSlug },
    space,
    linkNavigation,
    rawBatch,
  );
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

  const changes: RuleStepUpChange[] = displayedProposals.map((item) => {
    if (item.status === "pending") {
      if (!item.rule_change) {
        return {
          kind: "not_rule",
          id: item.id,
          title: requestAsTitle(item),
        };
      }
      const review = openById.get(item.id);
      if (!review) {
        return {
          kind: "unlisted_open",
          id: item.id,
          title: requestAsTitle(item),
        };
      }
      const isReversal = hasOp(item.decisions, "dismiss_knowledge");
      const canDecline =
        isReversal || hasOp(item.decisions, "decline_knowledge");
      const canApprove =
        review.complete &&
        hasOp(item.decisions, "approve_knowledge") &&
        stepUpApprove(item.id, item.hash);
      const proposal =
        review.before && review.entry.path
          ? {
              ...review,
              entry: {
                ...review.entry,
                short_link: routePath("knowledge", {
                  namespace: resolved.namespaceSlug,
                  space: space.slug,
                  path: review.entry.path,
                }),
              },
            }
          : review;
      return {
        kind: "open",
        id: item.id,
        title: review.title || requestAsTitle(item),
        hash: item.hash,
        rationale: review.rationale ?? item.rationale,
        outdated:
          review.out_of_date || item.outdated === true || Boolean(review.unfit),
        isReversal,
        canApprove,
        canDecline,
        proposal,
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
      decidedBy:
        item.status === "stale" || item.status === "withdrawn"
          ? null
          : item.decided_by,
      decidedAt: item.decided_at,
      time: item.decided_at ? fmt.time(item.decided_at) : "",
      ...(channel ? { channel } : {}),
    };
  });

  const targetUrl = webAddress(
    host.bases,
    routePath("knowledge", {
      namespace: resolved.namespaceSlug,
      space: space.slug,
    }),
  );
  if (request.key) targetUrl.searchParams.set("request", request.key);
  const targetHref = isReleased("space_pages", released)
    ? targetUrl.href
    : undefined;

  const asker = askerOf(request);
  return {
    token,
    namespaceId: resolved.namespaceId,
    namespaceSlug: resolved.namespaceSlug,
    spaceId: resolved.spaceId,
    requestId: request.id,
    requestKey: request.key,
    status: request.status,
    age: fmt.age(ageMinutes),
    asker,
    hears: hearsOf(request, asker, changes, viewerPersonId),
    opener: request.step_up?.opener ?? null,
    waitsOnReader:
      request.status === "pending" &&
      Boolean(viewerPersonId) &&
      request.waits_on?.id === viewerPersonId,
    target: {
      title: request.target?.title ?? space.name,
      href: targetHref,
      objectKey: request.key ?? undefined,
      space: space.name,
    },
    inboxHref: isReleased("inbox", released)
      ? inboxAddress(resolved.namespaceSlug).href
      : undefined,
    ...(batch?.kind === "knowledge" && batch.entries
      ? { knowledgeEntries: batch.entries }
      : {}),
    changes,
    released: [...released],
    navigation: {
      permissions: [...record.permissions],
      restrictedTo,
      spaces,
    },
  };
}
