import {
  longOrganization,
  scenarioAgents,
  scenarioPeople,
} from "./scenario-cast";
import { longForecast } from "./task-list-examples";
import { reconciliationQuestion, scenarioGoals } from "./work-examples";
import { world } from "./world";

const paymentApproval = {
  id: "muller-payment-approval",
  agent: "Scout",
  recipient: world.me.name,
  spaceId: "ops",
  kind: "Approval",
  question: "Überweisung an Müller GmbH",
  figure: "$41.20",
  age: "1 d",
} as const;

export const inboxRequests = [
  {
    id: "emea-invoice-question",
    agent: scenarioAgents.emea.name,
    spaceId: "ops",
    kind: "Question",
    question: reconciliationQuestion,
    figure: "$1,240,000.00",
    age: "9 d",
    blocking: true,
    options: [
      { id: "pay", label: "Pay all" },
      { id: "hold", label: "Hold" },
    ],
  },
  paymentApproval,
  {
    id: "japanese-invoice-check-result",
    agent: "Lark",
    spaceId: scenarioGoals.invoice.spaceId,
    kind: "Review",
    question: scenarioGoals.invoice.title,
    age: "4 min",
  },
] as const;

export const askedRequestSamples = {
  approval: {
    id: "emea-outgoing-approval",
    recipient: scenarioPeople.bartholomew,
    asker: world.me.name,
    spaceId: "ops",
    kind: "Approval",
    question: reconciliationQuestion,
    age: "9 d",
  },
  question: {
    id: "muller-research-question",
    recipient: scenarioPeople.zoe,
    asker: "Harbor",
    spaceId: "research",
    kind: "Question",
    question: "Überweisung an Müller GmbH · $1,240,000.00?",
    age: "3 d",
  },
} as const;

export const waitingRequestSamples = {
  question: {
    id: "emea-vendor-question-for-priya",
    recipient: "Priya Nair",
    agent: scenarioAgents.emea.name,
    spaceId: "ops",
    kind: "Question",
    question: reconciliationQuestion,
    age: "9 d",
    blocking: true,
  },
  approval: {
    id: "muller-annual-payment-approval",
    recipient: world.me.name,
    agent: "Scout",
    spaceId: "ops",
    kind: "Approval",
    question: "Überweisung an Müller GmbH · $1,240,000.00",
    age: "3 d",
  },
} as const;

export const refundReviewPane = {
  id: "muller-quarterly-payout-question",
  data: {
    kind: "Question",
    question:
      "Before I send the October payout run, should I pay Überweisung an Müller GmbH the full $1,240,000.00? Their invoice is $3,180.00 above the purchase order, and their bank details changed on Nov 18. If you would rather wait, I can hold this one vendor, pay the other 41 today, then ask again on Monday.",
    asker: { name: scenarioAgents.emea.name },
    figure: "$1,240,000.00",
    age: "4 h",
    blocking: true,
  },
  options: [
    "Pay $1,240,000.00 in full",
    "Hold Überweisung an Müller GmbH",
    "請求書の確認",
    "Write my own answer",
  ],
} as const;

export const longInboxCases = {
  mine: [
    {
      id: "international-retainer-approval",
      kind: "Approval",
      agent: "Scout",
      space: "ops",
      q: `Pay ${longOrganization.name} for the October consulting retainer and travel?`,
      fig: "$1,284,000.00",
      age: "2 h",
    },
    {
      id: "vendor-forecast-refund-question",
      kind: "Question",
      agent: "Harbor",
      space: longForecast.space,
      q: `Refund the order in full? The customer wrote three times about ${longForecast.name}.`,
      fig: "$640",
      age: "1 d",
      blocking: true,
    },
    {
      id: "japanese-discount-rules-review",
      kind: "Review",
      agent: "Quill",
      space: "crew",
      q: "割引ルールを一つにまとめる",
      age: "3 h",
    },
  ],
  waiting: {
    id: "launch-kit-long-review",
    kind: "Review",
    space: "crew",
    agent: "Harbor",
    who: scenarioPeople.maximiliana.name,
    q: "Review the international launch kit",
    age: "1 d",
  },
  asked: {
    id: "international-forecast-approval",
    kind: "Approval",
    space: "ops",
    who: scenarioPeople.maximiliana.name,
    q: `Approve the Q4 forecast for ${longOrganization.name}?`,
    age: "9 d",
  },
} as const;
