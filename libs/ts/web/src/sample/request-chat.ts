import { world } from "@lorebay/ui/story-data";
import type { Request } from "../views/spaces/requests/request";

export type RequestChatConnection = {
  name: string;
  sponsor: string;
  teamBot?: boolean;
};

export function sampleRequestConnections(space: string) {
  return world.agents.filter((agent) => agent.space === space);
}

export function sampleRequestChat({
  request,
  recipient,
  reader,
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
  recipient?: string;
  reader: string;
  connections: readonly RequestChatConnection[];
  stepsUp?: boolean;
  authoringAgents?: readonly string[];
}): "asking-agent" | "own-agent" | undefined {
  if (
    recipient !== reader ||
    stepsUp ||
    // Only a server's own kind says this, and no agent's chat decides those.
    request.alreadyHolds ||
    request.askBefore ||
    request.stepUpHref ||
    request.achievement?.checks.some(({ claim }) => Boolean(claim))
  )
    return undefined;
  const { asker, kind, goalAction } = request;
  const restricted =
    kind === "Review" ||
    (kind === "Goal decision" &&
      goalAction !== "provide" &&
      goalAction !== "ownership");
  const chats = connections.filter(
    (agent) =>
      agent.sponsor === recipient &&
      !agent.teamBot &&
      (!restricted ||
        (agent.name !== asker && !authoringAgents.includes(agent.name))),
  );
  if (chats.some(({ name }) => name === asker)) return "asking-agent";
  return chats.length > 0 ? "own-agent" : undefined;
}

export function sampleRequestChatHint(
  options: Parameters<typeof sampleRequestChat>[0],
) {
  const chat = sampleRequestChat(options);
  if (chat === "asking-agent")
    return `or reply to ${options.request.asker} in your chat`;
  if (chat === "own-agent") return "or in your own agent's chat";
  return undefined;
}
