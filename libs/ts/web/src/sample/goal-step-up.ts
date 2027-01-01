import { stepUpRecords } from "./people-step-up";
import { reviewRequests } from "./review-evidence";
import { sampleRuleStepUp } from "./rule-step-up";
import { quotedWords } from "./goal-words";
import { routePath } from "../routes";
import { initials } from "../views/people/members/model";
import { requiredFixture } from "./required-fixture";
import { recordsFor } from "./task-files";
import { world } from "@lorebay/ui/story-data";
import {
  goalEditSourceFromTerms,
  type GoalEditMember,
  type StepUpEditReview,
} from "../api/decision-review";
import type {
  GoalDecisionStepUpModel,
  GoalStepUpModel,
  RuleStepUpAsker,
} from "../views/spaces/requests/step-up/rule-step-up-model";

const request = stepUpRecords.claimed;
export const sampleGoalStepUp: GoalStepUpModel = {
  ...sampleRuleStepUp.oneChange,
  kind: "goal",
  changes: [],
  spaceId: requiredFixture(request.target.spaceId, "goal space"),
  goal: "01950000-0000-7000-8000-000000000041",
  goalRevision: request.subject.preview.revision,
  requestKey: request.requestKey,
  age: request.age,
  asker: {
    kind: "agent",
    name: request.asker.name,
    sponsorName: request.asker.sponsor,
    harness: request.asker.harness,
    tone: request.asker.tone,
  },
  target: {
    ...request.target,
    space: request.target.space ?? sampleRuleStepUp.oneChange.target.space,
  },
  hears: { kind: "one", name: request.asker.name },
  preview: {
    ...request.subject.preview,
    checks: request.subject.preview.checks.map((check) =>
      check.key === "C-2"
        ? {
            ...check,
            evidence: check.evidence.map((evidence) => ({
              ...evidence,
              url: "http://research.example.com/interview-notes",
            })),
          }
        : check,
    ),
  },
  canNotYet: true,
  resolution: null,
  decidedAt: null,
  time: "",
};

export const sampleRevisedGoalStepUp: GoalStepUpModel = {
  ...sampleGoalStepUp,
  goalRevision: stepUpRecords.claimedRevised.subject.preview.revision,
  preview: stepUpRecords.claimedRevised.subject.preview,
};

export function goalStepUpReceipt(notYet: boolean): GoalStepUpModel {
  return {
    ...sampleGoalStepUp,
    status: "resolved",
    hears: null,
    preview: undefined,
    canNotYet: false,
    decidedAt: "2026-11-25T10:42:00.000Z",
    time: "10:42 AM",
    resolution: {
      by: { id: world.me.person, name: world.me.name },
      resolved_at: "2026-11-25T10:42:00.000Z",
      channel: "on the step-up page",
      decision: notYet ? "not_yet_goal" : "confirm_goal",
      outcome: notYet ? "The EU page isn't live" : "Goal confirmed achieved",
      version: 2,
      bound: {},
      relay: null,
      not_me: null,
    },
  };
}

const goalDecisionBase = {
  ...sampleRuleStepUp.oneChange,
  changes: [] as [],
  spaceId: requiredFixture(request.target.spaceId, "goal space"),
  goal: "01950000-0000-7000-8000-000000000041",
  requestKey: request.requestKey,
  age: request.age,
  asker: {
    kind: "agent" as const,
    name: request.asker.name,
    sponsorName: request.asker.sponsor,
    harness: request.asker.harness,
    tone: request.asker.tone,
  },
  target: {
    ...request.target,
    space: request.target.space ?? sampleRuleStepUp.oneChange.target.space,
  },
  hears: { kind: "one" as const, name: request.asker.name },
  opener: { kind: "cli" as const },
  canApprove: true,
  canDecline: true,
  readOnly: false,
  resolution: null,
  decidedAt: null,
  time: "",
};

export const sampleGoalEditMembers: GoalEditMember[] = Array.from(
  new Map(
    [
      reviewRequests.terms.review.owner,
      ...reviewRequests.terms.review.terms.gates.map((gate) => gate.person),
    ].map((person) => [person.id, { id: person.id, name: person.name }]),
  ).values(),
);

const sampleProposalTerms = {
  ...reviewRequests.terms.review.terms,
  version: 1,
};

const sampleGoalProposalSource = goalEditSourceFromTerms(
  goalDecisionBase.target.title,
  sampleProposalTerms,
);

const sampleGoalChangeSource = goalEditSourceFromTerms(
  reviewRequests.goalChange.review.change.title,
  {
    ...sampleProposalTerms,
    version: 4,
    deadline: "2026-12-17",
  },
);

export const sampleGoalProposalStepUp: GoalDecisionStepUpModel = {
  ...goalDecisionBase,
  kind: "goal-proposal",
  proposalVersion: 2,
  isDrop: false,
  isReversal: false,
  requiresStepUp: false,
  opener: null,
  editSource: sampleGoalProposalSource,
  members: sampleGoalEditMembers,
  review: {
    ...reviewRequests.terms.review,
    terms: sampleProposalTerms,
  },
};

export const sampleGoalChangeNoStepUp: GoalDecisionStepUpModel = {
  ...goalDecisionBase,
  kind: "goal-change",
  proposalVersion: 3,
  termsVersion: 4,
  isDrop: false,
  isReversal: false,
  requiresStepUp: false,
  baseRequiresStepUp: false,
  opener: null,
  editSource: sampleGoalChangeSource,
  members: sampleGoalEditMembers,
  review: {
    kind: "goal",
    change: {
      ...reviewRequests.goalChange.review.change,
      freshSignIn: false,
      difference: [reviewRequests.goalChange.review.change.difference[0] ?? ""],
      effects: [],
    },
  },
  baseReview: {
    kind: "goal",
    change: {
      ...reviewRequests.goalChange.review.change,
      freshSignIn: false,
      difference: [reviewRequests.goalChange.review.change.difference[0] ?? ""],
      effects: [],
    },
  },
};

export const sampleGoalChangeStepUp: GoalDecisionStepUpModel = {
  ...goalDecisionBase,
  kind: "goal-change",
  proposalVersion: 3,
  termsVersion: 4,
  isDrop: false,
  isReversal: false,
  requiresStepUp: true,
  baseRequiresStepUp: true,
  opener: { kind: "tool", name: request.asker.harness ?? "Claude Code" },
  editSource: sampleGoalChangeSource,
  members: sampleGoalEditMembers,
  review: reviewRequests.goalChange.review,
  baseReview: reviewRequests.goalChange.review,
};

export const sampleGoalCarriedEditStepUp: GoalDecisionStepUpModel = {
  ...sampleGoalChangeStepUp,
  opener: { kind: "cli" },
  hasCarriedEdit: true,
  editHash: "carried-step-up-hash",
  edit: { due: "2026-12-20" },
  editSource: { ...sampleGoalChangeSource, deadline: "2026-12-20" },
  baseEditSource: sampleGoalChangeSource,
  review: {
    kind: "goal",
    change: {
      ...reviewRequests.goalChange.review.change,
      difference: [
        "Deadline: 2026-12-10 → 2026-12-20 · makes it easier",
        reviewRequests.goalChange.review.change.difference[1] ?? "",
      ],
    },
  },
};

export const sampleGoalCarriedEditClearsStepUp: GoalDecisionStepUpModel = {
  ...sampleGoalChangeStepUp,
  opener: { kind: "cli" },
  requiresStepUp: false,
  baseRequiresStepUp: true,
  hasCarriedEdit: true,
  editHash: "carried-clears-hash",
  edit: { due: "2026-12-20" },
  editSource: { ...sampleGoalChangeSource, deadline: "2026-12-20" },
  baseEditSource: sampleGoalChangeSource,
  review: {
    kind: "goal",
    change: {
      ...reviewRequests.goalChange.review.change,
      freshSignIn: false,
      difference: ["Deadline: 2026-12-10 → 2026-12-20 · makes it easier"],
      effects: [],
    },
  },
};

export const sampleGoalEditClearsReview: StepUpEditReview = {
  title: reviewRequests.goalChange.review.change.title,
  difference: ["Deadline: 2026-12-10 → 2026-12-20 · makes it easier"],
  effects: [],
  preview: {
    health: "on_track",
    reason: "1 of 4 checks passed, 15 d left",
  },
  terms: {
    ...sampleProposalTerms,
    version: 4,
    deadline: "2026-12-20",
    checks: sampleProposalTerms.checks.map((check, index) => ({
      ...check,
      state: index === 0 ? "passed" : "not_checked",
    })),
  },
  requires_step_up: false,
  edit_hash: "edit-clears-hash",
};

export const sampleGoalProposalEditReview: StepUpEditReview = {
  title: "Q4 customer stories and FAQ",
  difference: ["Title: Q4 customer stories and FAQ", "Due: 2026-12-20"],
  effects: [],
  preview: {
    health: "proposed",
    reason: "Waiting on approval",
  },
  terms: {
    ...sampleProposalTerms,
    deadline: "2026-12-20",
    checks: sampleProposalTerms.checks.map((check) => ({
      ...check,
      state: "not_checked",
    })),
  },
  requires_step_up: false,
  edit_hash: "proposal-edit-hash",
};

export const sampleGoalEditRequiresReview: StepUpEditReview = {
  title: reviewRequests.goalChange.review.change.title,
  difference: [
    "Deadline: 2026-12-10 → 2026-12-17 · makes it easier",
    "C-2: Every published quote matches the interview → Every published quote matches the signed interview notes · reworded · review it as making it easier",
  ],
  effects: ["C-2’s wording changes, so Tide’s pass on it clears."],
  preview: {
    health: "at_risk",
    reason: "1 of 4 checks passed, 12 d left",
  },
  terms: {
    ...sampleProposalTerms,
    version: 4,
    deadline: "2026-12-17",
    checks: sampleProposalTerms.checks.map((check, index) => ({
      ...check,
      state: index === 0 ? "passed" : "not_checked",
    })),
  },
  requires_step_up: true,
  edit_hash: "edit-requires-hash",
};

export const sampleGoalDropStepUp: GoalDecisionStepUpModel = {
  ...goalDecisionBase,
  kind: "goal-change",
  proposalVersion: 2,
  termsVersion: 4,
  isDrop: true,
  isReversal: false,
  requiresStepUp: false,
  review: {
    kind: "goal",
    change: {
      ...reviewRequests.goalDrop.review.change,
      version: 2,
      rationale: "Merging this work into the winter release.",
    },
  },
};

export const sampleGoalReversalStepUp: GoalDecisionStepUpModel = {
  ...goalDecisionBase,
  kind: "goal-change",
  proposalVersion: 4,
  termsVersion: 3,
  isDrop: false,
  isReversal: true,
  requiresStepUp: false,
  asker: {
    kind: "person",
    name: world.me.name,
    initials: "MB",
  },
  hears: null,
  opener: null,
  review: reviewRequests.goalReversal.review,
};

export const sampleGoalDecisionReadOnly: GoalDecisionStepUpModel = {
  ...sampleGoalChangeStepUp,
  canApprove: false,
  canDecline: false,
  readOnly: true,
};

export const sampleGoalDecisionStale: GoalDecisionStepUpModel = {
  ...sampleGoalChangeStepUp,
  status: "stale",
  reason: "G-1 is at terms v5",
  opener: null,
  canApprove: false,
  canDecline: false,
  hears: null,
  review: undefined,
};

export function goalDecisionReceipt(
  base: GoalDecisionStepUpModel,
  options: {
    decision: "approve_goal" | "decline_goal";
    channel: string;
    outcome?: string;
    edited?: boolean;
  },
): GoalDecisionStepUpModel {
  return {
    ...base,
    status: "resolved",
    opener: null,
    canApprove: false,
    canDecline: false,
    hears: null,
    review: undefined,
    decidedAt: "2026-11-25T10:42:00.000Z",
    time: "10:42 AM",
    resolution: {
      by: { id: world.me.person, name: world.me.name },
      resolved_at: "2026-11-25T10:42:00.000Z",
      channel: options.channel,
      decision: options.decision,
      outcome:
        options.outcome ??
        (options.decision === "approve_goal"
          ? base.isDrop
            ? "Goal dropped"
            : "Approved"
          : base.isReversal
            ? "Dismissed"
            : "Declined"),
      version: base.proposalVersion,
      drops_goal:
        base.isDrop && options.decision === "approve_goal" ? true : undefined,
      edited: options.edited ? true : undefined,
      bound: {},
      relay: null,
      not_me: null,
    },
  };
}

const goalLinkChecks = [
  "Print contract is signed",
  "The launch page is ready",
  "Launch mail is written",
  "212 of 200 people signed up",
  "FAQ is public",
  "Press note is out",
  "Support pages are linked",
  "The help desk is open",
  "The team reviewed translations",
  "Refund cases are reconciled",
  "The welcome guide is ready",
];
const goalLinkProof = requiredFixture(
  world.files.find(({ id }) => id === "crew-launch-preview"),
  "launch preview",
);
const goalLinkChecklist = requiredFixture(
  recordsFor("mixed", false).find(({ id }) => id === "pdf")?.filename,
  "rollout checklist filename",
);
const goalLinkChecklistStill = new URL(
  "./task-assets/crew-rollout-checklist-page.png",
  import.meta.url,
).href;
const goalLinkVerifier = requiredFixture(
  world.people.find(({ id }) => id === "miles"),
  "Miles",
);
const goalLinkReviewer = requiredFixture(
  world.people.find(({ id }) => id === "jordan"),
  "Jordan",
);
const goalLinkFileHref = routePath("file_link", { token: "cdm56789" });
const goalLinkClaimingAgent = requiredFixture(
  world.agents.find(({ id }) => id === "quill"),
  "Quill",
);
const goalLinkClaimant: RuleStepUpAsker = {
  kind: "agent",
  name: goalLinkClaimingAgent.name,
  harness: goalLinkClaimingAgent.harness,
  sponsorName: goalLinkClaimingAgent.sponsor,
};

export function sampleGoalLink(
  options: {
    count?: number;
    claimed?: number;
    file?: boolean;
    closed?: boolean;
    long?: boolean;
    password?: boolean;
    noPursuer?: boolean;
    receipt?: "confirmed" | "notYet";
  } = {},
): GoalStepUpModel {
  const checks = goalLinkChecks
    .slice(0, options.count ?? 6)
    .map((words, index) => ({
      key: `C-${String(index + 1)}`,
      wording: quotedWords(
        options.long && index === 0
          ? world.worstCase.spaceName
          : options.file && index === 0
            ? "The rollout checklist is ready"
            : words,
        world.me.name,
      ),
      state:
        index < (options.claimed ?? 0)
          ? ("claimed_pass" as const)
          : ("passed" as const),
      state_line:
        index < (options.claimed ?? 0)
          ? goalLinkClaimant.name
          : goalLinkVerifier.name,
      source:
        index < (options.claimed ?? 0)
          ? goalLinkClaimant.name
          : goalLinkVerifier.name,
      evidence: [
        {
          label:
            options.file && index === 0
              ? goalLinkChecklist
              : goalLinkProof.name,
          url: goalLinkFileHref,
          attached: null,
        },
      ],
    }));
  const credits = Object.fromEntries(
    checks.map(({ key }, index) => [
      key,
      index < 5
        ? { kind: "verifier" as const, ...goalLinkVerifier }
        : index < 8
          ? { kind: "verifier" as const, ...goalLinkReviewer }
          : index < 10
            ? { kind: "you" as const }
            : {
                kind: "proof" as const,
                id: goalLinkProof.id,
                name: goalLinkProof.name,
              },
    ]),
  );
  const receipt = options.receipt;
  const closed = Boolean(receipt || options.closed);
  const showEffects = options.count === undefined;
  const agentName = request.asker.name;
  const reportedSpend = "Spend $310 of $350";
  const spendGuidance = [
    "Each agent's own tool enforces its limits.",
    `Stopping happens in ${agentName}'s own chat`,
  ];
  return {
    ...sampleGoalStepUp,
    requestId: undefined,
    requestKey: null,
    opener: null,
    hears: null,
    target: {
      ...sampleGoalStepUp.target,
      title: options.long ? world.worstCase.spaceName : "Launch Crew",
    },
    asker:
      receipt === "confirmed" || options.noPursuer
        ? {
            kind: "person",
            name: world.me.name,
            initials: initials(world.me.name),
          }
        : options.long
          ? {
              ...sampleGoalStepUp.asker,
              name: world.worstCase.longNonLatinName,
            }
          : sampleGoalStepUp.asker,
    goalLink: {
      ownerName: world.me.name,
      checkNoLongerPasses: options.closed,
      credits,
      claimants: Object.fromEntries(
        checks
          .filter(({ state }) => state === "claimed_pass")
          .map(({ key }) => [key, goalLinkClaimant]),
      ),
      spendDetails: showEffects ? [reportedSpend, ...spendGuidance] : [],
      recoveryHref: options.password ? routePath("forgot_password") : undefined,
      fileEvidence: options.file
        ? {
            "C-1": {
              name: goalLinkChecklist,
              href: goalLinkFileHref,
              still: { src: goalLinkChecklistStill },
            },
          }
        : {},
      receipt: receipt ? { kind: receipt } : undefined,
      confirmedPursuer:
        receipt === "confirmed" && sampleGoalStepUp.asker.kind === "agent"
          ? sampleGoalStepUp.asker
          : undefined,
    },
    preview: closed
      ? undefined
      : {
          revision: 2,
          checks,
          effects: showEffects
            ? [
                `Takes ${agentName} off G-1`,
                "cancels 1 planned task",
                "tells T-4's agent",
              ]
            : [],
          decision_effects: showEffects
            ? [
                {
                  kind: "cancel",
                  words: "If you confirm, 1 planned task is canceled.",
                },
                {
                  kind: "other",
                  words: `${agentName} stops leading this goal.`,
                },
                {
                  kind: "other",
                  words: "The agent on 1 open task will be told.",
                },
              ]
            : [],
          spend: showEffects ? [reportedSpend, ...spendGuidance] : [],
        },
    status:
      receipt === "confirmed"
        ? "approved"
        : receipt
          ? "rejected"
          : options.closed
            ? "stale"
            : "pending",
    canNotYet: !closed,
    reason: receipt === "notYet" ? "The mail still says $39." : undefined,
    decidedAt: receipt ? "2026-11-25T10:42:00.000Z" : null,
    time: receipt ? "10:42 AM" : "",
  };
}
