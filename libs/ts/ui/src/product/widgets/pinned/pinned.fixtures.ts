import {
  crewPreviewFolder,
  pinnedScenarios,
  reconciliationEvidence,
} from "../../story-data/access-examples";
import { deliveredResults } from "../../story-data/result-examples";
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

const refundMacro = deliveredResults.find(({ taskKey }) => taskKey === "T-43");
const task = world.tasks.find(({ key }) => key === "T-41");
const forecast = world.files.find(({ name }) => name === "Q4-forecast.xlsx");
const partnerKit = world.files.find(
  ({ name }) => name === "crew-launch-preview.key",
);
if (!task || !forecast || !partnerKit || !refundMacro?.space)
  throw new Error("The pins example requires a sample file and live view.");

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
      kind: "live-view",
      access: "open",
      title: task.title,
      space: spaceLabel(task.space),
      href: `/spaces/${task.space}/tasks/${task.key}/live`,
      state: "working",
      by: by(task.agent),
      summary: task.now,
    },
    {
      id: partnerKit.id,
      kind: "file",
      access: "unavailable",
      title: partnerKit.name,
      space: spaceLabel(partnerKit.space),
    },
    goalPin("Q4 customer stories"),
    {
      id: "refund-macro",
      kind: "file",
      access: "open",
      title: refundMacro.file,
      space: spaceLabel(refundMacro.space),
      href: `/spaces/${refundMacro.space}/files/refund-macro?v=2`,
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
      id: crewPreviewFolder.id,
      kind: "link",
      access: "unavailable",
      title: crewPreviewFolder.title,
      space: spaceLabel(crewPreviewFolder.spaceId),
    },
  ],
} satisfies Pick<PinnedProps, "context" | "pins">;

const { goal, statement } = reconciliationEvidence;
const { invoice, creditNotes, shortLink, exports: archive } = pinnedScenarios;
function recordPath(record: { spaceId: string; id: string }, category: string) {
  return `/spaces/${record.spaceId}/${category}/${record.id}`;
}

export const storyPinnedWorstCase: readonly PinnedRecord[] = [
  {
    id: goal.id,
    kind: "goal",
    access: "open",
    title: goal.title,
    space: spaceLabel(goal.spaceId),
    href: recordPath(goal, "goals"),
    state: "off",
    checks: fillChecks([], 12),
  },
  {
    id: statement.id,
    kind: "file",
    access: "open",
    title: statement.title,
    space: spaceLabel(statement.spaceId),
    href: `${recordPath(statement, "files")}?v=${statement.verifiedVersion.slice(1)}`,
    preview: {
      kind: "kind",
      icon: File,
      extension: "PDF",
      size: statement.pages,
    },
    version: {
      label: statement.verifiedVersion,
      newer: {
        label: statement.newerVersion,
        href: `${recordPath(statement, "files")}?v=${statement.newerVersion.slice(1)}`,
      },
    },
  },
  {
    id: invoice.id,
    kind: "entry",
    access: "open",
    title: invoice.title,
    space: spaceLabel(invoice.spaceId),
    href: recordPath(invoice, "knowledge"),
  },
  {
    id: creditNotes.id,
    kind: "live-view",
    access: "open",
    title: creditNotes.title,
    space: spaceLabel(creditNotes.spaceId),
    href: `${recordPath(creditNotes, "tasks")}/live`,
    state: "working",
    by: by(creditNotes.agent),
    summary: creditNotes.summary,
  },
  {
    id: shortLink.id,
    kind: "link",
    access: "open",
    title: shortLink.title,
    space: spaceLabel(shortLink.spaceId),
    href: recordPath(shortLink, "files"),
    source: shortLink.source,
  },
  {
    id: archive.id,
    kind: "file",
    access: "unavailable",
    title: archive.title,
    space: spaceLabel(archive.spaceId),
  },
];
