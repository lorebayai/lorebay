import { world } from "@lorebay/ui/story-data";
import type { Request } from "../views/spaces/requests/request";

export type RequestChatConnection = {
  name: string;
  id?: string;
  sponsor: string;
  sponsorId?: string;
  teamBot?: boolean;
};

export function sampleRequestConnections(space: string) {
  return world.agents.filter((agent) => agent.space === space);
}

export function sampleRequestChat({
  request,
  recipientId,
  readerId,
  askerId,
  connections,
  stepsUp,
  authoringAgents = [],
}: {
  request: Pick<
    Request,
    | "achievement"
    | "alreadyHolds"
    | "askBefore"
    | "asker"
    | "goalAction"
    | "kind"
    | "stepUpHref"
  >;
  recipientId?: string;
  readerId: string;
  askerId?: string;
  connections: readonly RequestChatConnection[];
  stepsUp?: boolean;
  authoringAgents?: readonly string[];
}): "asking-agent" | "own-agent" | undefined {
  if (
    recipientId !== readerId ||
    stepsUp ||
    // Only a server's own kind says this, and no agent's chat decides those.
    request.alreadyHolds ||
    request.askBefore ||
    request.stepUpHref ||
    request.achievement?.checks.some(({ claim }) => Boolean(claim))
  )
    return undefined;
  const { kind, goalAction } = request;
  const restricted =
    kind === "Review" ||
    (kind === "Goal decision" &&
      goalAction !== "provide" &&
      goalAction !== "ownership");
  const chats = connections.filter(
    (agent) =>
      !!agent.id &&
      agent.sponsorId === recipientId &&
      !agent.teamBot &&
      (!restricted ||
        (agent.id !== askerId &&
          !!agent.id &&
          !authoringAgents.includes(agent.id))),
  );
  if (askerId && chats.some(({ id }) => id === askerId)) return "asking-agent";
  return chats.length > 0 ? "own-agent" : undefined;
}

type ChatHintOptions = Omit<
  Parameters<typeof sampleRequestChat>[0],
  "recipientId" | "readerId" | "askerId"
> & {
  recipient?: string;
  reader: string;
};

export function sampleRequestChatHint(options: ChatHintOptions) {
  const chat = sampleRequestChat({
    ...options,
    recipientId: options.recipient,
    readerId: options.reader,
    askerId: options.request.asker,
    connections: options.connections.map((connection) => ({
      ...connection,
      id: connection.name,
      sponsorId: connection.sponsor,
    })),
  });
  if (chat === "asking-agent")
    return `or reply to ${options.request.asker} in your chat`;
  if (chat === "own-agent") return "or in your own agent's chat";
  return undefined;
}
