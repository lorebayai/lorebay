import { world } from "@lorebay/ui/story-data";
import { routePath } from "../routes";
import type {
  RuleStepUpModel,
  RuleStepUpOpenChange,
} from "../views/spaces/requests/step-up/rule-step-up-model";
import { stepUpRecords } from "./people-step-up";

const baseReview = stepUpRecords.rule.subject.knowledge.review.proposals[0];
if (!baseReview) {
  throw new Error("Missing sample Rule proposal");
}

const secondProposal: typeof baseReview = {
  ...baseReview,
  id: "01950000-0000-7000-8000-000000000092",
  title: "Refund policy for annual plans",
  entry: {
    ...baseReview.entry,
    id: "01950000-0000-7000-8000-000000000093",
    key: "K-8",
    path: "policies/refund-policy",
  },
  rationale: "Keep annual refund commitments consistent across teams.",
  change: {
    ...baseReview.change,
    hash: "sha256:sample-second-rule",
    difference: [
      "{+Annual plans can be refunded within 30 days of purchase.+}",
    ],
  },
};

export const sampleRuleOpenChange: RuleStepUpOpenChange = {
  kind: "open",
  id: baseReview.id,
  title: baseReview.title,
  hash: baseReview.change.hash,
  revision: 1,
  rationale: baseReview.rationale,
  outdated: false,
  isReversal: false,
  canApprove: true,
  canDecline: true,
  proposal: baseReview,
};

export const sampleSecondRuleOpenChange: RuleStepUpOpenChange = {
  kind: "open",
  id: secondProposal.id,
  title: secondProposal.title,
  hash: secondProposal.change.hash,
  revision: 1,
  rationale: secondProposal.rationale,
  outdated: false,
  isReversal: false,
  canApprove: true,
  canDecline: true,
  proposal: secondProposal,
};

const baseModel: RuleStepUpModel = {
  token: "abcd2345",
  namespaceId: "01950000-0000-7000-8000-000000000001",
  namespaceSlug: world.org.slug,
  spaceId: stepUpRecords.rule.target.spaceId,
  spaceSlug: stepUpRecords.rule.target.spaceId,
  spaceName: stepUpRecords.rule.target.space,
  requestId: "01950000-0000-7000-8000-000000000010",
  requestKey: stepUpRecords.rule.requestKey,
  status: "pending",
  createdAt: "2026-11-25T10:42:00.000Z",
  age: stepUpRecords.rule.age,
  asker: {
    kind: "agent",
    id: "01950000-0000-7000-8000-000000000020",
    name: stepUpRecords.rule.asker.name,
    sponsorName: world.me.name,
    harness: stepUpRecords.rule.asker.harness,
    tone: stepUpRecords.rule.asker.tone,
  },
  opener: { kind: "cli" },
  waitsOnReader: true,
  target: {
    title: stepUpRecords.rule.target.title,
    href: stepUpRecords.rule.target.href,
    objectKey: stepUpRecords.rule.requestKey,
    space: stepUpRecords.rule.target.space,
  },
  inboxHref: routePath("inbox"),
  changes: [sampleRuleOpenChange],
  released: ["step_up", "short_links", "space_pages", "inbox"],
};

export const sampleRuleStepUp = {
  oneChange: baseModel,
  twoChanges: {
    ...baseModel,
    changes: [sampleRuleOpenChange, sampleSecondRuleOpenChange],
  } satisfies RuleStepUpModel,
  oneDecidedOfTwo: {
    ...baseModel,
    changes: [
      {
        kind: "decided",
        id: sampleRuleOpenChange.id,
        title: sampleRuleOpenChange.title,
        status: "approved",
        decidedBy: world.me.name,
        decidedAt: "2026-11-25T10:42:00.000Z",
        time: "10:42 AM",
      },
      sampleSecondRuleOpenChange,
    ],
  } satisfies RuleStepUpModel,
  receipt: {
    ...baseModel,
    status: "approved",
    waitsOnReader: false,
    changes: [
      {
        kind: "decided",
        id: sampleRuleOpenChange.id,
        title: sampleRuleOpenChange.title,
        status: "approved",
        decidedBy: world.me.name,
        decidedAt: "2026-11-25T10:42:00.000Z",
        time: "10:42 AM",
        channel: "on the step-up page",
      },
    ],
  } satisfies RuleStepUpModel,
  outOfDate: {
    ...baseModel,
    changes: [
      {
        ...sampleRuleOpenChange,
        outdated: true,
        proposal: {
          ...baseReview,
          written_for: 2,
          out_of_date: true,
        },
      },
    ],
  } satisfies RuleStepUpModel,
  readOnly: {
    ...baseModel,
    waitsOnReader: false,
    changes: [
      {
        ...sampleRuleOpenChange,
        canApprove: false,
        canDecline: false,
      },
    ],
  } satisfies RuleStepUpModel,
};
