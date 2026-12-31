import { host } from "@host";
import type { DecisionReview } from "../../api/decision-review";
import { listKnowledgeProposals, readKnowledge } from "../../api/knowledge";
import { inboxKnowledgeProposals } from "../../api/requests";
import { routePath } from "../../routes";
import { call, WebApiError } from "../../server/caller";
import { collectPages, readKnowledgeTree } from "../../server/knowledge";
import {
  ownChangeRights,
  type SpaceStanding,
} from "../../server/knowledge-own-change";
import { sessionRefusalAddress } from "../../server/session";
import {
  basedRouteHref,
  routeIsVisible,
  type RouteNavigation,
} from "../../shell/route-navigation";
import { knowledgeLinks } from "../../views/spaces/knowledge/library/model";
import { foldedDifference } from "../../views/spaces/requests/waiting-on-you/marked-difference";

export async function readKnowledgeBatch(
  namespace: string,
  space: SpaceStanding & { id: string },
  request: {
    id: string;
    proposals?: readonly unknown[];
    decisions: readonly {
      operation: string;
      bound?: Record<string, unknown>;
    }[];
  },
  viewerPersonId?: string,
  options?: { includeHeldEdits?: boolean },
): Promise<DecisionReview | undefined> {
  const scope = { namespace, space: space.id };
  const offers = (operation: string, proposal: string) =>
    request.decisions.some(
      (decision) =>
        decision.operation === operation &&
        decision.bound?.proposal === proposal,
    );
  const groups = await collectPages((cursor) =>
    call(listKnowledgeProposals, {
      ...scope,
      batch: request.id,
      ...(options?.includeHeldEdits ? { include_held_edits: true } : {}),
      limit: 100,
      cursor,
    }),
  );
  const group = groups.find((item) => item.request?.id === request.id);
  if (!group || !group.proposals.length) return;
  const requestProposals = inboxKnowledgeProposals.safeParse(request.proposals);
  const asked = new Map(requestProposals.data?.map((item) => [item.id, item]));
  const proposals = await Promise.all(
    group.proposals.map(async (proposal) => {
      const difference = proposal.change.difference;
      const folded =
        Array.isArray(difference) &&
        proposal.change.text_changed &&
        foldedDifference.test(difference.at(-1) ?? "");
      const previous =
        (folded && proposal.before !== null) ||
        (!Array.isArray(difference) && proposal.written_for !== null)
          ? await call(readKnowledge, {
              ...scope,
              entry: proposal.entry.id,
              // Core compares an open proposal with the latest version, whatever it was written for.
              r: folded ? undefined : (proposal.written_for ?? undefined),
            })
          : undefined;
      const previousBody =
        previous && !previous.not_kept_notice
          ? (previous.content ?? "")
          : undefined;
      const complete =
        (proposal.change.entry === null ||
          typeof proposal.change.entry.body === "string") &&
        ((Array.isArray(difference) && !folded) ||
          previousBody !== undefined ||
          proposal.written_for === null);
      const by = proposal.proposed_by;
      const mine =
        by.kind === "person" && by.id === viewerPersonId
          ? ("person" as const)
          : by.kind === "agent" && by.for.id === viewerPersonId
            ? ("agent" as const)
            : undefined;
      const approves = offers("approve_knowledge", proposal.id);
      // Core refuses approving a reversal that no longer fits and never calls it out of date.
      const unfit =
        by.kind === "lorebay" &&
        !approves &&
        offers("dismiss_knowledge", proposal.id);
      return {
        ...proposal,
        takenBackBy: asked.get(proposal.id)?.taken_back_by,
        // Only the request names a held edit; the listed proposal carries its text alone.
        ...(proposal.state === "open" && asked.get(proposal.id)?.edited
          ? { edited: true }
          : {}),
        ...(mine ? { mine } : {}),
        ...ownChangeRights(space, {
          mine,
          open: proposal.state === "open",
          approves,
        }),
        ...(unfit ? { unfit } : {}),
        complete,
        ...(previousBody !== undefined ? { previousBody } : {}),
      };
    }),
  );
  return { kind: "knowledge", proposals };
}

export const entryLinkPattern = /\]\(entry:/u;

/** True when any proposal's difference in `words` holds an `entry:` link. */
export function hasProposalEntryLink(
  words:
    | { readonly proposals: readonly { readonly difference?: unknown }[] }
    | { readonly [key: string]: unknown }
    | null,
): boolean {
  return Boolean(
    words &&
    "proposals" in words &&
    Array.isArray(words.proposals) &&
    words.proposals.some(
      (item: unknown) =>
        item &&
        typeof item === "object" &&
        "difference" in item &&
        Array.isArray(item.difference) &&
        item.difference.some(
          (line: unknown) =>
            typeof line === "string" && entryLinkPattern.test(line),
        ),
    ),
  );
}

function hasEntryLinks(
  review: Extract<DecisionReview, { kind: "knowledge" }>,
): boolean {
  return review.proposals.some((proposal) => {
    const entryBody = proposal.change.entry?.body;
    if (typeof entryBody === "string" && entryLinkPattern.test(entryBody))
      return true;
    if (proposal.previousBody && entryLinkPattern.test(proposal.previousBody))
      return true;
    return (
      Array.isArray(proposal.change.difference) &&
      proposal.change.difference.some((row) => entryLinkPattern.test(row))
    );
  });
}

/** Reads Markdown entry links for a space when the caller can open Knowledge pages. */
export async function readKnowledgeEntryLinks(
  namespace: { id: string; slug: string },
  space: { id: string; slug: string },
  navigation: RouteNavigation,
): Promise<
  | Readonly<Record<string, { readonly href: string; readonly title: string }>>
  | undefined
> {
  if (!routeIsVisible(navigation, "knowledge")) return undefined;
  const baseHref =
    basedRouteHref(host.bases.web, "knowledge", {
      namespace: namespace.slug,
      space: space.slug,
    }) ??
    routePath("knowledge", {
      namespace: namespace.slug,
      space: space.slug,
    });
  try {
    const root = await readKnowledgeTree({
      namespace: namespace.id,
      space: space.id,
    });
    return knowledgeLinks(root, baseHref, undefined, {
      base: host.bases.web,
      navigation,
    }).markdown;
  } catch (error) {
    if (
      error instanceof WebApiError &&
      error.status !== 401 &&
      !sessionRefusalAddress(host.bases, error, "/")
    ) {
      return undefined;
    }
    throw error;
  }
}

/** Resolves Knowledge entry links referenced in a review when the caller can open Knowledge pages. */
export async function withKnowledgeEntryLinks(
  namespace: { id: string; slug: string },
  space: { id: string; slug: string },
  navigation: RouteNavigation,
  review: DecisionReview | undefined,
): Promise<DecisionReview | undefined> {
  if (review?.kind !== "knowledge" || !hasEntryLinks(review)) return review;
  const entries = await readKnowledgeEntryLinks(namespace, space, navigation);
  return entries ? { ...review, entries } : review;
}
