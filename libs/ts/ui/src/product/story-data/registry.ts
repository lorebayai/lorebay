import type { AgentDeparture, RegistryAgent } from "../agents/agent-registry";
import { agent, world } from "./world";

const lark = agent("lark");
if (!lark)
  throw new Error(
    "The shared role and departure examples need their sample agent",
  );

const agentTones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;

const harbor = agent("harbor");
const quill = agent("quill");
if (!harbor || !quill)
  throw new Error("The registry needs its shared working agents");

const moss = { id: "moss", name: "Moss", harness: "claude", tint: 2 } as const;
const ana = { name: "Ana Ruiz" } as const;
const annualPlans = "Annual plans";
const partnerLaunch = "Partner launch";

type SampleIdentity = Pick<RegistryAgent, "id" | "name" | "harness"> & {
  tint: keyof typeof agentTones;
};

function row(
  { id, name, harness, tint }: SampleIdentity,
  facts: Pick<RegistryAgent, "sponsor" | "state" | "seen" | "disconnected"> & {
    status: string;
    vendor: string;
    visibleSpaces: readonly string[];
    privateSpaces?: number;
  },
) {
  const { privateSpaces, visibleSpaces, ...rest } = facts;
  const visible = visibleSpaces.join("\u00a0· ");
  return {
    id,
    name,
    harness,
    letter: name.charAt(0),
    tone: agentTones[tint],
    visibleSpaces,
    spaces: privateSpaces
      ? `${visible}, +${String(privateSpaces)} private`
      : visible,
    ...rest,
  };
}

const harborRow = row(harbor, {
  vendor: "Claude",
  sponsor: harbor.sponsor,
  visibleSpaces: [annualPlans, "Ops"],
  status: "Working",
  state: { kind: "working" },
  seen: { minutes: 0 },
});
const quillRow = row(quill, {
  vendor: quill.vendor,
  sponsor: quill.sponsor,
  visibleSpaces: [annualPlans],
  status: "Working",
  state: { kind: "working" },
  seen: { minutes: 2 },
});
const larkRow = row(lark, {
  vendor: lark.vendor,
  sponsor: lark.sponsor,
  visibleSpaces: [annualPlans],
  status: "Idle 3 h",
  state: { kind: "idle", minutes: 180 },
  seen: { minutes: 25 },
});
const mossRow = row(moss, {
  vendor: "Claude",
  sponsor: ana.name,
  visibleSpaces: [annualPlans, partnerLaunch],
  status: "Waiting on Dana",
  state: { kind: "waiting", person: "Dana" },
  seen: { minutes: 60 },
});
const ledgerRow = row(
  { id: "ledger", name: "Ledger", harness: "Devin", tint: 3 },
  {
    vendor: "Devin",
    sponsor: "Dana Kim",
    visibleSpaces: [annualPlans],
    privateSpaces: 1,
    status: "Idle 1 d",
    state: { kind: "idle", minutes: 1_440 },
    seen: { yesterday: true },
  },
);
const briarRow = row(
  { id: "briar", name: "Briar", harness: "cursor", tint: 2 },
  {
    vendor: "Cursor",
    sponsor: "Priya Shah",
    visibleSpaces: [],
    status: "Disconnected",
    state: { kind: "disconnected" },
    seen: { day: "2026-11-12" },
    disconnected: { by: "Lorebay", on: "2026-11-12" },
  },
);

export const registryScenario = {
  lark,
  moss,
  ana,
  rows: [harborRow, quillRow, larkRow, mossRow, ledgerRow, briarRow],
  departure: {
    organization: world.org.name,
    agents: [
      { ...larkRow, sponsor: undefined, stops: [] },
      {
        ...mossRow,
        sponsor: undefined,
        stops: [
          `G-2 ${partnerLaunch} loses its agent`,
          "1 working task canceled: T-65",
          "1 planned task returned for another agent: T-68",
          "2 requests withdrawn",
        ],
      },
    ],
    stopPrompt: `Stop any work you are doing for ${world.org.name}.`,
  } satisfies AgentDeparture,
} as const;

export const roleCapExample = {
  option: {
    id: "reader",
    label: "Reader",
    description: "Reads in every space",
  },
  impact: {
    agents: [registryScenario.lark, registryScenario.moss].map(
      ({ name, harness, tint }) => ({ name, harness, tone: agentTones[tint] }),
    ),
    passes: `Their work passes to ${registryScenario.ana.name.split(" ")[0] ?? registryScenario.ana.name}`,
  },
};
