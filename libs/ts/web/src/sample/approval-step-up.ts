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
  },
  action: sourceRequest.question,
  gate: `G-3 · Ask before: '${octoberPrintGate}'`,
  values: sourceRequest.approval.values,
  meanwhile: sourceRequest.meanwhile,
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

export const sampleControlApprovalStepUp: ApprovalStepUpModel = {
  ...sampleApprovalStepUp,
  token: "control-approval-token",
  requestId: "01950000-0000-7000-8000-000000000038",
  requestKey: "R-38",
  action: "Make Ana a Viewer of Annual plans",
  gate: "",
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
