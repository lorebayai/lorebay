import { person, world } from "@lorebay/ui/story-data";
import type {
  RegistryAgentRecord,
  RegistryDisconnectPreview,
} from "../views/agents/agents-registry/model";
import { requiredFixture } from "./required-fixture";

export const registryViewer = requiredFixture(person("jordan"), "Jordan Ellis");
export const registryNamespace = { id: world.org.slug, name: world.org.name };
export const registryAsOf = Date.parse("2026-11-30T10:02:00Z");
export const registryItems = world.agents.map((agent): RegistryAgentRecord => {
  const sponsor = requiredFixture(
    world.people.find(({ name }) => name === agent.sponsor),
    agent.sponsor,
  );
  const space = requiredFixture(
    world.spaces.find(({ id }) => id === agent.space),
    agent.space,
  );
  return {
    id: agent.id,
    name: agent.name,
    vendor: { code: agent.harness, name: agent.vendor },
    sponsor: { id: sponsor.id, name: sponsor.name },
    spaces: [{ id: space.id, name: space.name }],
    private_spaces: agent.id === "scout" ? 1 : 0,
    status:
      agent.id === "quill"
        ? "working"
        : agent.id === "lark"
          ? "waiting_on_you"
          : "idle",
    last_task_at: "2026-11-30T09:00:00Z",
    sign_ins: [{ last_used_at: "2026-11-30T10:00:00Z" }],
    disconnected:
      agent.id === "tide"
        ? {
            by: null,
            reason: "An admin disconnected this agent",
            at: "2026-11-12T16:10:00Z",
          }
        : null,
  };
});

const stops = [
  [
    "G-12 Pricing page v2 loses its agent",
    "1 working task canceled: T-65",
    "1 planned task returned for another agent: T-68",
    "2 requests withdrawn",
  ],
  [],
  ["3 working tasks canceled: T-71, T-72, T-80"],
];

export function registryDisconnectPreview(
  picked: readonly RegistryAgentRecord[],
): RegistryDisconnectPreview {
  return {
    agents: picked.map(({ id }, index) => ({
      id,
      stops: stops[index % stops.length] ?? [],
    })),
    stopPrompt: "Finish the work you are on in Rowanfield, then stop.",
  };
}

export function registryDisconnectRecords(targets: readonly { id: string }[]) {
  return targets.map(({ id }) => ({
    id,
    disconnected: {
      by: registryViewer.id,
      reason: "Disconnected by its administrator",
      at: "2026-11-30T10:02:00Z",
    },
  }));
}
