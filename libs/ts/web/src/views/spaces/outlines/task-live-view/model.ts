import type { SceneNavigation } from "../../../../shell/route-navigation";
import type { DecisionDetails } from "../../requests/request";
import type { BoundTaskResult } from "../../tasks/task-page/model";
import type { RoadActor } from "@lorebay/ui/goal-live-road";
import type { RecordPinControls } from "@lorebay/ui/pin-button";
import type { Doc } from "@lorebay/ui/result-reader";
import type { FileRecord } from "../../tasks/task-page/files-model";
import type { Tested } from "../../tasks/task-page/model";

export type RecordKind =
  | "event"
  | "decision"
  | "check"
  | "finding"
  | "file"
  | "proposal"
  | "answer"
  | "attempt"
  | "break";

export interface TaskLiveRecord {
  id: string;
  revision: number;
  title: string;
  kind: RecordKind;
  actor: string;
  when: string;
  detail?: string;
  mark?: string;
  linkTo?: string;
  fileId?: string;
  deadEnd?: string;
}

export interface TaskLiveChapter {
  id: string;
  title: string;
  time: string;
  href?: string;
  records: readonly TaskLiveRecord[];
  notes: readonly string[];
}

export interface TaskLiveFile extends FileRecord {
  versions: readonly {
    version: number;
    chapter: string;
    record?: FileRecord;
  }[];
  asOf?: string;
  paper?: Doc;
}

export interface TaskLiveQuestion {
  id: string;
  taskId: string;
  spaceId: string;
  title: string;
  short: string;
  asker: string;
  answerer: string;
  age: string;
  why: string;
  meanwhile: string;
  fallback?: string;
  chat: boolean;
  chatHint?: string;
  options: readonly { id: string; label: string; recommended?: boolean }[];
  amount?: string;
}

export interface TaskLiveProposal {
  id: string;
  version: number;
  taskId: string;
  spaceId: string;
  title: string;
  target: string;
  effect: string;
  approver: string;
  chapter: string;
}

export interface TaskLiveChild {
  id: string;
  key: string;
  spaceId: string;
  title: string;
  headline: string;
  status: "Done" | "Waiting" | "Failed" | "Working";
  chapter: string;
  actor: string;
  waitingOn?: string;
  href?: string;
}

export type TaskLiveVerdict = "accepted" | "returned" | "declined";
export type ProposalOutcome = "approved" | "declined";

export interface TaskLiveAnswer {
  text: string;
  status: "held" | "recorded";
  when: string;
  remainingSeconds?: number;
  channel?: string;
}

export interface TaskLiveSuggestion {
  text: string;
  anchor: { id: string; revision: number };
  status: "Sent" | "Picked up" | "Addressed" | "Declined" | "Outdated";
  note?: string;
  receipts: readonly {
    stage: "Sent" | "Picked up" | "Addressed" | "Declined";
    when: string;
    changed?: { id: string; revision: number };
  }[];
}

export type TaskLiveNotice = {
  kind:
    | "archived"
    | "moved"
    | "removed"
    | "read-only"
    | "kept-version"
    | "expired-version"
    | "offline";
  text: string;
  destination?: { href: string; label: string };
};

export interface TaskLiveScene {
  id: string;
  spaceId: string;
  key: string;
  title: string;
  href: string;
  liveHref: string;
  status:
    | "Working"
    | "Waiting on a person"
    | "To review"
    | "Done"
    | "Failed"
    | "Canceled"
    | "Returned"
    | "Declined";
  agent: string;
  sponsor: string;
  viewer: string;
  goal: string;
  goalHref: string;
  elapsed: string;
  started: string;
  updated: string;
  liveAge: string;
  attempt: number;
  version?: number;
  steps?: { done: number; total: number };
  tested: readonly Tested[];
  chapters: readonly TaskLiveChapter[];
  files: readonly TaskLiveFile[];
  requests: readonly TaskLiveQuestion[];
  children: readonly TaskLiveChild[];
  canSuggest: boolean;
  canReview: boolean;
  canReturnOrDecline?: boolean;
  proposal?: TaskLiveProposal;
  verdict?: TaskLiveVerdict;
  verdictReason?: string;
  verdictBy?: string;
  verdictWhen?: string;
  terminal?: "done" | "failed" | "canceled";
  reason?: string;
  notice?: TaskLiveNotice;
  newCheckpoints?: number;
  showNewCheckpoints?: boolean;
  presence?: readonly string[];
  beforeFirst?: boolean;
  review?: {
    title: string;
    question: string;
    headline: string;
    authority?: string;
  };
}

export type TaskLiveSelection =
  | { kind: "request" | "notes" | "child" | "chapter"; id: string }
  | { kind: "file"; id: string; version?: number }
  | { kind: "files" | "proposal" | "history" | "outstanding" | "result" }
  | { kind: "suggest" | "record"; id: string; revision: number };

export interface TaskLiveAddress {
  mode: "canvas" | "outline";
  zoom: 0 | 1 | 2;
  chapterId?: string;
  version?: number;
  fullScreen?: boolean;
  selection?: TaskLiveSelection;
}

export interface TaskLiveViewProps extends SceneNavigation {
  taskId: string;
  taskKey: string;
  result?: BoundTaskResult;
  duplicateTaskKeys?: ReadonlySet<string>;
  scene: TaskLiveScene;
  pin?: RecordPinControls;
  address: TaskLiveAddress;
  phone: boolean;
  shortcuts: boolean;
  actors: Readonly<Record<string, RoadActor>>;
  availability?: "loading" | "offline" | "unavailable";
  answers: Readonly<Record<string, TaskLiveAnswer>>;
  proposalOutcome?: ProposalOutcome;
  suggestion?: TaskLiveSuggestion;
  initiallyPaused?: boolean;
  initiallyResumedCheckpoints?: number;
  outlineOrder?: "newest" | "oldest";
  onOutlineOrderChange?: (order: "newest" | "oldest") => void;
  onAddressChange: (next: TaskLiveAddress) => void;
  onBack?: () => void;
  onRetry: () => void;
  onNavigate: (href: string) => void;
  onCopyLink: (href: string) => void;
  canAnswer: (id: string) => boolean;
  canDecideProposal: boolean;
  onAnswer: (id: string, text: string, optionId?: string) => void;
  onUndo: (id: string) => void;
  onProposal: (outcome: ProposalOutcome, id: string, version: number) => void;
  onVerdict: (
    version: number,
    outcome: TaskLiveVerdict,
    reason?: string,
    details?: DecisionDetails,
  ) => void;
  onSuggest: (id: string, revision: number, text: string) => void;
  onWithdraw: () => void;
  onMarkSeen: (throughChapterId?: string) => void;
}

export const lanes = [
  "Asked and decided",
  "Checked and found",
  "Files and links",
] as const;

export function verdictPermissions(
  scene: TaskLiveScene,
  address: TaskLiveAddress,
) {
  const stale =
    scene.version !== undefined &&
    address.version !== undefined &&
    address.version !== scene.version;
  const current = Boolean(
    scene.version &&
    !stale &&
    !scene.verdict &&
    scene.notice?.kind !== "kept-version" &&
    scene.notice?.kind !== "read-only",
  );
  return {
    stale,
    accept: current && scene.canReview,
    change: current && (scene.canReturnOrDecline ?? scene.canReview),
  };
}

export function laneFor(kind: RecordKind) {
  switch (kind) {
    case "decision":
    case "proposal":
    case "answer":
    case "attempt":
      return lanes[0];
    case "check":
    case "finding":
      return lanes[1];
    case "file":
      return lanes[2];
    default:
      return undefined;
  }
}

export function checkpointTally(chapter: TaskLiveChapter) {
  const parts = [
    [
      chapter.records.filter(({ kind }) => kind === "decision").length,
      "decision",
    ],
    [chapter.records.filter(({ kind }) => kind === "check").length, "check"],
    [chapter.records.filter(({ kind }) => kind === "file").length, "file"],
    [chapter.notes.length, "note"],
  ] as const;
  return parts
    .filter(([count]) => count > 0)
    .map(([count, noun]) => `${String(count)} ${noun}${count === 1 ? "" : "s"}`)
    .join(" · ");
}
