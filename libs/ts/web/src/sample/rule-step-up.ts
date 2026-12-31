import { world } from "@lorebay/ui/story-data";
import { routePath } from "../routes";
import type {
  RuleStepUpModel,
  RuleStepUpOpenChange,
} from "../views/spaces/requests/step-up/rule-step-up-model";
import { sharedFrame } from "./frame";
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
    entry: {
      ...baseReview.change.entry,
      path: "policies/refund-policy",
      name: "Refund policy",
      summary: "When an annual plan can be refunded.",
      body: "Annual plans can be refunded within 30 days of purchase.",
    },
    folder: ["policies"],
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
  rationale: secondProposal.rationale,
  outdated: false,
  isReversal: false,
  canApprove: true,
  canDecline: true,
  proposal: secondProposal,
};

const longRationale =
  "Partner teams refund these orders by hand today, and three replies last week promised three different windows. Support, finance and the partner desk agreed on one, and agents that draft customer replies need it before they answer.";
const longBody = [
  "Partner orders shipped outside the EU before the holiday cutoff can be refunded until January 31, counted from the day the carrier confirms delivery.",
  `Send a partner’s request to ${world.worstCase.long.email} with the order number, the carrier’s confirmation and the amount. Do not promise a date for the money before finance replies.`,
  "Orders shipped after the cutoff keep the usual 30-day window.",
].join("\n\n");

const longChange: RuleStepUpOpenChange = {
  ...sampleRuleOpenChange,
  title: world.worstCase.spaceName,
  rationale: longRationale,
  proposal: {
    ...baseReview,
    rationale: longRationale,
    change: {
      ...baseReview.change,
      entry: {
        ...baseReview.change.entry,
        name: world.worstCase.spaceName,
        summary: "When a partner’s order can still be refunded.",
        body: longBody,
      },
      folder: ["policies"],
      difference: [`{+${longBody}+}`],
    },
  },
};

const baseModel: RuleStepUpModel = {
  kind: "rule",
  hasReusableProof: false,
  token: "abcd2345",
  namespaceId: "01950000-0000-7000-8000-000000000001",
  namespaceSlug: world.org.slug,
  spaceId: stepUpRecords.rule.target.spaceId,
  requestId: "01950000-0000-7000-8000-000000000010",
  requestKey: stepUpRecords.rule.requestKey,
  status: "pending",
  age: stepUpRecords.rule.age,
  asker: {
    kind: "agent",
    name: stepUpRecords.rule.asker.name,
    sponsorName: world.me.name,
    harness: stepUpRecords.rule.asker.harness,
    tone: stepUpRecords.rule.asker.tone,
  },
  hears: { kind: "one", name: stepUpRecords.rule.asker.name },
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
  navigation: {
    permissions: ["read_tenant", "read_content"],
    restrictedTo: null,
    spaces: sharedFrame.spaces.map(({ id, href, lead }) => ({
      id,
      href,
      lead,
    })),
  },
};

export const sampleRuleStepUp = {
  oneChange: baseModel,
  handbookChange: {
    ...baseModel,
    changes: [
      {
        ...sampleRuleOpenChange,
        proposal: {
          ...baseReview,
          before: {
            name: baseReview.change.entry.name,
            path: baseReview.change.entry.path,
            summary: baseReview.change.entry.summary,
            rule: true,
          },
          previousBody: `${baseReview.change.entry.body}\n\nUse [Refund handbook](https://partners.rowanfield.example/handbook/returns).`,
          change: {
            ...baseReview.change,
            entry: {
              ...baseReview.change.entry,
              body: `${baseReview.change.entry.body}\n\nUse [Refund handbook](https://partners.rowanfield.example/handbook/refunds).`,
            },
            difference: [
              "Use [-[Refund handbook](https://partners.rowanfield.example/handbook/returns)-]{+[Refund handbook](https://partners.rowanfield.example/handbook/refunds)+}.",
            ],
          },
        },
      },
    ],
  } satisfies RuleStepUpModel,
  longText: {
    ...baseModel,
    changes: [longChange],
  } satisfies RuleStepUpModel,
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
    hears: null,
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
  noLongerARule: {
    ...baseModel,
    changes: [
      sampleRuleOpenChange,
      {
        kind: "not_rule",
        id: sampleSecondRuleOpenChange.id,
        title: sampleSecondRuleOpenChange.title,
      },
    ],
  } satisfies RuleStepUpModel,
};
