import { scenarioAgents } from "./scenario-cast";
import { world } from "./world";

export type ListTask = Omit<(typeof world.tasks)[number], "state"> & {
  state: (typeof world.tasks)[number]["state"] | "Returned";
};

export const researchTasks: readonly ListTask[] = [
  ...world.tasks.filter((task) => task.space === "research"),
  {
    key: "T-49",
    title: "Refunds batch 4",
    agent: "Harbor",
    space: "research",
    state: "Planned",
    now: "Starts after T-41",
    age: "",
  },
  {
    key: "T-50",
    title: "Partner FAQ",
    agent: "Tide",
    space: "research",
    state: "Done",
    now: "Answered 12 questions",
    age: "1 d",
  },
  {
    key: "T-69",
    title: "Refund email macros",
    agent: "Harbor",
    space: "research",
    state: "Returned",
    now: "Miles returned v1: check answer 9 against the cap",
    age: "5 h",
  },
];
export const researchTaskArrivals: readonly ListTask[] = [
  {
    key: "T-52",
    title: "Holiday returns",
    agent: "Harbor",
    space: "research",
    state: "Working",
    now: "Reading the returns window",
    age: "1 min",
  },
  {
    key: "T-67",
    title: "Escalation list",
    agent: "Tide",
    space: "research",
    state: "Working",
    now: "Listing open escalations",
    age: "1 min",
  },
  {
    key: "T-54",
    title: "Refund audit",
    agent: "Harbor",
    space: "research",
    state: "Working",
    now: "Pulling last month's refunds",
    age: "now",
  },
];

export const worstResearchTasks: readonly ListTask[] = [
  ...researchTasks,
  ...Array.from({ length: 12 }, (_, i): ListTask => ({
    key: `T-${String(301 + i)}`,
    title:
      i === 0
        ? "Reconcile October refunds for Tidewater Print and three partner accounts in the EU"
        : `Partner follow-up ${String(i)}`,
    agent: i === 0 ? scenarioAgents.emea.name : i % 3 === 2 ? "Tide" : "Harbor",
    space: "research",
    state: "Working",
    age: i === 0 ? "22 h" : `${String((i + 1) * 9)} min`,
    now: i === 0 ? "Matched 41 of 96 orders" : "Reading the partner thread",
  })),
];

export const searchTasks = [
  {
    key: "T-55",
    title: "Refresh the vendor list",
    agent: "Scout",
    space: "ops",
    now: "Added 3 vendors",
  },
  {
    key: "T-56",
    title: "Check the partner list",
    agent: "Harbor",
    space: "research",
    now: "Confirmed all 14 partners",
  },
] as const;

export const searchFiles = [
  {
    name: "partner-list-signed.pdf",
    size: "96 KB",
    by: world.me.name,
    space: "research",
  },
  { name: "vendor-list-nov.csv", size: "14 KB", by: "Scout", space: "ops" },
  {
    name: "supplier-list.xlsx",
    size: "220 KB",
    by: "Dana Brooks",
    space: "ops",
  },
] as const;

export const longForecast = {
  id: "vendor-payments-reconciliation",
  kind: "PDF",
  age: "4 min",
  name: "q4-vendor-payments-reconciliation-final-final-v7-signed.pdf",
  size: "1.2 MB",
  by: "Dana Brooks",
  space: "ops",
} as const;

type ExampleTask = ListTask & {
  state: Exclude<ListTask["state"], "Delivered" | "To review">;
};

export function isExampleTask(task: ListTask): task is ExampleTask {
  return task.state !== "Delivered" && task.state !== "To review";
}

export const longLaunchDeck = {
  id: "international-launch-deck",
  name: "crew-launch-kit-americas-emea-apac-2026.key",
  kind: "Keynote",
  by: "Lark",
  size: "1.6 MB",
  age: "1 d",
  space: "crew",
} as const;

const listKeys = ["T-41", "T-29", "T-46", "T-47", "T-48"];
export const sampleTaskRows = [
  ...listKeys.flatMap((key) => world.tasks.filter((task) => task.key === key)),
  ...researchTasks.filter(({ key }) => ["T-49", "T-50", "T-69"].includes(key)),
].filter(isExampleTask);

const opsTaskSamples = [
  {
    key: "T-70",
    title: "Check refunded orders",
    agent: "Harbor",
    state: "Working",
    space: "ops",
    now: "Matched the first 12 orders",
    age: "10 min",
  },
  {
    key: "T-71",
    title: "Open the October invoice export",
    agent: "Scout",
    state: "Failed",
    space: "ops",
    now: "Can't open the export",
    age: "1 d",
  },
] as const satisfies readonly ListTask[];

function withSponsor(task: ExampleTask) {
  return {
    ...task,
    sponsor:
      world.agents.find(({ name }) => name === task.agent)?.sponsor ??
      world.me.name,
  };
}

export const researchListRows = researchTasks
  .filter(isExampleTask)
  .map(withSponsor);
export const researchStressRows = worstResearchTasks
  .filter(isExampleTask)
  .map(withSponsor);
export const researchPaginationRows = [
  ...researchStressRows,
  ...Array.from({ length: 1_284 - researchStressRows.length }, (_, index) =>
    withSponsor({
      key: `T-${String(2000 + index)}`,
      title: `Review partner follow-up ${String(index + 1)}`,
      agent: index % 2 ? "Tide" : "Harbor",
      space: "research",
      state: "Working",
      now: "Reading the partner thread",
      age: `${String(index + 30)} min`,
    }),
  ),
];

const longTask = worstResearchTasks.find(({ key }) => key === "T-301");
if (!longTask || !isExampleTask(longTask))
  throw new Error("The detail example needs a long sample task.");

function detailTask(task: ExampleTask) {
  const request = world.requests.find(
    (row) => "task" in row && row.task === task.key && row.space === task.space,
  );
  const location = world.spaces.find(({ id }) => id === task.space);
  const scope = location?.name ?? task.space;
  const taskPath = `https://lorebay.example.com/${world.org.slug}/${task.space}/tasks`;
  return {
    ...withSponsor(task),
    code: task.key,
    url: `${taskPath}/${task.key}`,
    spaceLabel: scope,
    spacePath: taskPath,
    organization: world.org.name,
    request: request && {
      title: request.fig ? `${request.q} · ${request.fig}` : request.q,
      href: `/${world.org.slug}/home/inbox?request=${request.id}`,
    },
    waitingOn: task.key === "T-38" ? "Dana Brooks" : undefined,
    started: "Nov 20",
    visibleTo: `Everyone in ${scope}`,
  };
}

const opsTaskRows: readonly ListTask[] = [
  ...world.tasks.filter(({ space }) => space === "ops"),
  ...opsTaskSamples,
];
export const panelTaskRows = opsTaskRows.filter(isExampleTask).map(detailTask);
export const longPanelTask = detailTask(longTask);

type PhoneTask = (typeof panelTaskRows)[number] & {
  state: "Waiting" | "Failed" | "Working";
};

export const phoneTaskRows = panelTaskRows.filter(
  (task): task is PhoneTask =>
    task.state === "Waiting" ||
    task.state === "Failed" ||
    task.state === "Working",
);
