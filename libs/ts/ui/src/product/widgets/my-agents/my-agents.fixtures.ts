import { world } from "../../story-data/world";
import type {
  MyAgentsProps,
  MyAgentsRecord,
  MyAgentsRequest,
} from "./my-agents";

const tones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;
const hours: Record<string, readonly number[]> = {
  harbor: [0, 0, 0, 0, 0, 0, 0, 2, 5, 8, 6],
  tide: [0, 0, 0, 2, 3, 1, 0, 0, 0, 0, 0],
};
const ageUnits: Record<string, number> = { min: 1, h: 60, d: 1_440 };

const requests = world.requests.map(
  (request): MyAgentsRequest & { agent: string } => {
    const [age, unit = "min"] = request.age.split(" ");
    const targetTask =
      "task" in request && world.tasks.find(({ key }) => key === request.task);
    const details = {
      id: request.id,
      agent: request.agent,
      question: request.q,
      age: request.age,
      ageMinutes: Number(age) * (ageUnits[unit] ?? 1),
      blocking: "blocking" in request && request.blocking,
      figure: request.fig,
      target: targetTask
        ? { key: targetTask.key, title: targetTask.title }
        : "goal" in request
          ? request.goal
          : undefined,
    };
    return request.kind === "Question"
      ? {
          ...details,
          kind: request.kind,
          options: request.options.map((label, index) => ({
            id: String(index + 1),
            label,
          })),
        }
      : { ...details, kind: request.kind };
  },
);

const records: readonly MyAgentsRecord[] = world.agents
  .filter(({ sponsor }) => sponsor === "Miles Carter")
  .map((agent) => {
    const { id, name, tint, space, vendor } = agent;
    const task = world.tasks.find(
      (task) =>
        task.agent === name &&
        ["Working", "Quiet", "Waiting"].includes(task.state),
    );
    const spaceName =
      world.spaces.find(({ id }) => id === space)?.name ?? space;
    const harbor = id === "harbor";
    const writes = hours[id] ?? [];
    return {
      id,
      name,
      harness: vendor,
      tone: tones[tint],
      spaceIds: [space],
      requests: requests.filter(({ agent }) => agent === name),
      status: {
        state: task?.state === "Quiet" ? "quiet" : task ? "working" : "idle",
      },
      age: task?.age ?? "1 d",
      task: task && {
        key: task.key,
        title: task.title,
        space:
          world.spaces.find(({ id }) => id === task.space)?.name ?? spaceName,
      },
      update: task?.state === "Working" ? task.now : undefined,
      spend: harbor
        ? { kind: "subscription" }
        : { kind: "stopped", lastReported: "Nov 17", age: "4 d" },
      trackRecord: harbor
        ? { firstTime: 7, reviewed: 9, returned: 2, declined: 0 }
        : { firstTime: 4, reviewed: 5, returned: 1, declined: 0 },
      toolCount: harbor ? 3 : 1,
      reconnectTool: harbor ? undefined : "Claude Code",
      writes: writes.map((value, hour) => ({
        id: String(hour),
        label: `${String(hour).padStart(2, "0")}:00`,
        value,
        incomplete: hour === writes.length - 1,
      })),
    };
  });

export const storyMyAgentsHome = { records } satisfies Pick<
  MyAgentsProps,
  "records"
>;
export const storyMyAgentsGallery = { records, size: "M" } satisfies Pick<
  MyAgentsProps,
  "records" | "size"
>;

export const storyMyAgentsWorstCase: readonly MyAgentsRecord[] = [
  {
    id: "reconciliation",
    name: "Reconciliation helper for EMEA",
    spaceIds: ["research"],
    status: { state: "idle" },
    requests: [
      {
        id: "emea-approval",
        kind: "Approval",
        question: "Überweisung an Müller GmbH",
        age: "9 d",
        ageMinutes: 12_960,
        figure: "$1,240,000.00",
      },
    ],
  },
  {
    id: "pixel",
    name: "Pixel",
    spaceIds: ["research"],
    harness: "Cursor",
    status: { state: "failed" },
    age: "3 h",
    update: "Couldn't match the brand colors",
  },
  {
    id: "lark",
    name: "Lark",
    spaceIds: ["crew"],
    harness: "ChatGPT",
    status: { state: "quiet" },
    age: "4 h",
  },
  {
    id: "moss",
    name: "Moss",
    spaceIds: ["research"],
    harness: "Claude Code",
    status: { state: "waiting", who: "Dana Brooks" },
    age: "1 d",
    update: "請求書の確認",
  },
  {
    id: "briar",
    name: "Briar",
    spaceIds: ["research"],
    harness: "ChatGPT",
    status: { state: "blocked", who: "T-3" },
    age: "2 h",
  },
  {
    id: "juno",
    name: "Juno",
    spaceIds: ["research"],
    harness: "Claude Code",
    status: { state: "working" },
    age: "4 min",
    update:
      "Before we pay anything this month, can you confirm that every vendor invoice in the October and November batches has been matched against its purchase order, that the three disputed Tidewater lines are settled, and that nothing in the EMEA ledger is still marked as pending review?",
  },
  {
    id: "scout",
    name: "Scout",
    spaceIds: ["ops"],
    harness: "Cursor",
    status: { state: "working" },
    age: "12 min",
    update: "EU FAQ drafted",
  },
  {
    id: "echo",
    name: "Echo",
    spaceIds: ["research"],
    harness: "Codex",
    status: { state: "idle" },
    age: "3 d",
  },
  {
    id: "tern",
    name: "Tern",
    spaceIds: ["research"],
    harness: "Devin",
    status: { state: "idle" },
    age: "9 d",
  },
];
