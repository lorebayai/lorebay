import { File, FileSpreadsheet } from "lucide-react";
import type { CheckPipItem } from "../../goals/check-pips";
import { agent, person, space, world } from "../../story-data/world";
import type { PinnedActor, PinnedProps, PinnedRecord } from "./pinned";

function spaceLabel(id: string) {
  return { id, name: space(id)?.name ?? id };
}

function by(name: string): PinnedActor {
  const author = person(name);
  const mark = agent(name);

  return author
    ? { kind: "person", name, initial: author.initial }
    : {
        kind: "agent",
        name,
        tone: (["tint-1", "tint-2", "tint-3"] as const)[(mark?.tint ?? 1) - 1],
      };
}

function fillChecks(items: readonly CheckPipItem[], total: number) {
  return [
    ...items,
    ...Array.from({ length: Math.max(0, total - items.length) }, (_, index) => {
      const key = `C-${String(items.length + index + 1)}`;
      return { key, text: "Pending check", state: "unchecked" as const };
    }),
  ];
}

function goalPin(name: string): PinnedRecord {
  const goal = world.goals.find((item) => item.name === name);
  if (!goal) throw new Error("A pinned goal needs a sample goal record.");

  return {
    id: `${goal.space}/${goal.key}`,
    kind: "goal",
    access: "open",
    title: goal.name,
    href: `/spaces/${goal.space}/goals/${goal.key}`,
    space: spaceLabel(goal.space),
    state: goal.state,
    checks: fillChecks(goal.checks, goal.total),
  };
}

const knowledgeStates = {
  "To review": "to-review",
  Current: "current",
  Draft: "draft",
  Stale: "stale",
} as const;

function entryPin(title: string): PinnedRecord {
  const entry = world.knowledge.find((item) => item.title === title);
  if (!entry)
    throw new Error("A pinned entry needs a sample Knowledge record.");

  return {
    id: title,
    kind: "entry",
    access: "open",
    title,
    href: `/spaces/${entry.space}/knowledge/${title.toLowerCase().replaceAll(" ", "-")}`,
    space: spaceLabel(entry.space),
    summary: {
      state: knowledgeStates[entry.state],
      by: by(entry.by),
      updated: entry.updated,
    },
  };
}

const task = world.tasks.find(({ key }) => key === "T-41");
const forecast = world.files.find(({ name }) => name === "Q4-forecast.xlsx");
const partnerKit = world.files.find(
  ({ name }) => name === "crew-launch-preview.key",
);
if (!task || !forecast || !partnerKit)
  throw new Error("The pins example requires a sample file and scratchpad.");

export const storyPinnedInput = {
  context: { page: "space", spaceId: "research" },
  pins: [
    goalPin("Vendor payments"),
    entryPin("Refund policy"),
    {
      id: "q4-forecast",
      kind: "file",
      access: "open",
      title: forecast.name,
      space: spaceLabel("ops"),
      href: "/spaces/ops/files/q4-forecast?v=3",
      preview: {
        kind: "kind",
        icon: FileSpreadsheet,
        extension: forecast.kind,
        size: forecast.size,
      },
      version: {
        label: "v3",
        newer: { label: "v4", href: "/spaces/ops/files/q4-forecast?v=4" },
      },
    },
    {
      id: task.key,
      kind: "scratchpad",
      access: "open",
      title: task.title,
      space: spaceLabel(task.space),
      href: `/spaces/${task.space}/tasks/${task.key}/scratchpad`,
      state: "working",
      by: by(task.agent),
      summary: task.now,
    },
    {
      id: "partner-kit",
      kind: "file",
      access: "unavailable",
      title: partnerKit.name,
      space: spaceLabel("research"),
    },
    goalPin("Q4 customer stories"),
    {
      id: "refund-macro",
      kind: "file",
      access: "open",
      title: "refund-macro.md",
      space: spaceLabel("research"),
      href: "/spaces/research/files/refund-macro?v=2",
      preview: {
        kind: "md",
        head: "Refund macro",
        lines: [
          "Hi {name}, your refund for order {order} is on its way. It reaches your card in 3 to 5 days.",
        ],
      },
      version: { label: "v2" },
    },
    entryPin("Interviewer checklist"),
    {
      id: "partner-kit-folder",
      kind: "link",
      access: "open",
      title: "Crew launch preview folder",
      space: spaceLabel("research"),
      href: "/spaces/research/files/partner-kit-folder",
      source: "Google Drive",
    },
  ],
} satisfies Pick<PinnedProps, "context" | "pins">;

export const storyPinnedWorstCase: readonly PinnedRecord[] = [
  {
    id: "emea-reconciliation",
    kind: "goal",
    access: "open",
    title:
      "Reconcile every vendor invoice from the October and November batches before the year closes",
    space: spaceLabel("ops"),
    href: "/spaces/ops/goals/emea-reconciliation",
    state: "off",
    checks: fillChecks([], 12),
  },
  {
    id: "november-statements",
    kind: "file",
    access: "open",
    title: "Überweisung an Müller GmbH, Kontoauszug November, alle Konten.pdf",
    space: spaceLabel("ops"),
    href: "/spaces/ops/files/november-statements?v=12",
    preview: { kind: "kind", icon: File, extension: "PDF", size: "212 pages" },
    version: {
      label: "v12",
      newer: {
        label: "v13",
        href: "/spaces/ops/files/november-statements?v=13",
      },
    },
  },
  {
    id: "invoice-check",
    kind: "entry",
    access: "open",
    title: "請求書の確認",
    space: spaceLabel("crew"),
    href: "/spaces/crew/knowledge/invoice-check",
  },
  {
    id: "match-credit-notes",
    kind: "scratchpad",
    access: "open",
    title: "Match every credit note",
    space: spaceLabel("ops"),
    href: "/spaces/ops/tasks/match-credit-notes/scratchpad",
    state: "working",
    by: by("Reconciliation helper for EMEA"),
    summary: "Matched 1,240,000 of 1,240,000 rows",
  },
  {
    id: "x",
    kind: "link",
    access: "open",
    title: "x",
    space: spaceLabel("research"),
    href: "/spaces/research/files/x",
    source: "Google Drive",
  },
  {
    id: "emea-exports",
    kind: "file",
    access: "unavailable",
    title:
      "Reconciliation helper for EMEA, every export, October to December.zip",
    space: spaceLabel("research"),
  },
];
