import { person, world } from "@lorebay/ui/story-data";
import type { Request } from "../views/spaces/requests/request";

export type RequestChatConnection = {
  name: string;
  id: string;
  sponsor: string;
  sponsorId: string;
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
      agent.sponsorId === recipientId &&
      !agent.teamBot &&
      (!restricted ||
        (agent.id !== askerId && !authoringAgents.includes(agent.id))),
  );
  if (askerId && chats.some(({ id }) => id === askerId)) return "asking-agent";
  return chats.length > 0 ? "own-agent" : undefined;
}

type ChatInput = Parameters<typeof sampleRequestChat>[0];
type FixtureChatInput = Omit<
  ChatInput,
  "readerId" | "recipientId" | "askerId" | "authoringAgents"
> & {
  reader: string;
  recipient?: string;
  authoringAgents?: readonly string[];
};

export function sampleRequestChatHint(options: ChatInput | FixtureChatInput) {
  const resolved =
    "readerId" in options
      ? options
      : {
          ...options,
          readerId: person(options.reader)?.id ?? "",
          recipientId: options.recipient
            ? person(options.recipient)?.id
            : undefined,
          askerId: fixtureAgentId(options.request.asker),
          authoringAgents: options.authoringAgents?.flatMap((name) =>
            world.agents
              .filter((agent) => agent.name === name)
              .map(({ id }) => id),
          ),
        };
  const chat = sampleRequestChat(resolved);
  if (chat === "asking-agent")
    return `or reply to ${resolved.request.asker} in your chat`;
  if (chat === "own-agent") return "or in your own agent's chat";
}

function fixtureAgentId(name: string) {
  const matches = world.agents.filter((agent) => agent.name === name);
  return matches.length === 1 ? matches[0]?.id : undefined;
}
