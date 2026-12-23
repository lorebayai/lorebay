import type { z } from "zod";

import type { getRequest } from "../api/objects";
import type { LinkNoticeViewProps } from "../shell/link-notice/link-notice-view";
import {
  agentJoinName,
  askedName,
  isAgentJoinRequest,
  knowledgeProposalName,
} from "./request-name";

/** A request read as the server answers it; `link` is left out because no read here uses it. */
export type RequestRead = Omit<z.output<typeof getRequest.answer>, "link">;

export function isKnowledgeProposal(read: {
  kind: string;
  target: { kind: string } | null;
}): boolean {
  return read.kind === "proposal" && read.target?.kind !== "goal";
}

function requestTitle(read: RequestRead): string {
  if (isKnowledgeProposal(read)) return knowledgeProposalName(read);
  if (isAgentJoinRequest(read))
    return read.words?.action ?? agentJoinName(read);
  return read.target?.title ?? askedName(read) ?? read.key ?? "Request";
}

/** The notice's header for a request. */
export function requestNotice(
  read: RequestRead,
  readerPersonId: string | undefined,
): Pick<LinkNoticeViewProps, "object"> {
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
  };
}
