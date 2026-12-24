import { z } from "zod";

import type {
  DecisionReview,
  KnowledgeReview,
} from "../../api/decision-review";
import { getKnowledgeRequest, readKnowledge } from "../../api/knowledge";
import type { InboxRequest } from "../../api/requests";
import { call } from "../../server/caller";
import { ownChangeRights } from "../../server/knowledge-own-change";
import { namesOf, whoseChange } from "../../server/knowledge-review";
import type { readSpace } from "../../server/space";

const marks = z.object({
  proposals: z.array(
    z.object({ id: z.string(), difference: z.array(z.string()) }),
  ),
});

/**
 * Adds the pending changes that the proposals list keeps from this reader, a Rule change above all.
 * The request still holds each one whole, and none comes with a decision.
 */
export async function withUnlisted(
  namespace: string,
  space: Awaited<ReturnType<typeof readSpace>>,
  row: InboxRequest,
  viewerPersonId: string | undefined,
  review: DecisionReview | undefined,
): Promise<DecisionReview | undefined> {
  const listed = review?.kind === "knowledge" ? review.proposals : [];
  const asked =
    row.words && "proposals" in row.words ? row.words.proposals.length : 0;
  if (asked <= listed.length) return review;
  const scope = { namespace, space: space.slug };
  const request = await call(getKnowledgeRequest, {
    ...scope,
    request: row.id,
  });
  const difference = new Map(
    marks
      .parse(request.words)
      .proposals.map((change) => [change.id, change.difference]),
  );
  const mine = whoseChange(request, viewerPersonId);
  const unlisted = await Promise.all(
    request.proposals
      .filter(
        (item) =>
          item.status === "pending" && !listed.some(({ id }) => id === item.id),
      )
      .map(async (item): Promise<KnowledgeReview & { complete: boolean }> => {
        const live =
          item.action === "create"
            ? undefined
            : await call(readKnowledge, { ...scope, entry: item.target.id });
        const { basePath, baseName, proposedPath, newName } = namesOf(
          item,
          live,
        );
        const content = live?.content ?? "";
        const forPerson = {
          id:
            request.asker.kind === "agent"
              ? request.asker.sponsor
              : request.asker.id,
          name: request.requested_by,
        };
        const at = item.created_at;
        return {
          id: item.id,
          title: newName,
          placement: "",
          effects: [],
          request: {
            id: request.id,
            key: request.key ?? request.id,
            short_link: null,
          },
          entry: {
            id: item.target.id,
            key: item.target.key ?? proposedPath,
            path: basePath || proposedPath,
            short_link: null,
          },
          proposed_by: request.words?.note
            ? { kind: "lorebay", for: forPerson, at }
            : request.asker.kind === "agent"
              ? {
                  kind: "agent",
                  id: request.asker.id,
                  name: request.asker.name,
                  for: forPerson,
                  at,
                }
              : { kind: "person", ...forPerson, for: forPerson, at },
          rationale: item.rationale,
          written_for: item.base_version,
          state: "open",
          out_of_date: item.outdated === true,
          rule_change: item.rule_change === true,
          viewed: false,
          before:
            item.action === "create"
              ? null
              : {
                  name: baseName,
                  path: basePath,
                  summary: live?.summary ?? "",
                  rule: live?.rule === true,
                },
          change: {
            hash: item.hash,
            entry:
              item.action === "delete"
                ? null
                : {
                    path: proposedPath,
                    name: newName,
                    summary: item.new_summary ?? live?.summary ?? "",
                    body: item.new_content ?? content,
                    rule: item.new_rule ?? live?.rule === true,
                    files: [],
                  },
            difference: difference.get(item.id) ?? [],
            folder: [],
            text_changed:
              item.action === "delete"
                ? content !== ""
                : (item.new_content ?? content) !== content,
          },
          ...(mine ? { mine } : {}),
          ...ownChangeRights(space, { mine, open: true, approves: false }),
          unlisted: item.rule_change ? "rule" : "viewer",
          complete: false,
        };
      }),
  );
  const proposals = [...listed, ...unlisted];
  return proposals.length ? { kind: "knowledge", proposals } : undefined;
}
