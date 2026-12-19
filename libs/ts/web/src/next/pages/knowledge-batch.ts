import type { DecisionReview } from "../../api/decision-review";
import { listKnowledgeProposals, readKnowledge } from "../../api/knowledge";
import { call } from "../../server/caller";
import { collectPages } from "../../server/knowledge";

export async function readKnowledgeBatch(
  namespace: string,
  space: string,
  requestId: string,
): Promise<DecisionReview | undefined> {
  const scope = { namespace, space };
  const groups = await collectPages((cursor) =>
    call(listKnowledgeProposals, {
      ...scope,
      batch: requestId,
      limit: 100,
      cursor,
    }),
  );
  const group = groups.find((item) => item.request?.id === requestId);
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
      return {
        ...proposal,
        complete,
        ...(previousBody !== undefined ? { previousBody } : {}),
      };
    }),
  );
  return { kind: "knowledge", proposals };
}
