import type {
  DecisionReview,
  KnowledgeReview,
} from "../../api/decision-review";
import {
  getKnowledgeRequest,
  readKnowledge,
  type KnowledgeProposalItem,
} from "../../api/knowledge";
import type { InboxRequest } from "../../api/requests";
import { call, WebApiError } from "../../server/caller";
import {
  ownChangeRights,
  type SpaceStanding,
} from "../../server/knowledge-own-change";
import { namesOf, whoseChange } from "../../server/knowledge-review";

function reviewState(
  status: KnowledgeProposalItem["status"],
): KnowledgeReview["state"] {
  switch (status) {
    case "pending":
      return "open";
    case "approved":
    case "resolved":
      return "approved";
    case "rejected":
      return "declined";
    case "dismissed":
      return "dismissed";
    case "withdrawn":
      return "withdrawn";
    case "stale":
      return "stale";
  }
}

/**
 * Adds the changes that the open proposals list leaves out for this reader,
 * including Rule changes and changes already decided while the request is open.
 * The request still holds each one whole, and none comes with a decision.
 */
export async function withUnlisted(
  namespace: string,
  space: SpaceStanding & { slug: string },
  row: {
    id: string;
    words: InboxRequest["words"];
  },
  viewerPersonId: string | undefined,
  review: DecisionReview | undefined,
): Promise<DecisionReview | undefined> {
  const listed = review?.kind === "knowledge" ? review.proposals : [];
  const asked =
    row.words && "proposals" in row.words ? row.words.proposals : [];
  if (asked.length <= listed.length) return review;
  const scope = { namespace, space: space.slug };
  const request = await call(getKnowledgeRequest, {
    ...scope,
    request: row.id,
  });
  const mine = whoseChange(request, viewerPersonId);
  const unlisted = await Promise.all(
    request.proposals
      .filter((item) => !listed.some(({ id }) => id === item.id))
      .map(
        async (
          item,
        ): Promise<
          KnowledgeReview & {
            complete: boolean;
            decidedBy?: string;
            rejectReason?: string;
          }
        > => {
          const pending = item.status === "pending";
          const live =
            item.action === "create"
              ? undefined
              : await call(readKnowledge, {
                  ...scope,
                  entry: item.target.id,
                  ...(!pending && item.base_version
                    ? { r: item.base_version }
                    : {}),
                }).catch((error: unknown) => {
                  if (
                    !pending &&
                    error instanceof WebApiError &&
                    (error.code === "not_found.generic" || error.status === 404)
                  )
                    return undefined;
                  throw error;
                });
          // Like the server, compare a pending change with the entry as it is now.
          const { basePath, baseName, proposedPath, newName } = namesOf(
            pending && live
              ? { ...item, base_path: live.path, base_name: live.name }
              : item,
            live,
          );
          const content = live?.content ?? "";
          const words = asked.find(({ id }) => id === item.id);
          const difference =
            words && "difference" in words && Array.isArray(words.difference)
              ? words.difference
              : words &&
                  "change" in words &&
                  Array.isArray(words.change.difference)
                ? words.change.difference
                : [];
          const forPerson = {
            id:
              request.asker.kind === "agent"
                ? request.asker.sponsor.id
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
            state: reviewState(item.status),
            out_of_date: pending && item.outdated === true,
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
              difference,
              folder: [],
              text_changed:
                item.action === "delete"
                  ? content !== ""
                  : (item.new_content ?? content) !== content,
            },
            ...(mine ? { mine } : {}),
            ...ownChangeRights(space, { mine, open: pending, approves: false }),
            ...(pending
              ? { unlisted: item.rule_change ? "rule" : "viewer" }
              : {}),
            ...(!pending && item.decided_by
              ? { decidedBy: item.decided_by }
              : {}),
            ...(!pending && item.reject_reason
              ? { rejectReason: item.reject_reason }
              : {}),
            complete: false,
          };
        },
      ),
  );
  const order = new Map(request.proposals.map(({ id }, index) => [id, index]));
  const proposals = [...listed, ...unlisted].toSorted(
    (a, b) => (order.get(a.id) ?? Infinity) - (order.get(b.id) ?? Infinity),
  );
  return proposals.length ? { kind: "knowledge", proposals } : undefined;
}
