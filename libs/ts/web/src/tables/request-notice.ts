import type { z } from "zod";

import type { getRequest } from "../api/objects";
import type { LinkNoticeViewProps } from "../shell/link-notice/link-notice-view";
import { requestCommands } from "./request-commands";
import { knowledgeProposalName } from "./request-name";

/** A request read as the server answers it; `link` is left out because no read here uses it. */
export type RequestRead = Omit<z.output<typeof getRequest.answer>, "link">;

const knowledgeOperations: ReadonlyMap<string, string> = new Map([
  ["approve", "approve_knowledge"],
  ["decline", "decline_knowledge"],
]);

function isKnowledgeProposal(read: RequestRead): boolean {
  return read.kind === "proposal" && read.target?.kind !== "goal";
}

function requestTitle(read: RequestRead): string {
  if (read.kind === "agent_join")
    return read.space
      ? `${read.requester_agent_name ?? read.requested_by}'s request to work in ${read.space.name}`
      : `${read.requester_agent_name ?? read.requested_by}'s request to join`;
  if (isKnowledgeProposal(read)) return knowledgeProposalName(read);
  return (
    read.target?.title ??
    read.words?.question ??
    read.words?.action ??
    read.key ??
    "Request"
  );
}

/** A single Knowledge proposal offers its own decisions, a batch none, and every other request its own. */
function requestOperations(read: RequestRead): string[] {
  if (!isKnowledgeProposal(read))
    return read.decisions.map(({ operation }) => operation);
  const [only, ...rest] = read.proposals;
  if (!only || rest.length > 0) return [];
  return only.decisions.flatMap((decision) => {
    const operation = knowledgeOperations.get(decision.operation);
    return operation ? [operation] : [];
  });
}

/** Builds the notice's request and its commands; `reference` is a short link, or the key with `space`. */
export function requestNotice(
  read: RequestRead,
  reference: string,
  space: string | undefined,
  readerPersonId: string | undefined,
): Pick<LinkNoticeViewProps, "object" | "decide"> {
  return {
    object: {
      kind: "request",
      key: read.key ?? undefined,
      title: requestTitle(read),
      space: read.space?.name,
      waitsOn:
        read.status === "pending" && read.waits_on
          ? {
              name: read.waits_on.name,
              you:
                readerPersonId !== undefined &&
                read.waits_on.id === readerPersonId,
            }
          : undefined,
    },
    decide: requestCommands(
      { ...read, decisions: requestOperations(read) },
      reference,
      space,
    ),
  };
}
