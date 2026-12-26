import { formats } from "../../../format";
import type { TileProps } from "../../../primitives/tile";
import { agent, world } from "../../story-data/world";
import type { AgentRowProps } from "./agent-row";

type RosterAgent = Extract<AgentRowProps, { variant?: "roster" }>;
type ActivityUsage = NonNullable<RosterAgent["activity"]>["usage"];

const tones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;

function identity(
  name: string,
): Pick<RosterAgent, "name" | "tone" | "harness"> {
  const knownAgent = agent(name);
  const tone = knownAgent && tones[knownAgent.tint];
  return { name, tone, harness: knownAgent?.harness };
}

function activity(
  writes: number[],
  usage: ActivityUsage,
  spaces = 1,
  tools = 1,
): RosterAgent["activity"] {
  return {
    hours: writes.map((value, i) => ({
      time: formats("en").clockTime(`${String(i + 9)}:00`),
      writes: value,
    })),
    scale: 7,
    usage,
    spaces,
    tools,
  };
}

function task(key: string) {
  const match = world.tasks.find((item) => item.key === key);
  if (!match)
    throw new Error(
      "Agent activity rows need the task that the agent is working on.",
    );
  return match;
}

function requestDecision(id: string): Pick<RosterAgent, "decision" | "age"> {
  const match = world.requests.find((item) => item.id === id);
  if (!match)
    throw new Error(
      "A waiting agent row needs the request that is blocking its work.",
    );
  return {
    age: match.age,
    decision: {
      kind: "ask",
      id: match.id,
      question: match.q,
      options: match.options
        .filter((label) => label !== "Write my own answer")
        .map((label) => ({ label })),
      allowCustom: true,
      onAnswer() {},
    },
  };
}

const tide: RosterAgent = {
  ...identity("Tide"),
  harness: "claude-code",
  status: { state: "waiting-you" },
  task: { title: "Customer interview round" },
  space: "Customer research",
  activity: activity(
    [3, 4, 2, 2, 1, 0, 0],
    [
      { value: "9%", text: " of its Claude usage allowance" },
      { text: "1 h ago" },
    ],
  ),
  ...requestDecision("r8"),
};

const harbor: RosterAgent = {
  ...identity("Harbor"),
  status: { state: "waiting-you" },
  task: task("T-22"),
  space: "Crew launch",
  activity: activity(
    [1, 2, 5, 7, 3, 1, 1],
    [{ value: "$4.10", text: " today" }, { text: "20 min ago" }],
  ),
  ...requestDecision("r14"),
};

const worstName = "Accounts-Payable-Reconciler-West";

export const roster = [tide, harbor];

export const rosterStates = {
  "Waiting on you": harbor,
  Failed: {
    ...harbor,
    status: { state: "failed" },
    age: "1 d",
    task: task("T-29"),
    activity: activity(
      [0, 0, 1, 0, 0, 0, 0],
      [{ value: "$0.40", text: " today" }, { text: "1 d ago" }],
    ),
    decision: {
      kind: "copy",
      label: "Copy a prompt to retry",
      quote: task("T-29").now,
      prompt:
        "Retry opening crew-launch-preview.key for T-29 Crew launch preview.",
      onCopy: () =>
        copyPrompt(
          "Retry opening crew-launch-preview.key for T-29 Crew launch preview.",
        ),
    },
  },
  Quiet: {
    ...tide,
    status: { state: "quiet", since: "6 h" },
    age: undefined,
    task: task("T-46"),
    space: "Ops & support",
    activity: activity(
      [2, 1, 0, 0, 0, 0, 0],
      [
        { value: "9%", text: " of its Claude usage allowance" },
        { text: "6 h ago" },
      ],
    ),
    decision: {
      kind: "copy",
      label: "Copy a prompt for Tide",
      note: "Paste it into Tide's chat.",
      prompt: "Tide, resume T-46 Support macros and report what is next.",
      onCopy: () =>
        copyPrompt("Tide, resume T-46 Support macros and report what is next."),
    },
  },
  "Waiting on Miles": {
    ...harbor,
    status: { state: "waiting", who: "Miles Carter" },
    age: "3 h",
    task: task("T-48"),
    space: "Customer research",
    activity: activity(
      [0, 1, 2, 1, 0, 0, 0],
      [{ value: "$1.30", text: " today" }, { text: "3 h ago" }],
    ),
    decision: undefined,
  },
  Blocked: {
    ...identity("Scout"),
    status: { state: "blocked", who: "T-41" },
    age: "2 h",
    task: task("T-45"),
    space: "Ops & support",
    activity: activity(
      [1, 0, 0, 0, 0, 0, 0],
      [{ value: "$1.20", text: " today" }, { text: "2 h ago" }],
    ),
  },
  Working: {
    ...harbor,
    status: { state: "working" },
    age: "20 min",
    task: task("T-47"),
    space: "Customer research",
    decision: { kind: "quote", quote: task("T-47").now, age: "20 min ago" },
  },
  Idle: {
    ...identity("Quill"),
    status: { state: "idle", since: "3 d" },
    space: "Crew launch",
    activity: activity(
      [0, 0, 0, 0, 0, 0, 0],
      [{ text: "Nothing reported today" }],
      1,
      2,
    ),
  },
  Sample: {
    name: "Your agent",
    harness: "Claude",
    status: { state: "working" },
    age: "18 min",
    task: { key: "T-1", title: "Draft the launch email" },
    activity: activity(
      [1, 3, 5, 5, 7, 5, 3],
      [{ value: "$0.80", text: " today" }],
    ),
    sample: true,
  },
  "No space yet": {
    ...identity("Harbor"),
    status: { state: "idle" },
    connection: "no space yet",
  },
  "Worst case": {
    name: worstName,
    harness: "Codex",
    status: { state: "waiting-you" },
    age: "1 d",
    task: {
      key: "T-1284",
      title:
        "Refunds for partner orders shipped outside the EU before the holiday cutoff",
    },
    space: "Ops & support",
    activity: activity(
      [7, 7, 6, 7, 7, 5, 7],
      [{ value: "$9,999.99", text: " today" }, { text: "1 min ago" }],
      41,
    ),
    decision: {
      kind: "ask",
      id: "october-payment-approval",
      question:
        "Pay aleksandra.wisniewska-kowalczyk@northwind-industries.example.com $10,000 for October?",
      options: [{ label: "Approve" }, { label: "Decline" }],
      allowCustom: true,
      onAnswer() {},
    },
  },
} satisfies Record<string, RosterAgent>;

type CompactAgent = Extract<AgentRowProps, { variant: "compact" }>;

export const compactExamples: readonly Omit<CompactAgent, "variant">[] = [
  {
    ...identity("Tide"),
    harness: "claude-code",
    status: { state: "waiting-you" },
  },
  { ...identity("Harbor"), status: { state: "waiting-you" } },
  { ...identity("Scout"), status: { state: "waiting", who: "Dana Brooks" } },
  { ...identity("Quill"), status: { state: "idle", since: "3 h" } },
];

export const compactWorst: typeof compactExamples = [
  {
    name: worstName,
    harness: "Codex",
    status: { state: "waiting", who: "Aleksandra Wiśniewska-Kowalczyk" },
  },
  { ...identity("Harbor"), status: { state: "failed" } },
  {
    name: "账务助手",
    harness: "Codex",
    status: { state: "blocked", who: "T-1284" },
  },
  { name: "Q", harness: "Claude", status: { state: "idle", since: "312 d" } },
];

export const joinSpaces: {
  id: string;
  name: string;
  tone: TileProps["tone"];
}[] = world.spaces.map(({ id, name, tint }) => ({
  id,
  name,
  tone: tones[tint],
}));

export function copyPrompt(prompt: string) {
  return navigator.clipboard.writeText(prompt);
}
