import type { Translate } from "@lorebay/ui/messages";
import type { ReactNode } from "react";
import type { SceneNavigation } from "../../../../shell/route-navigation";
import type { DecisionDetails } from "../../requests/request";
import {
  questionBinding,
  type BoundTaskResult,
  type QuestionBinding,
  type QuestionPick,
} from "../../tasks/task-page/model";
import type { AvatarStackPerson } from "@lorebay/ui/avatar";
import type { RoadActor } from "@lorebay/ui/goal-live-road";
import type { RecordPinControls } from "@lorebay/ui/pin-button";
import type { Doc } from "@lorebay/ui/result-reader";
import type { FileRecord } from "../../tasks/task-page/files-model";
import type { Tested } from "../../tasks/task-page/model";

import type {
  BoundKnowledgeReview,
  BoundResultAuthority,
  KnowledgeProposalBinding,
} from "../../requests/step-up/model";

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
  /** The tool `actor` works in; a person has none. */
  harness?: string;
  when: string;
  /** Human-readable ID shown beside the revision; omitted when the record has none. */
  key?: string;
  /** Where this record's key links, such as a request's page. */
  keyHref?: string;
  /** The tested item this record represents, when different from `id`. */
  testId?: string;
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
  /** The checkpoint's own words, in Markdown. */
  body?: string;
  /** Records the server holds, when fewer are loaded. */
  count?: number;
  failed?: boolean;
  state?: "loading" | "unavailable" | { retry: () => void };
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
  recordId?: string;
  version?: number;
  taskId: string;
  taskRecordId?: string;
  spaceId: string;
  title: string;
  short: string;
  asker: string;
  askerId?: string;
  askerHarness?: string;
  answerer: string;
  /** Names only label; IDs decide who may answer. */
  answererId?: string;
  age: string;
  why: string;
  meanwhile: string;
  fallback?: string;
  fallbackBy?: string;
  chat: boolean;
  chatHint?: string;
  options: readonly { id: string; label: string; recommended?: boolean }[];
  amount?: string;
  /** Set for a request this view can't decide: where to decide it. */
  reviewHref?: string;
  /** The kind of request, used to name the action that opens it. */
  kind?: "question" | "approval" | "request";
}

interface TaskLiveProposal {
  id: string;
  knowledge?: BoundKnowledgeReview;
  targetHref?: string;
  handoffHref?: string;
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
  status:
    | "Done"
    | "Waiting"
    | "Failed"
    | "Canceled"
    | "Planned"
    | "Working"
    | "Quiet";
  quietWords?: string;
  chapter: string;
  actor: string;
  harness?: string;
  waitingOn?: string;
  href?: string;
}

export type TaskLiveVerdict = "accepted" | "returned" | "declined";
export type ProposalOutcome = {
  binding: KnowledgeProposalBinding;
  outcome: "approved" | "declined";
  actor?: string;
  when?: string;
};
type ProposalDecision = {
  operation: "approve_knowledge" | "decline_knowledge";
  binding: KnowledgeProposalBinding;
  details?: DecisionDetails;
};

type SuggestionIdentity = {
  id: string;
  taskId: string;
  spaceId: string;
  readerId: string;
  anchor: { id: string; revision: number };
};

type SuggestionWithdrawal = SuggestionIdentity & { authorId: string };

export interface TaskLiveAnswer {
  subject: QuestionBinding;
  optionId?: string;
  text: string;
  status: "held" | "recorded";
  when: string;
  remainingSeconds?: number;
  channel?: string;
}

export interface TaskLiveSuggestion extends SuggestionIdentity {
  text: string;
  author: {
    id: string;
    name: string;
    kind: "person" | "agent";
    ownerId?: string;
  };
  canWithdraw: boolean;
  status: "Sent" | "Picked up" | "Addressed" | "Declined" | "Outdated";
  note?: string;
  receipts: readonly {
    stage: "Sent" | "Picked up" | "Addressed" | "Declined";
    when: string;
    changed?: { id: string; revision: number };
  }[];
}

type TaskLiveNotice =
  | {
      kind:
        | "archived"
        | "moved"
        | "removed"
        | "read-only"
        | "kept-version"
        | "expired-version";
      text: string;
      destination?: { href: string; label: string };
    }
  | {
      kind: "offline";
      text?: string;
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
    | "Planned"
    | "Working"
    | "Quiet"
    | "Waiting on a person"
    | "To review"
    | "Done"
    | "Failed"
    | "Canceled"
    | "Returned"
    | "Declined";
  quietWords?: string;
  agent: string;
  harness?: string;
  sponsor: string;
  personIsAgentSponsor?: boolean;
  viewer: string;
  viewerId?: string;
  goal: string;
  goalHref: string;
  elapsed: string;
  started: string;
  updated: string;
  liveAge: string;
  attempt: number;
  version?: number;
  steps?: { done: number; total: number };
  next?: string;
  tested: readonly Tested[];
  chapters: readonly TaskLiveChapter[];
  files: readonly TaskLiveFile[];
  requests: readonly TaskLiveQuestion[];
  children: readonly TaskLiveChild[];
  canSuggest: boolean;
  canReview: boolean;
  canReturnOrDecline?: boolean;
  canReturn?: boolean;
  canDecline?: boolean;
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
  presence?: readonly AvatarStackPerson[];
  beforeFirst?: boolean;
  review?: {
    requestId?: string;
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
  readerId: string;
  resultAuthority?: BoundResultAuthority;
  result?: BoundTaskResult;
  duplicateTaskKeys?: ReadonlySet<string>;
  scene: TaskLiveScene;
  pin?: RecordPinControls;
  spaceBanner?: ReactNode;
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
  /** A server-backed pause: the caller freezes the scene it passes. */
  pause?: {
    paused: boolean;
    onChange: (paused: boolean) => void;
    arrivals: number;
  };
  chapterPage?: { has: boolean; loading: boolean; load: () => void };
  /** The task page's own decision controls, for the one selected request. */
  requestCard?: {
    /** `show` also opens the request's sheet on a phone. */
    select: (id: string, show?: boolean) => void;
    card: (id: string) => ReactNode;
    dock: ReactNode;
  };
  /** Added to the copied live address, such as the open chapter. */
  linkQuery?: string;
  quietPrompt?: string;
  askSponsor?: {
    label: string;
    onClick: (trigger: HTMLElement) => void;
    receipt?: string;
  };
  outlineOrder?: "newest" | "oldest";
  onOutlineOrderChange?: (order: "newest" | "oldest") => void;
  onViewChange?: (change: {
    mode?: TaskLiveAddress["mode"];
    zoom?: TaskLiveAddress["zoom"];
  }) => void;
  onAddressChange: (next: TaskLiveAddress) => void;
  onBack?: () => void;
  onRetry: () => void;
  onNavigate: (href: string) => void;
  onCopyLink: (href: string) => void;
  canAnswer: (id: string) => boolean;
  canDecideProposal: boolean;
  onAnswer: (subject: QuestionBinding, text: string, optionId?: string) => void;
  onUndo: (pick: QuestionPick) => void;
  onProposal: (decision: ProposalDecision) => void;
  onVerdict: (
    version: number,
    outcome: TaskLiveVerdict,
    reason?: string,
    details?: DecisionDetails,
    binding?: { requestId: string; taskId: string },
  ) => void;
  onSuggest: (id: string, revision: number, text: string) => void;
  onWithdraw: (suggestion: SuggestionWithdrawal) => void;
  onMarkSeen?: (throughChapterId?: string) => void;
}

/** Nothing is running: the run ended, or no one holds the task. */
export function isStopped({ terminal, status }: TaskLiveScene) {
  return Boolean(terminal) || status === "Planned";
}

export const laneCodes = ["asked", "checked", "files"] as const;
export type LaneCode = (typeof laneCodes)[number];

const laneKeys = {
  asked: "web.outlines.task.laneAsked",
  checked: "web.outlines.task.laneChecked",
  files: "web.outlines.task.laneFiles",
} as const satisfies Record<LaneCode, string>;

export function laneLabel(t: Translate, lane: LaneCode) {
  return t(laneKeys[lane]);
}

const childStatusKeys = {
  Done: "web.outlines.task.statusDone",
  Waiting: "web.outlines.task.statusWaiting",
  Failed: "web.outlines.task.statusFailed",
  Canceled: "web.outlines.task.statusCanceled",
  Planned: "web.outlines.task.statusPlanned",
  Working: "web.outlines.task.statusWorking",
  Quiet: "web.outlines.task.statusQuiet",
} as const satisfies Record<TaskLiveChild["status"], string>;

export function childStatusLabel(
  t: Translate,
  { status, quietWords }: Pick<TaskLiveChild, "status" | "quietWords">,
) {
  return quietWords ?? t(childStatusKeys[status]);
}

export function isolateText(value: string) {
  return `\u2068${value}\u2069`;
}

export function verdictPermissions(
  scene: TaskLiveScene,
  address: TaskLiveAddress,
) {
  const stale =
    scene.version !== undefined &&
    address.version !== undefined &&
    address.version !== scene.version;
  const current = Boolean(
    scene.version && !stale && !scene.verdict && !scene.notice,
  );
  return {
    stale,
    accept: current && scene.canReview,
    change: current && !!(scene.canReturn || scene.canDecline),
    return: current && !!scene.canReturn,
    decline: current && !!scene.canDecline,
  };
}

export function taskQuestionBinding(
  namespace: string,
  question: TaskLiveQuestion,
) {
  return questionBinding(
    namespace,
    question.spaceId,
    question.taskRecordId ?? question.taskId,
    {
      id: question.id,
      recordId: question.recordId,
      version: question.version,
      wording: question.title,
      options: question.options,
    },
  );
}

export function suggestionWithdrawal(
  suggestion: TaskLiveSuggestion,
  readerId: string,
) {
  const { id, taskId, spaceId, anchor, author } = suggestion;
  if (
    !id ||
    !readerId ||
    !author.id ||
    suggestion.readerId !== readerId ||
    suggestion.status !== "Sent" ||
    !suggestion.canWithdraw ||
    (author.kind === "person"
      ? author.id !== readerId
      : author.ownerId !== readerId)
  )
    return;
  return { id, taskId, spaceId, readerId, authorId: author.id, anchor };
}

export function laneFor(kind: RecordKind): LaneCode | undefined {
  switch (kind) {
    case "decision":
    case "proposal":
    case "answer":
    case "attempt":
      return "asked";
    case "check":
    case "finding":
      return "checked";
    case "file":
      return "files";
    default:
      return undefined;
  }
}

export function evidenceFile(
  files: ReadonlyMap<string, TaskLiveFile>,
  test: Tested | undefined,
  id: string | undefined,
): TaskLiveFile | undefined {
  if (!id || test?.evidenceTombstone || test?.evidenceVersion === undefined)
    return undefined;
  const file = files.get(id);
  if (
    !file ||
    file.id !== id ||
    file.id !== test.evidence ||
    file.version !== test.evidenceVersion
  )
    return undefined;
  return file;
}

export function checkpointTally(t: Translate, chapter: TaskLiveChapter) {
  if (chapter.count !== undefined && chapter.records.length < chapter.count)
    return t("web.outlines.task.tallyRecords", { count: chapter.count });
  const parts = [
    [
      chapter.records.filter(({ kind }) => kind === "decision").length,
      "web.outlines.task.tallyDecisions",
    ],
    [
      chapter.records.filter(({ kind }) => kind === "check").length,
      "web.outlines.task.tallyChecks",
    ],
    [
      chapter.records.filter(({ kind }) => kind === "file").length,
      "web.outlines.task.tallyFiles",
    ],
    [chapter.notes.length, "web.outlines.menu.notes"],
  ] as const;
  return parts
    .filter(([count]) => count > 0)
    .map(([count, key]) => t(key, { count }))
    .join(" · ");
}
