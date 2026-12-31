import { person, scenarioPeople, world } from "@lorebay/ui/story-data";
import { blockingAgentTask, failedAgentTask } from "./agent-status";
import type {
  RegistryAgentRecord,
  RegistryDisconnectPreview,
  RegistryStatusDetail,
} from "../views/agents/agents-registry/model";
import { requiredFixture } from "./required-fixture";

export const registryViewer = requiredFixture(person("jordan"), "Jordan Ellis");
export const registryNamespace = {
  id: world.org.id,
  slug: world.org.slug,
  name: world.org.name,
};
export const registryAsOf = Date.parse("2026-11-30T10:02:00Z");
const lastSeenByAgent: Readonly<Record<string, string>> = {
  harbor: "2026-11-30T10:02:00Z",
  quill: "2026-11-30T10:00:00Z",
  lark: "2026-11-30T09:37:00Z",
  scout: "2026-11-29T10:02:00Z",
  tide: "2026-11-12T15:40:00Z",
};

const lastTaskByAgent: Readonly<Record<string, string>> = {
  harbor: "2026-11-30T09:15:00Z",
  quill: "2026-11-30T10:00:00Z",
  lark: "2026-11-30T09:30:00Z",
  scout: "2026-11-29T10:02:00Z",
  tide: "2026-11-12T15:40:00Z",
};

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
    vendor: {
      code: agent.harness.startsWith("claude") ? "claude" : agent.harness,
      harness: agent.harness,
      name: agent.vendor,
    },
    sponsor: { id: sponsor.id, name: sponsor.name },
    spaces: [{ id: space.id, name: space.name }],
    work: agent.id === "quill" ? failedAgentTask.title : undefined,
    private_spaces: agent.id === "scout" ? 1 : 0,
    status:
      agent.id === "quill"
        ? "working"
        : agent.id === "lark"
          ? "waiting_on_you"
          : "idle",
    last_task_at: lastTaskByAgent[agent.id] ?? "2026-11-30T09:00:00Z",
    sign_ins: [
      {
        last_used_at: lastSeenByAgent[agent.id] ?? "2026-11-30T09:02:00Z",
      },
    ],
    disconnected:
      agent.id === "tide"
        ? {
            by: null,
            actor: { kind: "product" },
            at: "2026-11-12T16:10:00Z",
          }
        : null,
  };
});

export const registryFailedAndBlocked = registryItems.map(
  (item): RegistryAgentRecord =>
    item.id === "harbor"
      ? { ...item, status: "failed" }
      : item.id === "quill" || item.id === "scout"
        ? { ...item, status: "blocked" }
        : item,
);

export const registryBlockedDetails = {
  quill: { blockingTask: blockingAgentTask },
} satisfies Record<string, RegistryStatusDetail>;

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
    status: "quiet",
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
        code: vendor === "Codex" ? "codex" : "claude",
        harness: vendor === "Codex" ? "codex" : "claude-code",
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
  registryLargeItems.flatMap((item): [string, RegistryStatusDetail][] => {
    if (item.status === "waiting_on") {
      return [[item.id, { who: "Dana Brooks" }]];
    }
    if (item.status === "quiet") {
      return [[item.id, { since: "4 h" }]];
    }
    return [];
  }),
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
      actor: { kind: "you" as const },
      at: "2026-11-30T10:02:00Z",
    },
  }));
}

const rosterSponsors = [
  ...world.people,
  ...Object.values(scenarioPeople),
  ...[
    "Rosa Park",
    "Vivian Hughes",
    "Sana García",
    "Sasha Morgan",
    "Tobi Nguyen",
    "Wes Lin",
    "Val Hughes",
  ].map((name) => ({ id: slug(name), name })),
];
export const registryFull = rosterSponsors.flatMap((sponsor, index) =>
  registryItems.slice(0, 3).map((agent, shift): RegistryAgentRecord => ({
    ...agent,
    id: `${sponsor.id}-${agent.id}`,
    sponsor,
    status:
      shift === 2
        ? index % 4 === 0
          ? "waiting_on_you"
          : "waiting_on"
        : agent.status,
    disconnected:
      shift === 1 && index % 6 === 0
        ? (registryItems.find(({ disconnected }) => disconnected)
            ?.disconnected ?? null)
        : null,
  })),
);

export const registryFullDetails = Object.fromEntries(
  registryFull
    .filter(({ status }) => status === "waiting_on")
    .map(({ id }) => [id, { who: world.me.name }]),
);
