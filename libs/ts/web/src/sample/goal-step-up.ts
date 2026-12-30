import { stepUpRecords } from "./people-step-up";
import { sampleRuleStepUp } from "./rule-step-up";
import { requiredFixture } from "./required-fixture";
import { world } from "@lorebay/ui/story-data";
import type { GoalStepUpModel } from "../views/spaces/requests/step-up/rule-step-up-model";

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
