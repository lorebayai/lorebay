import { world } from "@lorebay/ui/story-data";
import { octoberPrintGate, requests } from "./inbox";
import { requiredFixture } from "./required-fixture";
import { sampleRuleStepUp } from "./rule-step-up";
import { stepUpActor, stepUpRecords } from "./people-step-up";
import type { ApprovalStepUpModel } from "../views/spaces/requests/step-up/rule-step-up-model";

const gateRequest = stepUpRecords.gate;
const sourceRequest = requiredFixture(
  requests.find((request) => request.id === "R-33"),
  "R-33",
);
const otherPerson = requiredFixture(
  world.people.find((person) => person.id === "miles"),
  "miles person",
);

export const sampleApprovalStepUp: ApprovalStepUpModel = {
  ...sampleRuleStepUp.oneChange,
  kind: "approval",
  changes: [],
  token: "gate-approval-token",
  requestId: "01950000-0000-7000-8000-000000000033",
  requestKey: gateRequest.requestKey,
  age: gateRequest.age,
  asker: {
    kind: "agent",
    name: gateRequest.asker.name,
    sponsorName: gateRequest.asker.sponsor,
    bareName: gateRequest.asker.name,
    harness: gateRequest.asker.harness,
    tone: gateRequest.asker.tone,
  },
  hears: { kind: "one", name: gateRequest.asker.name },
  opener: { kind: "tool", name: gateRequest.openedFrom },
  waitsOnReader: true,
  target: {
    ...gateRequest.target,
    space: requiredFixture(gateRequest.target.space, "gate space"),
    title: "Launch print materials",
  },
  action: sourceRequest.question,
  gate: `G-3 · Ask before: '${octoberPrintGate}'`,
  gateWording: octoberPrintGate,
  values: sourceRequest.approval.values,
  meanwhile: sourceRequest.meanwhile,
  recoveryHref: "/forgot-password",
  frequencyNote: "Asked at most once an hour",
  canApprove: true,
  canDecline: true,
  readOnly: false,
  approveVersion: 1,
  declineVersion: 1,
  resolution: null,
  decidedAt: null,
  time: "",
};

export function approvalStepUpReceipt(declined: boolean): ApprovalStepUpModel {
  return {
    ...sampleApprovalStepUp,
    status: "resolved",
    hears: null,
    waitsOnReader: false,
    resolvedByViewer: true,
    canApprove: false,
    canDecline: false,
    decidedAt: "2026-11-25T10:42:00.000Z",
    time: "10:42 AM",
    resolution: {
      decision: declined ? "decline_request" : "approve_request",
      outcome: declined ? "Hold for revised print quote" : "Approved",
      version: 1,
      bound: {},
      relay: null,
      not_me: null,
      channel: "on the step-up page, opened from Claude Code",
      channel_code: "step_up",
      channel_values: { tool: "Claude Code" },
      resolved_at: "2026-11-25T10:42:00.000Z",
      by: {
        id: world.me.person,
        name: stepUpActor.name,
      },
    },
  };
}

export const sampleAnsweredElsewhereApprovalStepUp: ApprovalStepUpModel = {
  ...sampleApprovalStepUp,
  status: "resolved",
  hears: null,
  waitsOnReader: false,
  resolvedByViewer: false,
  canApprove: false,
  canDecline: false,
  decidedAt: "2026-11-25T10:42:00.000Z",
  time: "November 25",
  resolution: {
    decision: "approve_request",
    outcome: "Approved",
    version: 1,
    bound: {},
    relay: null,
    not_me: null,
    channel: "in Lorebay",
    channel_code: "web",
    channel_values: {},
    resolved_at: "2026-11-25T10:42:00.000Z",
    by: {
      id: "person-miles",
      name: otherPerson.name,
    },
  },
};

export const sampleWithdrawnApprovalStepUp: ApprovalStepUpModel = {
  ...sampleApprovalStepUp,
  status: "withdrawn",
  hears: null,
  waitsOnReader: false,
  canApprove: false,
  canDecline: false,
  reason: "Tide withdrew this request after updating the print order.",
  resolution: null,
  decidedAt: "2026-11-25T10:42:00.000Z",
  time: "November 25",
};

export const sampleNoAmountApprovalStepUp: ApprovalStepUpModel = {
  ...sampleApprovalStepUp,
  token: "no-amount-approval-token",
  requestId: "01950000-0000-7000-8000-000000000040",
  action: "Publish the updated refund policy?",
  gate: `G-4 · Ask before: 'ask me before publishing external policies'`,
  gateWording: "ask me before publishing external policies",
  values: [
    { name: "Page", value: "Help center · Refunds" },
    { name: "Audience", value: "All customers" },
  ],
  meanwhile: "Keeping the current page live.",
};

export const sampleLongApprovalStepUp: ApprovalStepUpModel = {
  ...sampleApprovalStepUp,
  token: "long-approval-token",
  requestId: "01950000-0000-7000-8000-000000000041",
  asker: {
    kind: "agent",
    name: world.worstCase.agent.name,
    sponsorName: world.worstCase.long.name,
    bareName: world.worstCase.agent.name,
    harness: world.worstCase.agent.harness,
    tone: "tint-2",
  },
  target: {
    ...sampleApprovalStepUp.target,
    space: world.worstCase.spaceName,
    title: "October print invoice reconciliation",
  },
  action:
    "Approve the October print production invoice, rush courier dispatch, and regional warehouse intake fee?",
  values: [
    { name: "Amount", value: "$14,820.50" },
    {
      name: "Payee",
      value: "Tidewater Commercial Printing & Regional Logistics",
    },
    { name: "Period", value: "October 2026" },
    { name: "Cost center", value: "Onboarding & Field Operations" },
    { name: "Invoice reference", value: "INV-2026-10-004891-WEST" },
    { name: "Delivery window", value: "Friday before noon local time" },
    { name: "Receiving depot", value: "Northwestern Fulfillment Annex" },
    { name: "Payment terms", value: "Net 30 upon signed delivery receipt" },
    { name: "Purchase order", value: "PO-77412-R2" },
    { name: "Approver backup", value: world.worstCase.long.name },
    {
      name: "Notes",
      value:
        "Covers revised matte cover stock, extra proof sets for two launch cohorts, and palletized delivery.",
    },
  ],
};

export const sampleControlApprovalStepUp: ApprovalStepUpModel = {
  ...sampleApprovalStepUp,
  token: "control-approval-token",
  requestId: "01950000-0000-7000-8000-000000000038",
  requestKey: "R-38",
  action: "Make Ana a Viewer of Annual plans",
  gate: "",
  gateWording: undefined,
  meanwhile: null,
  serverActed: true,
  approvePreview: "role-preview-digest",
  preview: [
    "Ana switches from Contributor to Viewer in Annual plans.",
    "Lark stops its working task in Annual plans.",
  ],
  values: [
    { name: "Goals", value: "G-2 loses its agent." },
    {
      name: "Tasks",
      value:
        "T-38, which Lark started, is canceled. One planned task returns to Planned.",
    },
    { name: "Requests", value: "One request is withdrawn." },
  ],
};

export const sampleSpacelessControlApprovalStepUp: ApprovalStepUpModel = {
  ...sampleControlApprovalStepUp,
  token: "spaceless-control-approval-token",
  requestId: "01950000-0000-7000-8000-000000000039",
  requestKey: null,
  spaceId: undefined,
  action: "Disconnect Harbor from Rowanfield",
  preview: undefined,
  values: [
    {
      name: "Effects",
      value: "1 space, 2 goals released, 1 working task canceled.",
    },
    { name: "Agent", value: "Harbor" },
  ],
  target: {
    title: world.org.name,
  },
  navigation: {
    ...sampleApprovalStepUp.navigation,
    spaces: [],
  },
};
