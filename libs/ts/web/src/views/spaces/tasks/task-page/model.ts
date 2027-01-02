import type { Translate } from "@lorebay/ui/messages";
import type { InboxDecision } from "../../../../api/requests";
import type { DecisionReview } from "../../../../api/decision-review";
import { viewStateKey } from "../../../../shell/route-navigation";
import type { DecisionDetails, Option } from "../../requests/request";
import { isOtherTaskKey } from "./task-verdict-reason";

export type QuestionBinding = {
  namespace: string;
  spaceId: string;
  recordId: string;
  requestId: string;
  requestRecordId?: string;
  version: number;
  wording: string;
  options?: readonly Option[];
};

export type QuestionPick = { subject: QuestionBinding; optionId: string };

export function questionBinding(
  namespace: string,
  spaceId: string,
  recordId: string,
  request: {
    id: string;
    recordId?: string;
    version?: number;
    wording: string;
    options?: readonly Option[];
  },
): QuestionBinding | undefined {
  const { id, version, wording, options } = request;
  if (!id || !version || !Number.isSafeInteger(version) || version <= 0) return;
  return {
    namespace,
    spaceId,
    recordId,
    requestId: id,
    requestRecordId: request.recordId,
    version,
    wording,
    options,
  };
}

export function questionBindingKey(subject: QuestionBinding) {
  return viewStateKey(
    subject.namespace,
    subject.spaceId,
    subject.recordId,
    subject.requestRecordId ?? subject.requestId,
    subject.version,
    subject.wording,
    subject.options &&
      viewStateKey(
        ...subject.options.map(({ id, label, recommended }) =>
          viewStateKey(id, label, recommended),
        ),
      ),
  );
}

export function matchedQuestion(
  current: QuestionBinding | undefined,
  received: QuestionBinding | undefined,
  optionId?: string,
) {
  return (
    !!current &&
    !!received &&
    questionBindingKey(current) === questionBindingKey(received) &&
    (optionId === undefined ||
      !!current.options?.some(({ id }) => id === optionId))
  );
}

export type BoundTaskResult = {
  spaceId: string;
  taskId: string;
  review: Extract<DecisionReview, { kind: "result" }>;
};

export function taskResultFor(
  result: BoundTaskResult | undefined,
  spaceId: string,
  taskId: string,
  version?: number,
) {
  return result &&
    result.spaceId === spaceId &&
    result.taskId === taskId &&
    result.review.task.result.version === version
    ? result.review
    : undefined;
}

export type LiveTaskResultBinding = {
  spaceId: string;
  taskId: string;
  version: number;
  reviewRevision: number;
};

export function matchesLiveTaskResult(
  binding: LiveTaskResultBinding | undefined,
  spaceId: string,
  taskId: string,
  version?: number,
  reviewRevision?: number,
) {
  return Boolean(
    binding &&
    binding.spaceId === spaceId &&
    binding.taskId === taskId &&
    binding.version > 0 &&
    binding.version === version &&
    (reviewRevision === undefined ||
      (Number.isSafeInteger(reviewRevision) &&
        reviewRevision >= 0 &&
        binding.reviewRevision === reviewRevision)),
  );
}

export function taskDeclineDetails(
  details: DecisionDetails | undefined,
  current: string,
  otherTasks?: ReadonlySet<string>,
): DecisionDetails | undefined {
  const reasonChoice = details?.reasonChoice;
  if (reasonChoice === "unneeded" || reasonChoice === "not_needed")
    return { reasonChoice: "not_needed" };
  if (reasonChoice === "approach" || reasonChoice === "wrong_approach")
    return { reasonChoice: "wrong_approach" };
  const reasonText = details?.reasonText?.trim().toUpperCase();
  if (
    reasonChoice === "duplicate" &&
    reasonText &&
    isOtherTaskKey(reasonText, current) &&
    (!otherTasks || otherTasks.has(reasonText))
  )
    return { reasonChoice, reasonText };
}

import type { TaskStatus } from "../tasks-list/tasks-list-model";

export type Tone =
  "wait" | "new" | "live" | "ok" | "risk" | "off" | "quiet" | "sent";
export type CheckState = "passed" | "claimed" | "failed" | "unchecked";

export interface TestedOutcome {
  id: string;
  pass: boolean;
  by: {
    kind: "agent" | "person";
    id: string;
    name: string;
    harness?: string;
  };
  at: string;
  evidence?: string;
  note?: string;
  independent: boolean;
}

export interface Tested {
  whoKind?: "agent" | "person";
  whoId?: string;
  id: string;
  title: string;
  state: CheckState;
  stateLine?: string;
  claimedOutcome?: "pass" | "fail" | "not_run";
  claimedBy?: string;
  claimHarness?: string;
  who?: string;
  harness?: string;
  when?: string;
  /** Set when `when` holds claim wording instead of a date. */
  whenKind?: "claimed_pass";
  words?: string;
  outcomeEvidence?: string;
  evidence?: string;
  evidenceFileKey?: string;
  evidenceVersion?: number;
  evidenceTombstone?: string;
  outcomes?: readonly TestedOutcome[];
}

export interface Fact {
  id: string;
  label: string;
  value: string;
  sub?: string;
  refParts?: readonly string[];
  subParts?: readonly string[];
  /** Keeps `sub` on the page's narrow side, where others are hidden. */
  keepSub?: boolean;
  href?: string;
  who?: string;
  harness?: string;
  figure?: "off" | "on" | "versions" | "day";
}

export interface RequestPager {
  position: number;
  total: number;
  onPrevious: () => void;
  onNext: () => void;
}

export interface Ask {
  recordId?: string;
  askerId?: string;
  answererId?: string;
  taskId: string;
  spaceId: string;
  id: string;
  kind: "verdict" | "answer" | "prompt" | "approval";
  version?: number;
  /** Explicitly whether the signed-in reader is the request's decider. */
  forReader?: boolean;
  /** Explicitly whether server decisions allow the reader to decide now. */
  canDecide?: boolean;
  /** False for an open question or request that does not block its task. */
  blocking?: boolean;
  who: string;
  bareName?: string;
  harness?: string;
  /** Shown instead of `who`, whose mark it keeps. */
  name?: string;
  verb: string;
  age?: string;
  /** Key (`R-n`) and `?request=R-n` link to the focused request view, when available. */
  requestKey?: string;
  requestHref?: string;
  /** Set when the ask comes from another task. */
  from?: { title: string; href: string };
  title: string;
  short: string;
  act: string;
  options?: { id: string; label: string; recommended?: boolean }[];
  optionOnly?: boolean;
  note?: string;
  answerer?: string;
  chatHint?: string;
  meanwhile?: string;
  fallback?: string;
  fallbackBy?: string;
  approval?: {
    decisions?: readonly InboxDecision[];
    values?: readonly { name: string; value: string }[];
    preview?: readonly string[];
    amount?: string;
    payee?: string;
    period?: string;
    goal: string;
    goalHref: string;
    gate?: string;
    effect?: string;
    stepUpHref?: string;
  };
  prompt?: { text: string; button: string; hint: string };
}

export interface Scene {
  id: string;
  spaceId: string;
  kind: "result" | "now" | "failed" | "delivered" | "planned" | "canceled";
  status?: TaskStatus;
  key: string;
  title: string;
  space: string;
  spaceName?: string;
  viewer: string;
  agent: string;
  agentGone?: boolean;
  nextAttemptPrompt?: string;
  harness?: string;
  sponsor: string;
  sponsorFormer?: boolean;
  personIsAgentSponsor?: boolean;
  role?: "owner" | "admin" | "contributor" | "viewer";
  abandonable?: boolean;
  claimLapsed?: boolean;
  claimLapsedSince?: string;
  noReviewerReason?: string;
  answerAlready?: string;
  relatedTask?: { title: string; href: string; relation: string };
  headline?: string;
  tone: Tone;
  word: string;
  /** A person whose face leads the status chip. */
  face?: string;
  why: string;
  /** Relative age for failed, returned, or canceled phone summaries. */
  settledAge?: string;
  statusBy?: string;
  standingVerdictId?: string;
  verdictChannel?: string;
  verdictRelayQuote?: string;
  verdictRelayBy?: string;
  verdictRelayAttribution?: string;
  /** Standing verdict words formatted server-side (not quoted as free text). */
  verdictWords?: boolean;
  verdictState?: "accepted" | "changes_requested" | "declined";
  verdictVersion?: number;
  verdictOwnParty?: boolean;
  verdictDate?: string;
  verdictTag?: string;
  verdictDeclineCode?: "duplicate" | "not_needed" | "wrong_approach";
  verdictDeclineReason?: string;
  verdictDeclineOfKey?: string;
  facts: readonly Fact[];
  ask?: Ask;
  comments: number;
}

/** The accept button's words; with one version there is none to tell apart. */
export function acceptWords(t: Translate, version: number, named: boolean) {
  if (version <= 1) return t("web.tasks.looksGood");
  return named
    ? t("web.tasks.taskReview.acceptVersion", { version })
    : t("web.tasks.taskReview.acceptResult");
}

/** Heads a prompt the page offers, which nobody is waiting for. */
export function offerWords(t: Translate, kind: Scene["kind"]) {
  return kind === "failed"
    ? t("web.tasks.nextStep")
    : t("web.tasks.nextAttempt");
}

export function isUnrequestedDelivery(scene: Pick<Scene, "kind" | "status">) {
  return scene.kind === "delivered" && scene.status === "delivered";
}

export interface TaskActor {
  initials?: string;
  agent?: boolean;
  tint?: 1 | 2 | 3;
}

export function isAskForReader(
  ask: Pick<Ask, "forReader" | "answerer">,
  viewer: string,
) {
  return ask.forReader ?? Boolean(viewer && ask.answerer === viewer);
}
