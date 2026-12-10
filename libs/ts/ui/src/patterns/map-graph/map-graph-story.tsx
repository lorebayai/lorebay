import {
  ArrowUp,
  Circle,
  CircleCheck,
  CircleSlash,
  CircleX,
  Target,
} from "lucide-react";
import { Icon } from "../../icon";
import { StateChip } from "../../primitives/state-chip";
import { Tile } from "../../primitives/tile";
import { FigureTray } from "../figure/figure-tray-story";
import { MapGraph, type MapGraphProps } from "./map-graph";
import styles from "./map-graph-stories.module.css";

type CheckState = "passed" | "failed" | "says" | "unchecked";

export interface StoryGoal {
  name: string;
  space: string;
  due: string;
  state: "off" | "risk" | "proposed";
  passed: number;
  says: number;
  total: number;
  checks: readonly {
    key: string;
    text: string;
    state: CheckState;
    by?: string;
    when?: string;
    proof?: string;
  }[];
}

export interface StoryTask {
  key: string;
  title: string;
  agent: string;
  state:
    | "Failed"
    | "Working"
    | "Done"
    | "To review"
    | "Delivered"
    | "Waiting"
    | "Planned";
  now: string;
  age: string;
  check?: string;
}

const crewLaunchGoal: StoryGoal = {
  name: "Crew launch",
  space: "Crew launch",
  due: "Dec 10",
  state: "off",
  passed: 0,
  says: 1,
  total: 3,
  checks: [
    {
      key: "C-1",
      text: "Plan limits match the shipped plan sheet",
      state: "failed",
      proof: "the Crew plan sheet",
      by: "Priya Nair",
      when: "Nov 20",
    },
    {
      key: "C-2",
      text: "Eight launch assets checked",
      state: "says",
      proof: "the launch asset checklist",
      by: "Harbor",
      when: "Nov 19",
    },
    {
      key: "C-3",
      text: "Clear for non-technical buyers",
      state: "unchecked",
      proof: "the FAQ and launch emails",
    },
  ],
};

const crewLaunchTasks: readonly StoryTask[] = [
  {
    key: "T-29",
    title: "Crew launch preview",
    agent: "Harbor",
    state: "Failed",
    now: "Can't open crew-launch-preview.key",
    age: "1 d",
    check: "C-1",
  },
  {
    key: "T-19",
    title: "Crew FAQ and emails",
    agent: "Harbor",
    state: "To review",
    now: "The FAQ and both launch emails match the Crew plan sheet.",
    age: "1 d",
    check: "C-3",
  },
  {
    key: "T-22",
    title: "Launch email schedule",
    agent: "Harbor",
    state: "Waiting",
    now: "Waiting on Elena: which send date?",
    age: "14 h",
    check: "C-2",
  },
];

const financeGoal: StoryGoal = {
  name: "Reconcile every vendor invoice from the October and November batches before the year closes",
  space: "Ops & support",
  due: "Dec 30",
  state: "risk",
  passed: 1,
  says: 0,
  total: 3,
  checks: [
    {
      key: "W-1",
      text: "Every October invoice matched to a payment, including the ones paid from the two EMEA accounts",
      state: "passed",
      by: "Dana Brooks",
      when: "Nov 12",
    },
    {
      key: "W-2",
      text: "November batch matched",
      state: "failed",
      by: "Reconciliation helper for EMEA",
      when: "Nov 20",
    },
    {
      key: "W-3",
      text: "Variance under 2%",
      state: "unchecked",
      proof: "the closing report",
    },
  ],
};

function invoiceTask(
  key: string,
  title: string,
  state: StoryTask["state"],
  now: string,
  age: string,
  check: string,
  agent = "Reconciliation helper for EMEA",
): StoryTask {
  return { key, title, state, now, age, check, agent };
}

const financeTasks = [
  invoiceTask(
    "T-61",
    "Überweisung an Müller GmbH",
    "Failed",
    "Bank rejected the IBAN",
    "2 h",
    "W-2",
  ),
  invoiceTask(
    "T-62",
    "請求書の確認",
    "Working",
    "Read 40 of 112",
    "8 min",
    "W-2",
  ),
  invoiceTask(
    "T-63",
    "Match Tidewater invoices",
    "Done",
    "Matched 14",
    "1 d",
    "W-2",
    "Scout",
  ),
  invoiceTask(
    "T-64",
    "Match Harbor freight invoices",
    "Working",
    "Matched 3 of 9",
    "30 min",
    "W-2",
    "Scout",
  ),
  invoiceTask(
    "T-65",
    "Chase missing credit notes",
    "Waiting",
    "Waiting on Dana: which vendors owe credit notes?",
    "5 h",
    "W-2",
  ),
  invoiceTask(
    "T-66",
    "Split the EMEA batch",
    "Planned",
    "Starts Monday",
    "",
    "W-2",
  ),
  invoiceTask(
    "T-67",
    "Rerun the match",
    "Planned",
    "After T-61",
    "",
    "W-2",
    "Scout",
  ),
  invoiceTask(
    "T-68",
    "October close notes",
    "Done",
    "Filed",
    "9 d",
    "W-1",
    "Scout",
  ),
];

const holidayGoal: StoryGoal = {
  name: "Holiday cover for partner calls",
  space: "Customer research",
  due: "Dec 18",
  state: "proposed",
  passed: 0,
  says: 0,
  total: 0,
  checks: [],
};

const holidayTasks = [
  {
    key: "T-52",
    title: "Draft the holiday rota",
    agent: "Tide",
    state: "Working",
    now: "Asked 4 of 6 people",
    age: "1 h",
  },
] satisfies StoryTask[];

export const storyMaps = {
  partner: {
    title: crewLaunchGoal.name,
    goal: crewLaunchGoal,
    tasks: crewLaunchTasks,
  },
  finance: { title: "Ops & support", goal: financeGoal, tasks: financeTasks },
  holiday: { title: "Holiday cover", goal: holidayGoal, tasks: holidayTasks },
};

const coverReview = {
  id: "cover-review",
  label: "waiting on Ana",
  icon: <Icon icon={ArrowUp} />,
  mark: (
    <Tile letter="A" size="xs" style={{ borderRadius: "var(--radius-full)" }} />
  ),
  detail: "1 d",
};

export const storyTrees = {
  team: {
    levels: "tree",
    name: "Spring field guide",
    root: <strong>Spring field guide</strong>,
    nodes: [
      {
        id: "lead",
        title: "Design lead",
        children: [
          { id: "illustration", title: "Illustrator", links: [coverReview] },
          { id: "editing", title: "Copy editor" },
        ],
      },
      {
        id: "layout",
        title: "Layout",
        badges: ["Page 4 blocked by page 3"],
        folded: [
          { id: "cover", title: "Cover layout" },
          { id: "index", title: "Index layout" },
        ],
      },
    ],
    footer: {
      label: "Outside the plan",
      items: [{ id: "poster", title: "Trailhead poster" }],
    },
  },
  nobody: {
    levels: "tree",
    name: "Spring field guide",
    root: <strong>Spring field guide</strong>,
    nodes: [{ id: "unassigned", title: "Nobody leads this yet", muted: true }],
  },
  wideTeam: {
    levels: "tree",
    name: "Spring field guide",
    root: <strong>Spring field guide</strong>,
    nodes: [
      {
        id: "illustration",
        title: "Illustration planning for the spring field guide front cover",
        quote: "The main cover sketch still needs a decision on the palette.",
        links: [
          coverReview,
          {
            id: "plant-colors",
            label: "waiting on Jules for the plant colors",
            icon: <Icon icon={ArrowUp} />,
            mark: (
              <Tile
                letter="J"
                size="xs"
                style={{ borderRadius: "var(--radius-full)" }}
              />
            ),
            detail: "2 d",
          },
          {
            id: "cover-dimensions",
            label: "waiting on Mina for the cover dimensions",
            icon: <Icon icon={ArrowUp} />,
            mark: (
              <Tile
                letter="M"
                size="xs"
                style={{ borderRadius: "var(--radius-full)" }}
              />
            ),
            detail: "6 h",
          },
        ],
        badges: [
          "Palette review pending",
          "Plant colors need matching",
          "Cover dimensions pending",
          "Print proof due Friday",
        ],
      },
      {
        id: "editing",
        title: "Copy editing for the spring field guide captions and credits",
        quote: "The captions have been checked against the first field book.",
      },
      {
        id: "layout",
        title: "Page layout for the spring field guide maps and foldout keys",
        quote: "The foldout key sits below the trail map in the first proof.",
      },
      {
        id: "photos",
        title: "Photo selection for the spring field guide introductory page",
        quote: "The opening photograph shows the trail just past the bridge.",
      },
      {
        id: "lettering",
        title: "Map lettering for the spring field guide pathways and ridges",
        quote: "The labels will follow the ridge so the path stays readable.",
      },
      {
        id: "index",
        title: "Index editing for the spring field guide landmarks and names",
        quote: "The index has separate entries for the ridge and the valley.",
      },
      {
        id: "proofreading",
        title: "Proofreading for the spring field guide species descriptions",
        quote: "The last set of corrections is in the margin of every proof.",
      },
      {
        id: "printing",
        title: "Print preparation for the spring field guide finished proofs",
        quote: "The ink samples will be compared with the printed cover art.",
      },
    ],
  },
} satisfies Record<string, Extract<MapGraphProps, { levels: "tree" }>>;

const goalStates = {
  off: { tone: "off", label: "Off track" },
  risk: { tone: "risk", label: "At risk" },
  proposed: { tone: "info", label: "Proposed" },
} as const;

const taskTones = {
  Failed: "off",
  Working: "info",
  Done: "on",
  "To review": "neutral",
  Delivered: "on",
  Waiting: "neutral",
  Planned: "neutral",
} as const;

const checkIcons = {
  passed: CircleCheck,
  failed: CircleX,
  says: CircleSlash,
  unchecked: Circle,
};

const taskTints = { Harbor: "tint-3", Scout: "tint-2" } as const;

export function waitingName(task: StoryTask) {
  return task.state === "Waiting"
    ? /^Waiting on (\w+):/.exec(task.now)?.[1]
    : undefined;
}

export function firstCheckName(name?: string) {
  return name === "Elena Ortiz" ? "you" : name?.split(" ")[0];
}

function checkDetail(
  { state, by, when, proof }: StoryGoal["checks"][number],
  firstName: typeof firstCheckName,
) {
  if (state === "says")
    return [`${firstName(by) ?? "Agent"} says it passes`, when];
  if (state === "unchecked")
    return ["Not checked yet", proof && `needs ${proof}`];
  return [
    state === "passed" ? "Passed" : "Failed",
    [firstName(by), when].filter(Boolean).join(", "),
  ];
}

const standIns = {
  root: (goal: StoryGoal, variant: MapGraphProps["variant"]) => (
    <div className={styles.goal} data-variant={variant}>
      <span>
        <strong>{goal.name}</strong>
        <small>
          {goal.space} · due {goal.due}
        </small>
      </span>
      <StateChip tone={goalStates[goal.state].tone}>
        {goalStates[goal.state].label}
      </StateChip>
      {goal.total > 0 && (
        <div className={styles.progress}>
          <span className={styles.track} aria-hidden="true">
            <span
              style={{
                inlineSize: `${String((goal.passed / goal.total) * 100)}%`,
              }}
            />
            <span
              style={{
                inlineSize: `${String((goal.says / goal.total) * 100)}%`,
              }}
            />
          </span>
          {goal.passed} of {goal.total}
        </div>
      )}
    </div>
  ),
  check: (state: CheckState) => (
    <span className={styles.pip} data-state={state}>
      <Icon icon={checkIcons[state]} />
    </span>
  ),
  mark: ({ agent }: StoryTask) => (
    <Tile
      letter={agent.slice(0, 1)}
      tone={taskTints[agent as keyof typeof taskTints]}
      size="sm"
    />
  ),
  status: (task: StoryTask, words: string) => (
    <StateChip tone={taskTones[task.state]}>{words}</StateChip>
  ),
  firstCheckName,
};

export function mapGraphStoryProps(
  goal: StoryGoal,
  tasks: readonly StoryTask[],
  variant: MapGraphProps["variant"],
  slots: typeof standIns = standIns,
): MapGraphProps {
  const failed = tasks.find(({ state }) => state === "Failed");
  const counts = `${String(goal.passed)} of ${String(goal.total)} checks passed.`;
  const taskCount = `${String(tasks.length)} ${tasks.length === 1 ? "task" : "tasks"}`;
  return {
    name: `${goal.name}, checks and tasks`,
    variant,
    root: slots.root(goal, variant),
    takeaway:
      goal.checks.length === 0
        ? "No checks yet."
        : failed
          ? `${failed.title} failed, so a check is stuck.`
          : counts,
    continuation:
      goal.checks.length === 0
        ? `${taskCount} so far.`
        : failed
          ? counts
          : `${taskCount} working toward them.`,
    checks: goal.checks.map((check) => ({
      id: check.key,
      label: check.text,
      detail: checkDetail(check, slots.firstCheckName).filter(
        (part): part is string => Boolean(part),
      ),
      mark: slots.check(check.state),
    })),
    tasks: tasks.map((task) => {
      const { age, agent, check, key, title } = task;
      const now = task.now.replace(/^Waiting on \w+:\s*/u, "");
      const who = waitingName(task);
      const state = who ? `Waiting on ${who}` : task.state;
      return {
        id: key,
        keyLabel: key,
        title,
        checkId: check,
        detail: [agent, now.charAt(0).toUpperCase() + now.slice(1), age].filter(
          Boolean,
        ),
        state,
        mark: slots.mark(task),
        status: slots.status(task, state),
      };
    }),
  };
}

export function MapGraphExample({
  title,
  props,
  phone,
}: {
  title: string;
  props: MapGraphProps;
  phone?: boolean;
}) {
  return (
    <div
      className={phone || props.levels !== "tree" ? styles.stage : undefined}
      data-size={phone ? "phone" : props.variant}
    >
      <FigureTray title={`Map · ${title}`} icon={Target}>
        <MapGraph {...props} />
      </FigureTray>
    </div>
  );
}
