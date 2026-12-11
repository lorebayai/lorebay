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
    sign_ins: [
      {
        last_used_at:
          agent.id === "tide" ? "2026-11-12T15:40:00Z" : "2026-11-30T10:00:00Z",
      },
    ],
    disconnected:
      agent.id === "tide"
        ? {
            by: null,
            reason: "disconnected by Lorebay",
            at: "2026-11-12T16:10:00Z",
          }
        : null,
  };
});

const slug = (name: string) => name.toLowerCase().replaceAll(/\W+/gu, "-");

const manySpaces = [
  "Annual plans",
  "Ops & support",
  "Crew launch",
  "Customer research",
  "Pricing and packaging for next year",
  "Hiring",
  "Brand refresh",
  "Weekly numbers",
  "Support handbook",
  "Partner launch",
  "Data cleanup",
  "Office move",
].map((name) => ({
  id: world.spaces.find((space) => space.name === name)?.id ?? slug(name),
  name,
}));

const moreAgents: readonly (Pick<RegistryAgentRecord, "name" | "status"> & {
  vendor: string;
  sponsor: string;
  spaces: number;
  hidden?: number;
})[] = [
  {
    name: "Quarterly renewals and supplier paperwork researcher",
    vendor: "Claude Code",
    sponsor: "Maximiliana Featherstonehaugh-Oyelaran",
    spaces: 12,
    hidden: 3,
    status: "waiting_on",
  },
  {
    name: "support-inbox-triage-and-escalations-nightly",
    vendor: "Codex",
    sponsor: "Bo Li",
    spaces: 5,
    status: "failed",
  },
  ...["Moss", "Tern", "Cedar", "Briar", "Ledger", "Finch", "Wren"].map(
    (name, index) => ({
      name,
      vendor: index % 2 ? "Codex" : "Claude Code",
      sponsor: index % 3 ? "Priya Nair" : "Elena Ortiz",
      spaces: (index % 3) + 1,
      status: index % 2 ? ("idle" as const) : ("working" as const),
    }),
  ),
];

export const registryLargeItems: readonly RegistryAgentRecord[] = [
  ...moreAgents.map(
    ({ name, vendor, sponsor, spaces, hidden = 0, status }) => ({
      id: slug(name),
      name,
      vendor: {
        code: vendor === "Codex" ? "codex" : "claude-code",
        name: vendor,
      },
      sponsor: {
        id:
          world.people.find(({ name }) => name === sponsor)?.id ??
          slug(sponsor),
        name: sponsor,
      },
      spaces: manySpaces.slice(0, spaces),
      private_spaces: hidden,
      status,
      last_task_at: "2026-11-30T07:00:00Z",
      sign_ins: [{ last_used_at: "2026-11-30T09:20:00Z" }],
      disconnected: null,
    }),
  ),
  ...registryItems,
];

export const registryStatusDetails = Object.fromEntries(
  registryLargeItems
    .filter(({ status }) => status === "waiting_on")
    .map(({ id }) => [id, { who: "Dana Brooks" }]),
);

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
