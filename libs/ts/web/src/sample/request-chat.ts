import { world } from "@lorebay/ui/story-data";
import type { Request } from "../views/spaces/requests/request";

function requestChatHint(asker: string, chat?: "asking-agent" | "own-agent") {
  if (chat === "asking-agent") return `or reply to ${asker} in your chat`;
  if (chat === "own-agent") return "or in your own agent's chat";
  return undefined;
}

export type RequestChatConnection = {
  name: string;
  sponsor: string;
  teamBot?: boolean;
};

export function sampleRequestConnections(space: string) {
  return world.agents.filter((agent) => agent.space === space);
}

export function sampleRequestChatHint({
  request,
  recipient,
  reader,
  connections,
  stepsUp,
  authoringAgents = [],
}: {
  request: Pick<
    Request,
    "asker" | "kind" | "askBefore" | "stepUpHref" | "goalAction" | "achievement"
  >;
  recipient?: string;
  reader: string;
  connections: readonly RequestChatConnection[];
  stepsUp?: boolean;
  authoringAgents?: readonly string[];
}) {
  if (
    recipient !== reader ||
    stepsUp ||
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
  return requestChatHint(
    asker,
    chats.some(({ name }) => name === asker)
      ? "asking-agent"
      : chats.length > 0
        ? "own-agent"
        : undefined,
  );
}
