import type { Translate } from "@lorebay/ui/messages";
import type { z } from "zod";

import type { getRequest } from "../api/objects";
import type { LinkNoticeViewProps } from "../shell/link-notice/link-notice-view";
import { requestCommands } from "./request-commands";
import {
  agentJoinName,
  askedName,
  isAgentJoinRequest,
  knowledgeProposalName,
} from "./request-name";

/** A request read as the server answers it; `link` is left out because no read here uses it. */
export type RequestRead = Omit<z.output<typeof getRequest.answer>, "link">;

const knowledgeOperations: ReadonlySet<string> = new Set([
  "approve_knowledge",
  "decline_knowledge",
  "dismiss_knowledge",
]);

export function isKnowledgeProposal(read: {
  kind: string;
  target: { kind: string } | null;
}): boolean {
  return read.kind === "proposal" && read.target?.kind !== "goal";
}

function requestTitle(t: Translate, read: RequestRead): string {
  if (isKnowledgeProposal(read)) return knowledgeProposalName(t, read);
  if (isAgentJoinRequest(read))
    return read.words?.action ?? agentJoinName(t, read);
  return (
    read.target?.title ??
    askedName(t, read) ??
    read.key ??
    t("web.requests.name.request")
  );
}

/** A single Knowledge proposal offers its own decisions, a batch none, and every other request its own. */
function requestOperations(read: RequestRead): string[] {
  if (!isKnowledgeProposal(read))
    return read.decisions.map(({ operation }) => operation);
  const [only, ...rest] = read.proposals;
  if (!only || rest.length > 0) return [];
  return only.decisions.flatMap((decision) =>
    knowledgeOperations.has(decision.operation) ? [decision.operation] : [],
  );
}

/** Builds the notice's request and its commands; `reference` is a short link, or the key with `space`. */
export function requestNotice(
  t: Translate,
  read: RequestRead,
  reference: string,
  space: string | undefined,
  readerPersonId: string | undefined,
): Pick<LinkNoticeViewProps, "object" | "decide"> {
  return {
    object: {
      kind: "request",
      key: read.key ?? undefined,
      title: requestTitle(t, read),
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
