import type { Translate } from "@lorebay/ui/messages";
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

function requestTitle(
  t: Translate,
  read: RequestRead,
  reader?: string,
): string {
  if (isKnowledgeProposal(read)) return knowledgeProposalName(t, read, reader);
  if (isAgentJoinRequest(read))
    return read.words?.action ?? agentJoinName(t, read, reader);
  return (
    read.target?.title ??
    askedName(t, read, reader) ??
    read.key ??
    t("web.requests.name.request")
  );
}

/** The notice's header for a request. */
export function requestNotice(
  t: Translate,
  read: RequestRead,
  readerPersonId: string | undefined,
): Pick<LinkNoticeViewProps, "object"> {
  return {
    object: {
      kind: "request",
      key: read.key ?? undefined,
      title: requestTitle(t, read, readerPersonId),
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
