import { foldLetters } from "@lorebay/ui/format";
import { routePath } from "../routes";
import { requiredFixture } from "./required-fixture";
import type { FilterSelections } from "@lorebay/ui/filter-bar";
import type {
  CheckEvidence,
  CheckEvidenceAccessReport,
  EvidenceCheck,
  EvidenceForChecksProps,
  EvidenceGoal,
} from "@lorebay/ui/evidence-for-checks";
import type { GoalListGoal } from "../views/spaces/goals/goals-list/goals-list-model";
import type {
  FileKind,
  FileThumbnailPreview,
} from "@lorebay/ui/file-thumbnail";
import { taskFileMedia, world } from "@lorebay/ui/story-data";
import { formats } from "@lorebay/ui/format";

import type { Task } from "../views/spaces/tasks/tasks-list/tasks-list-model";
import type { FileCopy } from "../views/spaces/files/file-view/file-record";
import { FileX } from "lucide-react";
import type { Catalog } from "./space-file-catalog";
import { spaceActor } from "./spaces-shared";

export const widgetNames = {
  latest: "Latest results",
  review: "To review",
  access: "Can’t open",
  pinned: "Pinned",
  storage: "Storage",
  evidence: "Evidence for checks",
  "accepted-lately": "Accepted lately",
  "by-goal": "By goal",
  "since-you-looked": "Since you looked",
  drafts: "Drafts",
  "recent-files": "Your recent files",
  kinds: "Kinds",
  largest: "Largest files",
} as const;
export type WidgetKey = keyof typeof widgetNames;

export function deletedCopyPreview(
  filename: string,
  copy: FileCopy | undefined,
): FileThumbnailPreview | undefined {
  if (!copy?.deleted) return;
  return {
    kind: "none",
    label: "Deleted copy",
    reason: copy.deleted.reason,
    icon: FileX,
    extension: filename.split(".").at(-1) ?? "",
    size: copy.size,
  };
}

const tasks = {
  "T-19": {
    title: "Crew FAQ and emails",
    agent: "Harbor",
    vendor: "Claude",
    sponsor: "Miles Carter",
    goal: "G-1",
    verdict: "Version 2 to review",
  },
  "T-73": {
    title: "Launch deck and notes",
    agent: "Lark",
    vendor: "ChatGPT",
    sponsor: "Elena Ortiz",
    goal: "G-1",
    verdict: "Version 3 to review",
  },
  "T-40": {
    title: "Price and plan sheet",
    agent: "Quill",
    vendor: "Codex",
    sponsor: "Priya Nair",
    goal: "G-1",
    verdict: "Accepted",
  },
  "T-74": {
    title: "Support handover",
    agent: "Moss",
    vendor: "Claude Code",
    sponsor: "Elena Ortiz",
    goal: "G-4",
    verdict: "Returned",
  },
  "T-75": {
    title: "Review the launch links",
    agent: "Quill",
    vendor: "Codex",
    sponsor: "Priya Nair",
    goal: "G-4",
    verdict: "Delivered",
  },
  "T-77": {
    title: "Crew readiness report",
    agent: "Quill",
    vendor: "Codex",
    sponsor: "Priya Nair",
    goal: "G-4",
    verdict: "Accepted",
  },
  "T-79": {
    title: "Export the launch slides",
    agent: "Lark",
    vendor: "ChatGPT",
    sponsor: "Elena Ortiz",
    goal: "G-1",
    verdict: "Delivered",
  },
  "T-78": {
    title: "When the launch is live",
    agent: "Harbor",
    vendor: "Claude",
    sponsor: "Miles Carter",
    goal: "G-1",
    verdict: "Delivered",
  },
  "T-76": {
    title: "Crew training",
    agent: "Lark",
    vendor: "ChatGPT",
    sponsor: "Elena Ortiz",
    goal: "G-4",
    verdict: "Priya reviews",
  },
  "T-80": {
    title: "Support checklist",
    agent: "Moss",
    vendor: "Claude Code",
    sponsor: "Elena Ortiz",
    goal: "G-4",
    verdict: "Priya reviews",
  },
  "T-43": {
    title: "Help center page",
    agent: "Harbor",
    vendor: "Claude",
    sponsor: "Miles Carter",
    goal: "G-1",
    verdict: "Writing how to change plans",
  },
  "T-67": {
    title: "Check launch assets",
    agent: "Lark",
    vendor: "ChatGPT",
    sponsor: "Elena Ortiz",
    goal: "G-1",
    verdict: "Checked 4 of 8 launch assets",
  },
} as const;
export const goals: Record<string, string> = {
  "G-1": "Crew launch",
  "G-4": "Crew pricing page",
  unfiled: "Unfiled",
};

type LinkAccess =
  | { kind: "unknown" }
  | { kind: "inaccessible"; ask: string }
  | { kind: "reported"; reporter: string; ask: string; date: string };

export function fileAccessWords(access: LinkAccess) {
  switch (access.kind) {
    case "unknown":
      return "Access unknown";
    case "inaccessible":
      return `Nobody here can open it · ask ${access.ask}`;
    case "reported":
      return `${access.reporter} can’t open this · ${access.date} · ask ${access.ask}`;
  }
}

type OlderVersion = {
  number: number;
  mb?: number;
  keptBy?: "check" | "result";
};
export type FileCheckLink = {
  goalId: string;
  checkId: string;
  wordingVersion: string;
};
export type LibraryFile = {
  id: string;
  title: string;
  filename: string;
  kind: FileKind;
  version: number;
  submittedVersion?: number;
  olderVersions?: readonly OlderVersion[];
  days: number;
  task: string;
  review: string;
  reviewer?: string;
  pinned?: number;
  evidence?: string;
  checkLink?: FileCheckLink & { version: number };
  access?: LinkAccess;
  evidenceSnapshot?: { version: number; asOf: string };
  description?: string;
  body?: string;
  host?: string;
  role?: "supporting";
  updated?: boolean;
  attached?: string;
  attachmentHref?: string;
  preview?: "none" | "scanning";
  draft?: boolean;
  draftMinutes?: number;
  draftChapter?: string;
  technicalKind?: string;
  facts?: string;
  coverExcerpt?: readonly string[];
  coverImage?: string;
  duplicate?: string;
  related?: string;
  parent?: string;
  bytes?: number;
};
type FileInput = Pick<LibraryFile, "id" | "title" | "kind" | "task" | "days"> &
  Partial<LibraryFile>;
function file(item: FileInput): LibraryFile {
  return {
    version: 1,
    review: "delivered",
    filename: item.id + ".md",
    ...item,
  };
}
export const files: LibraryFile[] = [
  file({
    id: "faq",
    olderVersions: [{ number: 1, keptBy: "result" }],
    title: "Crew FAQ",
    filename: "crew-faq.md",
    kind: "document",
    task: "T-19",
    version: 2,
    days: 1,
    review: "to-review",
    reviewer: "Elena Ortiz",
    updated: true,
    description: "Answers 4 and 9 now follow the Crew plan sheet.",
    body: "Plan limits for the launch: Crew has 25 users and Fleet has 26 or more.",
    coverExcerpt: ["Crew 25 users", "Fleet 26+ users"],
    evidence: "Plan limits match the shipped plan sheet",
    related: `A plan sheet is also in ${tasks["T-40"].title}`,
  }),
  file({
    id: "launch",
    olderVersions: [{ number: 1, keptBy: "result" }],
    title: "Launch email",
    filename: "crew-launch.eml",
    kind: "email",
    task: "T-19",
    version: 2,
    days: 1,
    review: "to-review",
    reviewer: "Elena Ortiz",
    updated: true,
    description: "Launch email to the Crew.",
    coverExcerpt: ["Rowanfield", "One board"],
  }),
  file({
    id: "fleet",
    olderVersions: [{ number: 1, keptBy: "result" }],
    title: "Fleet email",
    filename: "fleet-launch.eml",
    kind: "email",
    task: "T-19",
    version: 2,
    days: 1,
    review: "to-review",
    reviewer: "Elena Ortiz",
    updated: true,
  }),
  file({
    id: "launch-deck",
    olderVersions: [
      { number: 1, mb: 72 },
      { number: 2, keptBy: "check" },
      { number: 3, keptBy: "result" },
    ],
    title: "Launch deck",
    filename: "crew-launch.pptx",
    kind: "deck",
    task: "T-73",
    version: 4,
    submittedVersion: 3,
    days: 2,
    review: "to-review",
    reviewer: "Elena Ortiz",
    pinned: 3,
    updated: true,
    description: "The launch deck that went to the crew leads.",
    evidence: "Eight launch assets checked",
    duplicate: `Same content also in ${tasks["T-40"].title}`,
  }),
  file({
    id: "quick-deck",
    title: "Launch deck, 5-slide version",
    filename: "launch-executive.pptx",
    kind: "deck",
    task: "T-73",
    days: 3,
    review: "to-review",
    reviewer: "Elena Ortiz",
    description: "Short launch deck for directors.",
  }),
  file({
    id: "speaker-notes",
    olderVersions: [{ number: 1, mb: 18 }],
    title: "Speaker notes",
    kind: "document",
    task: "T-73",
    days: 3,
    version: 2,
    review: "to-review",
    reviewer: "Elena Ortiz",
    body: "The launch moves to Dec 10.",
    bytes: 1048590,
  }),
  file({
    id: "hero-images",
    title: "Hero images",
    filename: "hero-images.webp",
    kind: "image",
    task: "T-73",
    days: 3,
    review: "to-review",
    reviewer: "Elena Ortiz",
    preview: "scanning",
    coverImage: taskFileMedia.photo,
    updated: true,
  }),
  file({
    id: "demo",
    title: "Crew walkthrough",
    filename: "crew-demo.mp4",
    coverImage: taskFileMedia.poster,
    kind: "video",
    task: "T-73",
    days: 3,
    review: "to-review",
    reviewer: "Elena Ortiz",
  }),
  file({
    id: "agenda",
    title: "Customer handover agenda",
    kind: "pdf",
    task: "T-73",
    days: 4,
    review: "to-review",
    reviewer: "Elena Ortiz",
  }),
  file({
    id: "slides-notes",
    title: "Presenter checklist",
    kind: "document",
    task: "T-73",
    days: 4,
    review: "to-review",
    reviewer: "Elena Ortiz",
  }),
  file({
    id: "sources",
    title: "Source list",
    kind: "archive",
    task: "T-73",
    days: 4,
    role: "supporting",
    technicalKind: "archives",
  }),
  file({
    id: "build-tool",
    title: "Slide export script",
    kind: "document",
    task: "T-79",
    days: 4,
    role: "supporting",
    technicalKind: "code",
    parent: "T-73",
  }),
  file({
    id: "plan",
    olderVersions: [
      { number: 1, mb: 64 },
      { number: 2, keptBy: "check" },
    ],
    title: "Plan limits",
    filename: "crew-plan-limits.xlsx",
    kind: "sheet",
    task: "T-40",
    version: 3,
    days: 3,
    review: "accepted",
    pinned: 2,
    evidence: "Plan limits match the shipped plan sheet",
    checkLink: {
      goalId: "gid-crew-launch",
      checkId: "C-1",
      wordingVersion: "1",
      version: 2,
    },
    facts: "1,240 rows · 9 columns",
    updated: true,
  }),
  file({
    id: "asset-register",
    title: "Launch asset register",
    kind: "sheet",
    task: "T-40",
    days: 3,
    review: "accepted",
  }),
  file({
    id: "crew-recording",
    title: "Crew training recording",
    filename: "crew-training.mp4",
    coverImage: taskFileMedia.poster,
    kind: "video",
    task: "T-76",
    days: 5,
    review: "to-review",
    reviewer: "Priya Nair",
    pinned: 1,
  }),
  file({
    id: "training",
    title: "Crew training outline",
    kind: "pdf",
    task: "T-76",
    days: 5,
    review: "to-review",
    reviewer: "Priya Nair",
  }),
  file({
    id: "handover",
    olderVersions: [{ number: 1, keptBy: "result" }],
    title: "Support handover",
    kind: "pdf",
    task: "T-74",
    version: 2,
    days: 3,
    review: "returned",
    coverExcerpt: ["Support handover", "EU checklist"],
    updated: true,
  }),
  file({
    id: "support-checklist",
    title: "Support checklist",
    kind: "document",
    task: "T-80",
    days: 8,
    review: "to-review",
    reviewer: "Priya Nair",
    body: "The launch checklist includes the EU handover.",
  }),
  file({
    id: "launch-workbook",
    title: "Launch workbook",
    kind: "sheet",
    task: "T-75",
    days: 0,
    review: "delivered",
    reviewer: "Miles Carter",
    updated: true,
  }),
  file({
    id: "press",
    title: "Press page",
    filename: "press.html",
    kind: "link",
    technicalKind: "web",
    task: "T-75",
    days: 0,
    review: "delivered",
    host: "rowanfield.example",
    updated: true,
  }),
  file({
    id: "refund-policy",
    title: "EU refund policy",
    kind: "link",
    task: "T-75",
    days: 3,
    review: "delivered",
    host: "docs.example",
    access: { kind: "unknown" },
    description: "Current policy for the EU region.",
  }),
  file({
    id: "board-notes",
    title: "Q3 board notes",
    kind: "link",
    task: "T-75",
    days: 0,
    review: "delivered",
    host: "docs.example",
    access: { kind: "reported", reporter: "Ana", ask: "Sam", date: "Nov 18" },
    evidence: "Eight launch assets checked",
    checkLink: {
      goalId: "gid-crew-launch",
      checkId: "C-2",
      wordingVersion: "1",
      version: 1,
    },
  }),
  file({
    id: "launch-notes",
    title: "Launch notes",
    kind: "link",
    task: "T-75",
    days: 2,
    review: "delivered",
    host: "notebook.example",
    access: { kind: "inaccessible", ask: "Dana" },
  }),
  file({
    id: "refund-cap",
    olderVersions: [{ number: 2, keptBy: "check" }],
    title: "Refund cap",
    kind: "link",
    task: "T-75",
    version: 3,
    days: 2,
    review: "accepted",
    host: "github.example",
    evidence: "Refund cap enforced",
    evidenceSnapshot: { version: 3, asOf: "Nov 18" },
    pinned: 3,
  }),
  file({
    id: "support-proof",
    title: "Recorded links",
    kind: "pdf",
    task: "",
    days: 2,
    review: "accepted",
    evidence: "Eight launch assets checked",
    attached: "Eight launch assets checked",
    preview: "none",
    facts: "PDF · 3 pages",
  }),
  file({
    id: "readiness",
    title: "Crew readiness",
    filename: "readiness-report.pdf",
    kind: "pdf",
    task: "T-77",
    days: 4,
    review: "accepted",
    coverExcerpt: ["Crew readiness", "Launch assets checked"],
  }),
  file({
    id: "launch-walkthrough",
    title: "After launch",
    filename: "after-launch.mp4",
    kind: "video",
    task: "T-78",
    days: 5,
    review: "delivered",
    reviewer: "Elena Ortiz",
  }),
  file({
    id: "crew-rule",
    filename: "support-notes.md",
    title: "Support notes",
    kind: "document",
    task: "",
    days: 0,
    review: "delivered",
    attached: "Knowledge › Crew Rule",
  }),
  file({
    id: "help-center-page",
    filename: "help-center-page.md",
    title: "Help center page",
    kind: "document",
    task: "T-43",
    version: 2,
    days: 0,
    review: "delivered",
    draft: true,
    draftMinutes: 4,
    draftChapter: "Writing how to change plans",
    coverExcerpt: ["Changing plans", "How to change plans"],
  }),
  file({
    id: "changing-plans",
    filename: "changing-plans.md",
    title: "Changing plans article",
    kind: "document",
    task: "T-43",
    days: 0,
    review: "delivered",
    draft: true,
    draftMinutes: 18,
    draftChapter: "Found where readers look for plan limits",
    coverExcerpt: ["Changing plans", "Crew and Fleet"],
  }),
  file({
    id: "change-plan-steps",
    filename: "change-plan-steps.md",
    title: "Change plan steps",
    kind: "document",
    task: "T-43",
    version: 3,
    days: 0,
    review: "delivered",
    draft: true,
    draftMinutes: 32,
    draftChapter: "Writing how to change plans",
  }),
  file({
    id: "refund-rules-article",
    filename: "refund-rules-article.pdf",
    title: "Refund rules article",
    kind: "pdf",
    task: "T-43",
    version: 2,
    days: 0,
    review: "delivered",
    draft: true,
    draftMinutes: 95,
    draftChapter: "Checked the help center against the plan",
  }),
  file({
    id: "launch-asset-checklist",
    filename: "launch-asset-checklist.csv",
    title: "Launch asset checklist",
    kind: "sheet",
    task: "T-67",
    days: 0,
    review: "delivered",
    draft: true,
    draftMinutes: 7,
  }),
  file({
    id: "press-kit-draft",
    filename: "press-kit-draft.md",
    title: "Press kit draft",
    kind: "document",
    task: "T-67",
    version: 2,
    days: 0,
    review: "delivered",
    draft: true,
    draftMinutes: 42,
    coverExcerpt: ["Press kit", "Launch story"],
  }),
  file({
    id: "launch-email-draft",
    filename: "launch-email-draft.eml",
    title: "Launch email draft",
    kind: "email",
    task: "T-67",
    days: 0,
    review: "delivered",
    draft: true,
    draftMinutes: 130,
    coverExcerpt: ["Rowanfield", "Crew launch"],
  }),
  file({
    id: "partner-briefing-notes",
    filename: "partner-briefing-notes.md",
    title: "Partner briefing notes",
    kind: "document",
    task: "T-67",
    days: 0,
    review: "delivered",
    draft: true,
    draftMinutes: 210,
  }),
];

const coverageFiles = [
  {
    id: "pricing-rules",
    title: "Pricing rules by plan",
    goalId: "gid-crew-pricing-target",
    checkId: "C-1",
  },
  {
    id: "coupon-export",
    title: "Retired coupon export",
    goalId: "gid-crew-pricing-target",
    checkId: "C-2",
  },
  {
    id: "pricing-page-check",
    title: "Pricing page rules check",
    goalId: "gid-crew-pricing-target",
    checkId: "C-3",
  },
  {
    id: "pricing-load-trace",
    title: "Pricing page load trace",
    goalId: "gid-crew-pricing-target",
    checkId: "C-4",
  },
  {
    id: "pricing-page-draft",
    title: "Pricing page draft",
    goalId: "gid-crew-pricing-target",
    checkId: "C-5",
  },
  {
    id: "webinar-run-sheet",
    title: "Webinar run sheet",
    goalId: "gid-crew-webinar",
    checkId: "C-1",
  },
  {
    id: "webinar-demo-outline",
    title: "Webinar demo outline",
    goalId: "gid-crew-webinar",
    checkId: "C-2",
  },
  {
    id: "webinar-faq",
    title: "Webinar FAQ",
    goalId: "gid-crew-webinar",
    checkId: "C-3",
  },
].map(({ goalId, checkId, ...record }) =>
  file({
    ...record,
    kind: "document",
    task: "",
    days: 2,
    checkLink: { goalId, checkId, wordingVersion: "1", version: 1 },
  }),
);

function evidenceCheck(check: GoalListGoal["checks"][number]): EvidenceCheck {
  const actor = check.badge && spaceActor(check.badge.name);
  return {
    id: check.id,
    key: check.id,
    text: check.title,
    state: check.state === "claimed" ? "says" : check.state,
    actor:
      actor?.kind === "agent"
        ? { kind: "agent", ...actor.agent }
        : actor && { kind: "person", name: actor.person.name },
  };
}

function evidenceGoal(goal: GoalListGoal): EvidenceGoal {
  const due = goal.due
    ? new Date(
        /^\d{4}-\d{2}-\d{2}$/u.test(goal.due)
          ? goal.due
          : `${goal.due} 2026 UTC`,
      )
    : undefined;
  return {
    id: goal.key,
    name: goal.title,
    spaceId: "crew",
    deadline:
      due && Number.isFinite(due.getTime())
        ? due.toISOString().slice(0, 10)
        : undefined,
    checks: goal.checks.map(evidenceCheck),
  };
}

type LinkedCheckEvidence = Exclude<CheckEvidence, { state: "missing" }>;
type EvidenceAssociation = {
  goal: GoalListGoal;
  check: GoalListGoal["checks"][number];
  fileId: string;
  version: number;
  evidence: LinkedCheckEvidence;
  accessReport?: CheckEvidenceAccessReport;
  priority: number;
};

function linkedEvidence(
  source: {
    goalId: string;
    checkId: string;
    name: string;
    kind: "link" | "file";
  },
  version: number,
  latest: number,
  copiedAsOf: string | undefined,
  access: LinkAccess | undefined,
  report: string | undefined,
): { evidence: LinkedCheckEvidence; accessReport?: CheckEvidenceAccessReport } {
  if (copiedAsOf) return { evidence: { ...source, state: "copy", copiedAsOf } };
  const reporter =
    report ?? (access?.kind === "reported" ? access.reporter : undefined);
  if (reporter) {
    return {
      evidence: { ...source, state: "reported" },
      accessReport: {
        goalId: source.goalId,
        checkId: source.checkId,
        reporter: { name: reporter },
        ask: access && "ask" in access ? { name: access.ask } : undefined,
      },
    };
  }
  if (access?.kind === "unknown" || access?.kind === "inaccessible")
    return { evidence: { ...source, state: access.kind } };
  const label = `v${String(version)}`;
  return {
    evidence:
      latest > version
        ? {
            ...source,
            state: "newer",
            verifiedVersion: label,
            newerVersion: `v${String(latest)}`,
          }
        : { ...source, state: "verified", version: label },
  };
}

export function filesCheckEvidence(
  records: readonly GoalListGoal[],
  versions: Catalog["versions"],
  reports: Readonly<Record<string, readonly string[]>>,
): {
  widget: Pick<EvidenceForChecksProps, "goals" | "evidence" | "accessReports">;
  associations: readonly EvidenceAssociation[];
} {
  const active = records.filter(
    ({ finished, health }) => !finished && health !== "Proposed",
  );
  const byId = new Map(active.map((goal) => [goal.id, goal]));
  const byHref = new Map(active.map((goal) => [goal.href, goal]));
  const associations: EvidenceAssociation[] = [];
  const selected = new Map<string, EvidenceAssociation>();

  for (const stored of Object.values(versions)) {
    if (stored.details?.removed) continue;
    const { record } = stored;
    const copies = stored.versions.filter(({ deleted }) => !deleted);
    const latest = Math.max(...copies.map(({ number }) => number));
    const boundGoalId = stored.details?.goal?.id ?? stored.checkGoalId;
    const owner = boundGoalId
      ? byId.get(boundGoalId)
      : byHref.get(stored.details?.goal?.href ?? stored.checkGoalHref ?? "");
    for (const copy of copies) {
      if (copy.restoredFrom !== undefined) continue;
      const link = copy.checkLink;
      const references = owner
        ? (copy.checkIds ?? []).map((checkId) => ({
            goalId: owner.id,
            checkId,
            wordingVersion: "1",
          }))
        : [];
      if (link) references.unshift(link);
      const seen = new Set<string>();
      for (const reference of references) {
        const goal = byId.get(reference.goalId);
        const check = goal?.checks.find(({ id }) => id === reference.checkId);
        if (
          !goal ||
          !check ||
          (check.wordingVersion ?? "1") !== reference.wordingVersion
        )
          continue;
        const key = goal.id + ":" + check.id;
        if (seen.has(key)) continue;
        seen.add(key);
        const item = linkedEvidence(
          {
            goalId: goal.key,
            checkId: check.id,
            name: stored.details?.title ?? record.title,
            kind: record.kind === "link" ? "link" : "file",
          },
          copy.number,
          latest,
          copy.copiedAsOf,
          record.access,
          reports[record.id]?.[0],
        );
        const readable =
          item.evidence.state === "verified" ||
          item.evidence.state === "newer" ||
          item.evidence.state === "copy";
        const association = {
          ...item,
          goal,
          check,
          fileId: record.id,
          version: copy.number,
          priority: Number(readable) * 2 + Number(reference === link),
        };
        associations.push(association);
        const prior = selected.get(key);
        if (!prior || association.priority > prior.priority)
          selected.set(key, association);
      }
    }
  }
  const sources = [...selected.values()];
  return {
    widget: {
      goals: active.map(evidenceGoal),
      evidence: sources.map(({ evidence }) => evidence),
      accessReports: sources.flatMap(({ accessReport }) =>
        accessReport ? [accessReport] : [],
      ),
    },
    associations,
  };
}

type SpaceFilePin = { version: number; by: string; order: number };
export type SpaceFilePins = Readonly<Record<string, SpaceFilePin | undefined>>;
const pinAuthors: Readonly<Record<string, string>> = {
  "launch-deck": "Elena Ortiz",
  plan: "Miles Carter",
  "crew-recording": "Priya Nair",
  "refund-cap": "Elena Ortiz",
};

export function initialFilePins(
  records: readonly LibraryFile[],
): SpaceFilePins {
  return Object.fromEntries(
    records.flatMap((record, order) =>
      record.pinned === undefined
        ? []
        : [
            [
              record.id,
              {
                version: record.pinned,
                by: pinAuthors[record.id] ?? world.me.name,
                order,
              },
            ],
          ],
    ),
  );
}

const stressNames = [
  "Подготовка запуска для международной поддержки и выездных команд",
  "إطلاق خدمة الجدولة وإدارة عمليات الدعم الميداني للعملاء",
  "Kundendienstvereinbarungsdokumentationsfreigabe",
];
export function allFiles(worst: boolean, covered: boolean) {
  if (covered)
    return [
      ...files.map((record) =>
        record.id === "support-proof"
          ? {
              ...record,
              checkLink: {
                goalId: "gid-crew-launch",
                checkId: "C-2",
                wordingVersion: "1",
                version: 1,
              },
            }
          : record,
      ),
      ...coverageFiles,
    ];
  if (!worst) return files;
  return [
    ...files,
    ...Array.from(
      { length: 2000 - files.filter((x) => x.kind !== "link").length },
      (_, i) => {
        const base = requiredFixture(files[i % 20], "archive file");
        return {
          ...base,
          id: "archive-" + String(i),
          title: stressNames[i] ?? "Launch archive",
          task: "T-" + String(100 + Math.floor(i / 9)),
          days: i % 124,
          kind: i % 4 === 0 ? ("sheet" as const) : ("document" as const),
          filename: "launch-archive-" + String(i + 1) + ".md",
          pinned: undefined,
          access: undefined,
          olderVersions: undefined,
          submittedVersion: undefined,
          parent: undefined,
          technicalKind: undefined,
          coverExcerpt: undefined,
          attached: undefined,
          updated: i < 10,
        };
      },
    ),
  ];
}

const tasksByKey: Partial<Record<string, (typeof tasks)[keyof typeof tasks]>> =
  tasks;

export function taskOf(item: LibraryFile) {
  return (
    tasksByKey[item.task] ?? {
      title: item.task ? "Launch archive" : (item.attached ?? "Attached files"),
      agent: "Lark",
      vendor: "ChatGPT",
      sponsor: "Elena Ortiz",
      goal: "unfiled",
      verdict: "Delivered",
    }
  );
}

export function filesResultTask(
  key: string,
  catalog: readonly LibraryFile[] = files,
): Task | undefined {
  if (!key) return;
  const attached = catalog.filter(
    (file) =>
      file.task === key &&
      !file.parent &&
      !file.draft &&
      file.role !== "supporting",
  );
  const lead =
    attached.find(({ review }) => review === "to-review") ??
    attached.find(({ id }) => id === "press") ??
    attached[0];
  if (!lead) return;
  const task = taskOf(lead);
  const status =
    lead.review === "to-review"
      ? "to review"
      : lead.review === "accepted" ||
          lead.review === "returned" ||
          lead.review === "declined"
        ? lead.review
        : "delivered";
  return {
    id: key,
    spaceId: "crew",
    key,
    href: routePath("task", {
      namespace: "rowanfield",
      space: "crew",
      key: key,
    }),
    title: task.title,
    reason: lead.description ?? task.verdict,
    agent: task.agent,
    sponsor: task.sponsor,
    group:
      status === "to review"
        ? "review"
        : status === "returned"
          ? "returned"
          : "done",
    status,
    goal: task.goal,
    waiter: status === "to review" ? lead.reviewer : undefined,
    version: lead.submittedVersion ?? lead.version,
    result: lead.filename,
    age: formats("en").age(lead.days * 1440),
    minutes: lead.days * 1440,
  };
}

export function tasksWithFileReviews(
  records: readonly Task[],
  catalog: readonly LibraryFile[] = files,
): Task[] {
  const tasks = new Map(records.map((record) => [record.key, record]));
  for (const key of new Set(catalog.map((file) => file.task))) {
    if (!key || tasks.has(key)) continue;
    const review = filesResultTask(key, catalog);
    if (review?.group === "review") tasks.set(key, review);
  }
  return [...tasks.values()];
}

export function spaceFileThumbnail(
  file: Pick<
    LibraryFile,
    "kind" | "title" | "coverExcerpt" | "coverImage" | "preview" | "host"
  >,
): FileThumbnailPreview {
  return {
    kind: "cover",
    file: {
      kind: file.kind,
      preview: file.preview,
      image: file.coverImage,
      monogram: "R",
      excerpt: file.coverExcerpt,
    },
  };
}

export function resultThumbnail(
  file: Pick<LibraryFile, "id" | "title" | "kind"> & { version?: number },
): FileThumbnailPreview {
  const source = files.find(({ id }) => id === file.id);
  return spaceFileThumbnail(
    source && (file.version === undefined || source.version === file.version)
      ? source
      : file,
  );
}

export const fieldNames: Record<string, string> = {
  kind: "Kind",
  review: "Review",
  goal: "Goal",
  agent: "Agent",
  task: "Task",
  updated: "Updated",
  "updated-range": "Updated",
  role: "Role",
  evidence: "Evidence",
  pinned: "Pinned",
  access: "Access",
};
const kindNames: Record<string, string> = {
  documents: "Documents",
  slides: "Slides",
  data: "Spreadsheets and data",
  images: "Images",
  media: "Video and audio",
  web: "Web pages",
  code: "Code",
  archives: "Archives",
  links: "Links",
};
export const reviewNames: Record<string, string> = {
  "to-review": "To review",
  accepted: "Accepted",
  returned: "Returned",
  declined: "Declined",
  delivered: "Delivered",
};
const updatedNames: Record<string, string> = {
  today: "Today",
  week: "This week",
  month: "This month",
  earlier: "Earlier",
};
const kindMap: Record<FileKind, string> = {
  document: "documents",
  email: "documents",
  sheet: "data",
  link: "links",
  deck: "slides",
  image: "images",
  video: "media",
  pdf: "documents",
  archive: "archives",
};
export type FilesLibraryCopy = LibraryFile & {
  backsCheck: boolean;
  evidenceGoal?: string;
};

export function filtersFor(
  item: FilesLibraryCopy,
): Record<string, readonly string[]> {
  const task = taskOf(item);
  return {
    kind: [
      item.technicalKind ?? kindMap[item.kind],
      ...(item.kind === "link" && item.technicalKind ? ["links"] : []),
    ],
    review: [item.review],
    goal: item.attachmentHref ? [] : [item.evidenceGoal ?? task.goal],
    agent: item.attachmentHref ? [] : [task.agent.toLowerCase()],
    task: item.attachmentHref ? [] : [item.task],
    role: item.attachmentHref ? [] : [item.role ?? "requested"],
    evidence: item.backsCheck ? ["any"] : [],
    pinned: item.pinned === undefined ? [] : ["pinned"],
    access: item.access ? ["problem"] : [],
    updated: [
      ...(item.days === 0 ? ["today"] : []),
      ...(item.days <= 7 ? ["week"] : []),
      ...(item.days <= 30 ? ["month"] : ["earlier"]),
    ],
  };
}
const sampleDay = Date.UTC(2026, 10, 25);
export function matches(item: FilesLibraryCopy, filters: FilterSelections) {
  const data = filtersFor(item);
  return Object.entries(filters).every(
    ([key, values]) =>
      values.length === 0 ||
      values.some((value) => {
        if (key !== "updated-range") return data[key]?.includes(value);
        const [lower, upper] = value.split("..");
        const day = new Date(sampleDay - item.days * 86_400_000)
          .toISOString()
          .slice(0, 10);
        return (!lower || day >= lower) && (!upper || day <= upper);
      }),
  );
}
export function caption(field: string, value: string) {
  if (field === "kind") return kindNames[value] ?? value;
  if (field === "review") return reviewNames[value] ?? value;
  if (field === "goal") return goals[value] ?? value;
  if (field === "agent") {
    const found = Object.values(tasks).find(
      (task) => task.agent.toLowerCase() === value,
    );
    return found ? `${found.agent} · ${found.vendor}` : value;
  }
  if (field === "role")
    return value === "requested" ? "Requested" : "Supporting";
  if (field === "evidence") return "Backs a check";
  if (field === "pinned") return "Pinned";
  if (field === "access") return "Can’t open";
  if (field === "task") return tasksByKey[value]?.title ?? "Launch archive";
  if (field === "updated") return updatedNames[value] ?? value;
  if (field === "updated-range") {
    const [from, to] = value.split("..");
    if (from && to) return `${from} to ${to}`;
    if (from) return `From ${from}`;
    return to ? `Through ${to}` : value;
  }
  return (
    (
      {
        requested: "Requested",
        supporting: "Supporting",
        pinned: "Pinned",
        problem: "Can’t open",
        any: "Backs a check",
      } as Record<string, string>
    )[value] ?? value
  );
}
export function age(days: number) {
  return days === 0
    ? "Today"
    : days === 1
      ? "1\u00a0day"
      : `${String(days)}\u00a0days`;
}
export function verdict(item: LibraryFile) {
  if (item.review === "to-review" && item.reviewer !== "Elena Ortiz")
    return (item.reviewer?.split(" ")[0] ?? "Priya") + " reviews";
  if (item.review === "delivered")
    return item.reviewer
      ? "Delivered to " + (item.reviewer.split(" ")[0] ?? item.reviewer)
      : "No reviewer yet";
  return reviewNames[item.review] ?? item.review;
}
function typoOf(input: string, name: string) {
  if (input.length < 3 || Math.abs(input.length - name.length) > 1)
    return false;
  if (input.length > name.length) return typoOf(name, input);
  const first = input
    .split("")
    .findIndex((letter, index) => letter !== name[index]);
  const index = first < 0 ? input.length : first;
  if (input.length < name.length)
    return input.slice(index) === name.slice(index + 1);
  return (
    input.slice(index + 1) === name.slice(index + 1) ||
    (input[index] === name[index + 1] &&
      input[index + 1] === name[index] &&
      input.slice(index + 2) === name.slice(index + 2))
  );
}
export type SearchMatch = { rank: number; line: string; quote?: string };
export function searchMatch(
  item: LibraryFile,
  query: string,
): SearchMatch | undefined {
  if (!query.trim()) return { rank: 0, line: "" };
  const q = foldLetters(query).trim();
  if (!q) return undefined;
  const task = taskOf(item);
  const name = foldLetters(
    [
      item.title,
      item.filename,
      ...(item.attachmentHref
        ? []
        : [
            item.task,
            task.title,
            task.goal,
            goals[task.goal],
            task.agent,
            task.vendor,
            task.sponsor,
          ]),
      item.host,
      `version ${String(item.version)}`,
    ].join(" "),
  );
  if (
    name.includes(q) ||
    (q.length >= 3 &&
      /^[\p{L}\p{N}-]+$/u.test(q) &&
      name.split(/[^\p{L}\p{N}-]+/u).some((word) => typoOf(q, word)))
  )
    return {
      rank: 3,
      line:
        item.kind === "link"
          ? "In the link title or address"
          : item.attachmentHref
            ? "In the name"
            : "In the name or its task",
    };
  if (item.description && foldLetters(item.description).includes(q))
    return {
      rank: 2,
      line: `In ${task.agent}’s description`,
      quote: item.description,
    };
  if (
    item.kind !== "image" &&
    item.body !== undefined &&
    foldLetters(item.body.slice(0, 1048576)).includes(q)
  )
    return {
      rank: 1,
      line:
        item.bytes && item.bytes > 1048576
          ? "In the file text · searched the first 1 MB"
          : "In the file text",
      quote: item.body,
    };
}
