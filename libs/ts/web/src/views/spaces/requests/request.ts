import type { ReactNode } from "react";
import type { Translate } from "@lorebay/ui/messages";
import { requestAddress } from "@lorebay/ui/request-address";
import type { FileThumbnailPreview } from "@lorebay/ui/file-thumbnail";
import type { MarkdownEntryLink } from "@lorebay/ui/markdown-view";
import type { RequestKind } from "@lorebay/ui/request-chip";
import type { DecisionReview, GoalText } from "../../../api/decision-review";
import type { ProposalDecision } from "../../../api/proposal-decision";
import type { OwnAgentApproval } from "./own-agent-approval/model";

type Section = "goals" | "tasks" | "knowledge";
export type Target = {
  spaceId: string;
  section: Section;
  title: string;
  href?: string;
  objectKey?: string;
  objectId?: string;
  /** True when `href` opens a record's history directly rather than its focused request view. */
  history?: boolean;
  /** Set for a Question or an Approval asked with no task or goal; `title` is then its asker's line. */
  spaceOnly?: true;
};

export function spaceOnlyTarget(
  t: Translate,
  spaceId: string,
  asker: string,
  kind: RequestKind,
): Target {
  const name = asker.trim();
  return {
    spaceId,
    section: "tasks",
    title: name
      ? t("web.requests.name.spaceOnly", { name, kind })
      : t("web.requests.name.spaceOnlyUnnamed", { kind }),
    spaceOnly: true,
  };
}

export function shownTarget(target: Target): Target | undefined {
  return target.spaceOnly ? undefined : target;
}

export type Option = { id: string; label: string; recommended?: boolean };

export type Changes = readonly {
  id: string;
  title: string;
  before: string;
  after: string;
}[];
export type Settled = Readonly<
  Record<string, { verb: "Approved" | "Declined"; reason: string } | undefined>
>;
export interface DecisionDetails {
  pickedOptionId?: string;
  reason?: string;
  reasonChoice?: string | null;
  reasonText?: string;
  version?: number;
  knowledge?: Settled;
  message?: string;
  /** Called when the write or its outcome check confirms the submitted decline. */
  onRecorded?: () => void;
}
export type Decide = (
  verb: string,
  answer: string,
  pointer?: boolean,
  details?: DecisionDetails,
) => void | Promise<void>;

export type ResultEvidence = {
  preview?: FileThumbnailPreview;
  checks?: { passed: number; total: number; claimed?: number };
  fact?: string;
};

export type Request = {
  id: string;
  targetRequestId?: string;
  /** Stable record identity when the request ID is a route key. */
  recordId?: string;
  assignedTo?: string;
  assignedToId?: string;
  askerSponsor?: string;
  submittedVersion?: number;
  /** Bound request version from the allowed `answer_request` decision. */
  answerVersion?: number;
  /** Server-reported live pick hold when pending. */
  hold?: {
    id: string;
    state: "held";
    optionId: string;
    optionLabel: string;
  };
  /** Full unshortened title when `question` was shortened beside a separate target row. */
  fullTitle?: string;
  kind: RequestKind;
  asker: string;
  askerLabel?: string;
  /** The asking agent's ID; `asker` is only its name. */
  askerId?: string;
  askerHarness?: string;
  age: string;
  minutes: number;
  question: string;
  /** Set when `question` is Lorebay's headline, not the asker's words, so nothing quotes it. */
  composed?: boolean;
  target: Target;
  blocking?: boolean;
  /** Set when the question's source task has finished. */
  taskFinished?: boolean;
  takenBackDecisions?: readonly { id: string; words: string }[];
  meanwhile?: string;
  options?: readonly Option[];
  optionOnly?: boolean;
  requiresStepUp?: boolean;
  stepUpHref?: string;
  stepUpScope?: { spaceId?: string };
  approval?: {
    values: readonly { name: string; value: string }[];
    gate?: string;
    gateWording?: string;
    preview?: readonly string[];
    file?: {
      id: string;
      versionId: string;
      versionNumber: number;
      name: string;
      sizeBytes?: number;
      fileKind?: string;
      downloadHref?: string;
      previewState?: "ready" | "preparing" | "unavailable";
    };
  };
  serverWorded?: boolean;
  serverActed?: boolean;
  agentJoin?: boolean;
  why?: string;
  ifNoAnswer?: string;
  ifNoAnswerBy?: string;
  amount?: string;
  payee?: string;
  approvalPeriod?: string;
  result?: ResultEvidence & { name: string };
  changes?: Changes;
  knowledgeEntries?: Readonly<Record<string, MarkdownEntryLink>>;
  who?: string;
  note?: string;
  fold?: readonly Request[];
  askBefore?: string;
  goalAction?:
    "confirm" | "ownership" | "provide" | "proposal" | "change" | "dismiss";
  achievementChecks?: readonly {
    key: string;
    wording: GoalText;
    evidence: readonly string[];
    source: string;
  }[];
  heldSpaceDetail?: string;
  movedReason?: string;
  alreadyHolds?: string;
  review?: DecisionReview;
  reviewError?: string;
  removedKnowledge?: readonly {
    id: string;
    key?: string;
    title: string;
    href?: string;
    rule?: boolean;
    body?: string;
  }[];
  achievement?: {
    checks: readonly {
      key: string;
      text: string;
      by: string;
      when: string;
      proof: string;
      spaceId?: string;
      href?: string;
      claim?: string;
    }[];
    effect: string;
    spend: string;
  };
  goalFact?: { owner: string; passed: number; total: number; due: string };
  person?: boolean;
  due?: number;
  effect?: string;
  ownAgentApproval?: OwnAgentApproval;
};

export function needsStepUp(
  request: Pick<Request, "requiresStepUp" | "stepUpHref">,
) {
  return Boolean(request.requiresStepUp || request.stepUpHref);
}

export function requestHref(
  request: Pick<Request, "id" | "target" | "targetRequestId">,
) {
  const { href } = request.target;
  if (!href) return;
  return requestAddress({
    id: request.targetRequestId ?? request.id,
    target: { ...request.target, href },
  });
}

export type Outcome = {
  verb: string;
  answer: string;
  actor?: string;
  channel?: string;
  byReader?: boolean;
  when?: string;
  pickedUp?: boolean;
  message?: string;
  /** `message` with its quoted values isolated, for drawing. */
  rich?: ReactNode;
  closingKnowledgeDecision?: string;
  knowledgeDecisions?: readonly {
    id: string;
    words: string;
    actor: string | null;
    reason: string | null;
    difference?: readonly string[];
    decision?: ProposalDecision;
  }[];
};

export type HeldPick = { until: number };

export type ClosedQuestionReason =
  "withdrawn" | "stale" | "decided" | "no-access";

/** Why an open question stopped accepting answers while on screen. */
export type ClosedQuestion = {
  reason: ClosedQuestionReason;
  asker?: string;
};

export type Receipt = {
  words: ReactNode;
  detail?: string;
  when: string;
  trail?: {
    answered: string;
    pickedUp?: string;
    addressed?: string;
    href?: string;
  };
  action?: { label: string; run: () => void };
};
