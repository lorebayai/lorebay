import type { DecisionReview } from "../../api/decision-review";
import { listKnowledgeProposals, readKnowledge } from "../../api/knowledge";
import { call } from "../../server/caller";
import { collectPages, readKnowledgeTree } from "../../server/knowledge";
import {
  ownChangeRights,
  type SpaceStanding,
} from "../../server/knowledge-own-change";
import { knowledgeLinks } from "../../views/spaces/knowledge/library/model";

export async function readKnowledgeBatch(
  namespace: string,
  space: SpaceStanding & { id: string },
  request: {
    id: string;
    decisions: readonly {
      operation: string;
      bound?: Record<string, unknown>;
    }[];
  },
  viewerPersonId?: string,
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
      limit: 100,
      cursor,
    }),
  );
  const group = groups.find((item) => item.request?.id === request.id);
  if (!group || !group.proposals.length) return;
  const proposals = await Promise.all(
    group.proposals.map(async (proposal) => {
      const difference = proposal.change.difference;
      const previousBody =
        !Array.isArray(difference) && proposal.written_for !== null
          ? ((
              await call(readKnowledge, {
                ...scope,
                entry: proposal.entry.id,
                r: proposal.written_for,
              })
            ).content ?? undefined)
          : undefined;
      const complete =
        (proposal.change.entry === null ||
          typeof proposal.change.entry.body === "string") &&
        (Array.isArray(difference) ||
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

const entryLinkPattern = /\]\(entry:/u;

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

/** Resolves Knowledge entry links referenced in a review so previews and diffs draw them as links. */
export async function withKnowledgeEntryLinks(
  scope: { namespace: string; space: string },
  baseHref: string,
  review: DecisionReview | undefined,
): Promise<DecisionReview | undefined> {
  if (review?.kind !== "knowledge" || !hasEntryLinks(review)) return review;
  const root = await readKnowledgeTree(scope);
  return {
    ...review,
    entries: knowledgeLinks(root, baseHref).markdown,
  };
}
