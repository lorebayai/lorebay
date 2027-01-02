import type { Translate } from "@lorebay/ui/messages";
import type { GoalConfirmation } from "../../../../api/goal-confirmation";
import type {
  DecisionReview,
  GoalEditMember,
  GoalEditSource,
  GoalEdits,
  KnowledgeReview,
} from "../../../../api/decision-review";
import type {
  PersonRequestDetail,
  RequestKnowledgeProposal,
} from "../../../../api/requests";

export type RuleStepUpOpener =
  { kind: "cli" } | { kind: "tool"; name: string } | null;

export type RuleStepUpAsker =
  | { kind: "person"; name: string; initials: string }
  | {
      kind: "agent";
      name: string;
      sponsorName: string;
      bareName?: string;
      harness?: string;
      tone?: "tint-1" | "tint-2" | "tint-3";
    };

export type RuleStepUpOpenChange = {
  kind: "open";
  id: string;
  title: string;
  hash: string;
  rationale: string | null;
  outdated: boolean;
  isReversal: boolean;
  canApprove: boolean;
  canDecline: boolean;
  edited?: boolean;
  /** Opens the reader's held edit in the entry editor. */
  editHref?: string;
  proposal: KnowledgeReview & { complete: boolean; previousBody?: string };
};

export type RuleStepUpUnlistedOpenChange = {
  kind: "unlisted_open";
  id: string;
  title: string;
};

export type RuleStepUpNotRuleChange = {
  kind: "not_rule";
  id: string;
  title: string;
};

export type RuleStepUpDecidedChange = {
  kind: "decided";
  id: string;
  title: string;
  status: Exclude<RequestKnowledgeProposal["status"], "pending">;
  decidedBy: string | null;
  decidedAt: string | null;
  time: string;
  channel?: string;
  channel_code?: string | null;
  channel_values?: Record<string, unknown>;
};

export type RuleStepUpChange =
  | RuleStepUpOpenChange
  | RuleStepUpUnlistedOpenChange
  | RuleStepUpNotRuleChange
  | RuleStepUpDecidedChange;

export type RuleStepUpHears =
  | { kind: "one"; name: string }
  | { kind: "both"; agent: string; person: string }
  | null;

export type StepUpShared = {
  hasReusableProof: boolean;
  token: string;
  namespaceId: string;
  namespaceSlug: string;
  spaceId?: string;
  requestKey: string | null;
  status: PersonRequestDetail["status"];
  reason?: string | null;
  age: string;
  asker: RuleStepUpAsker;
  hears: RuleStepUpHears;
  opener: RuleStepUpOpener;
  waitsOnReader: boolean;
  target: { title: string; href?: string; objectKey?: string; space?: string };
  inboxHref?: string;
  /** Opens this specific request inside Inbox when returning from the overflow menu. */
  openInInboxHref?: string;
  released: string[];
  navigation: {
    permissions: string[];
    restrictedTo: readonly string[] | null;
    spaces: { id: string; href: string; lead: boolean }[];
  };
};

type SpacedStepUp = {
  spaceId: string;
  target: { title: string; href?: string; objectKey?: string; space: string };
};

export type GoalCheckCredit =
  { kind: "you" } | { kind: "verifier" | "proof"; id: string; name: string };

export type RuleStepUpModel = StepUpShared &
  SpacedStepUp & {
    kind: "rule";
    requestId: string;
    knowledgeEntries?: Readonly<
      Record<string, { readonly href: string; readonly title: string }>
    >;
    changes: RuleStepUpChange[];
  };
export type GoalStepUpModel = StepUpShared &
  SpacedStepUp & {
    kind: "goal";
    changes: [];
    goal: string;
    goalRevision?: number;
    preview?: GoalConfirmation;
    canNotYet: boolean;
    resolution: PersonRequestDetail["resolution"];
    decidedAt: string | null;
    time: string;
  } & (
    | { requestId: string; goalLink?: undefined }
    | {
        requestId?: undefined;
        goalLink: {
          ownerName: string;
          checkNoLongerPasses?: boolean;
          credits: Partial<Record<string, GoalCheckCredit>>;
          claimants: Partial<Record<string, RuleStepUpAsker>>;
          spendDetails: string[];
          fileEvidence: Partial<
            Record<
              string,
              {
                name: string;
                href: string;
                still?: { src: string; token?: string };
              }
            >
          >;
          receipt?: { kind: "confirmed" } | { kind: "notYet"; date?: string };
          confirmedPursuer?: Extract<RuleStepUpAsker, { kind: "agent" }>;
          recoveryHref?: string;
        };
      }
  );
export type GoalDecisionStepUpModel = StepUpShared &
  SpacedStepUp & {
    kind: "goal-change" | "goal-proposal";
    requestId: string;
    changes: [];
    goal: string;
    proposalVersion: number;
    termsVersion?: number;
    isDrop: boolean;
    isReversal: boolean;
    requiresStepUp: boolean;
    baseRequiresStepUp?: boolean;
    hasCarriedEdit?: boolean;
    canApprove: boolean;
    canDecline: boolean;
    readOnly: boolean;
    edit?: GoalEdits;
    editHash?: string;
    editSource?: GoalEditSource;
    baseEditSource?: GoalEditSource;
    members?: GoalEditMember[];
    review?: Extract<DecisionReview, { kind: "goal" | "goal-terms" }>;
    baseReview?: Extract<DecisionReview, { kind: "goal" | "goal-terms" }>;
    resolution: PersonRequestDetail["resolution"];
    decidedAt: string | null;
    time: string;
  };
export type ApprovalStepUpModel = StepUpShared & {
  kind: "approval";
  requestId: string;
  changes: [];
  action: string;
  gate: string;
  gateWording?: string;
  values: readonly { name: string; value: string }[];
  preview?: readonly string[];
  meanwhile: string | null;
  serverActed?: boolean;
  recoveryHref?: string;
  googleHref?: string;
  frequencyNote?: string;
  resolvedByViewer?: boolean;
  canApprove: boolean;
  canDecline: boolean;
  readOnly: boolean;
  approveVersion?: number;
  approvePreview?: string;
  declineVersion?: number;
  resolution: PersonRequestDetail["resolution"];
  decidedAt: string | null;
  time: string;
};
export type RequestStepUpModel =
  | RuleStepUpModel
  | GoalStepUpModel
  | GoalDecisionStepUpModel
  | ApprovalStepUpModel;

export function stepUpCardId(model: RequestStepUpModel): string {
  return model.kind === "goal"
    ? (model.requestId ?? model.goal)
    : model.requestId;
}

export function isGoalStepUp(
  model: RequestStepUpModel,
): model is GoalStepUpModel | GoalDecisionStepUpModel {
  return (
    model.kind === "goal" ||
    model.kind === "goal-change" ||
    model.kind === "goal-proposal"
  );
}

export type RuleStepUpRefusal = {
  code: string;
  detail?: string;
  messageKey?: Parameters<Translate>[0];
  fallbackKey?: Parameters<Translate>[0];
  retryAtLabel?: string;
};

export type RuleStepUpDeclineError =
  string | Pick<RuleStepUpRefusal, "detail" | "messageKey" | "fallbackKey">;

/** Why a sign-in made for an approval could not finish or confirm the decision. */
export type RuleStepUpSignInNotice =
  | "unfinished"
  | "too_long"
  | "other_account"
  | "cant_approve"
  | "check_request"
  | "check_request_expired"
  | "other_account_sent"
  | "missing";

export type RuleStepUpCardState = {
  mode: "idle" | "confirming" | "declining";
  needsPassword: boolean;
  password: string;
  pending: boolean;
  approveKey?: string;
  refusal?: RuleStepUpRefusal;
  declineError?: RuleStepUpDeclineError;
};

export const initialCardState: RuleStepUpCardState = {
  mode: "idle",
  needsPassword: false,
  password: "",
  pending: false,
};
