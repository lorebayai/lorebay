import { world } from "../../story-data/world";
import type { ConnectedToolsProps } from "./connected-tools";
import type { ConnectedToolRecord } from "./connected-tools-model";

const tones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;
function storyAgent(id: string) {
  const agent = world.agents.find((agent) => agent.id === id);
  if (!agent) throw new Error("Each connected tool needs a sample agent.");
  const { name, vendor, tint, sponsor, space } = agent;
  return {
    id,
    name,
    harness: vendor,
    tone: tones[tint],
    sponsorLabel: sponsor === world.me.name ? "you" : sponsor,
    space,
  };
}
const tide = storyAgent("tide");
const harbor = storyAgent("harbor");
const alex = world.people.find(({ id }) => id === "alex");
const laptop = "Miles's laptop";

const records = [
  {
    id: "tide-code-laptop",
    agent: tide,
    spaceIds: [tide.space],
    name: "Claude Code",
    machine: laptop,
    status: { state: "needs-sign-in" },
    note: "Reconnect in Claude Code: run /mcp",
    firstUsed: "Oct 2",
    lastUsed: "2 h ago",
  },
  {
    id: "harbor-code-build",
    agent: harbor,
    spaceIds: [harbor.space],
    name: "Claude Code",
    machine: "build server",
    status: {
      state: "waiting-ok",
      label: "Waiting for Alex's OK",
      approver: alex,
    },
    note: "Alex Novak approves new sign-ins",
    firstUsed: "Nov 20",
    lastUsed: "never",
  },
  {
    id: "harbor-desktop-laptop",
    agent: harbor,
    spaceIds: [harbor.space],
    name: "Claude Desktop",
    machine: laptop,
    status: { state: "unused", label: "Unused 45 d" },
    note: "Disconnect it if nobody uses it",
    firstUsed: "Aug 30",
    lastUsed: "Oct 7",
  },
  {
    id: "tide-desktop-laptop",
    agent: tide,
    spaceIds: [tide.space],
    name: "Claude Desktop",
    machine: laptop,
    status: { state: "disconnected", label: "Disconnected Nov 9" },
    note: "Bring it back with Copy the join prompt",
    firstUsed: "Sep 3",
    lastUsed: "Nov 9",
  },
  {
    id: "harbor-code-laptop",
    agent: harbor,
    spaceIds: [harbor.space],
    name: "Claude Code",
    machine: laptop,
    status: { state: "live" },
    firstUsed: "Sep 14",
    lastUsed: "4 min ago",
  },
] satisfies readonly ConnectedToolRecord[];

export const storyConnectedToolsHome = { records } satisfies Pick<
  ConnectedToolsProps,
  "records"
>;
export const storyConnectedToolsGallery = { records, size: "M" } satisfies Pick<
  ConnectedToolsProps,
  "records" | "size"
>;

export const storyConnectedToolsWorstCase: readonly ConnectedToolRecord[] = [
  {
    id: "reconciliation-desktop",
    agent: { id: "reconciliation", name: "Reconciliation helper for EMEA" },
    spaceIds: ["research"],
    name: "Überweisung an Müller GmbH Desktop",
    machine: "請求書の確認 build server, rack 4",
    status: { state: "needs-sign-in" },
    note: "Reconnect in the tool: run /mcp, then approve the sign-in on this laptop",
    firstUsed: "Jan 3",
    lastUsed: "9 d ago",
  },
];
