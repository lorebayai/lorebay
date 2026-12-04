import {
  checkEvidence as evidence,
  checkAccessReports as accessReports,
  reconciliationEvidence,
} from "../../story-data/access-examples";
import { agent, person, world } from "../../story-data/world";
import type { ActorIdentity } from "../../shared/actor-mark";
import type {
  EvidenceForChecksProps,
  EvidenceGoal,
} from "./evidence-for-checks";

const tones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;

function actor(name: string): ActorIdentity {
  const member = person(name);
  if (member) {
    return {
      kind: "person",
      name: member.name,
      initials: member.name[0],
    };
  }
  const worker = agent(name);
  return { kind: "agent", name, tone: worker && tones[worker.tint] };
}

const goals: readonly EvidenceGoal[] = world.goals.map((goal) => {
  const [month, day = ""] = goal.due.split(" ");
  return {
    id: `${goal.space}-${goal.key}`,
    name: goal.name,
    spaceId: goal.space,
    deadline: `2026-${month === "Nov" ? "11" : "12"}-${day.padStart(2, "0")}`,
    checks: goal.checks.map((check) => ({
      id: check.key,
      key: check.key,
      text: check.text,
      state: check.state,
      actor: check.by ? actor(check.by) : undefined,
    })),
  };
});

export const storyEvidenceForChecksInput = {
  goals,
  evidence,
  accessReports,
  seeAll: { href: "/spaces/research/files#evidence" },
} satisfies Pick<
  EvidenceForChecksProps,
  "goals" | "evidence" | "accessReports" | "seeAll"
>;

export const storyEvidenceForChecksInOps = {
  ...storyEvidenceForChecksInput,
  spaceId: "research",
};

export const storyEvidenceForChecksCovered = {
  goals: goals
    .filter(({ spaceId }) => spaceId === "research")
    .map((goal) => ({
      ...goal,
      checks: goal.checks.filter((check) =>
        evidence.some(
          (record) =>
            record.goalId === goal.id &&
            record.checkId === check.id &&
            record.state === "verified",
        ),
      ),
    })),
};

const {
  goal: worstGoal,
  deadline,
  checks,
  statement,
  bank,
} = reconciliationEvidence;

export const storyEvidenceForChecksWorstCase = {
  spaceId: worstGoal.spaceId,
  seeAll: { href: `/spaces/${worstGoal.spaceId}/files#evidence` },
  goals: [
    {
      id: worstGoal.id,
      spaceId: worstGoal.spaceId,
      name: worstGoal.title,
      deadline,
      checks: checks.map(({ id, by, ...check }) => ({
        ...check,
        id,
        key: id,
        actor: actor(by),
      })),
    },
  ],
  evidence: [
    {
      goalId: worstGoal.id,
      checkId: "C-12",
      state: "newer",
      kind: "file",
      name: statement.title,
      verifiedVersion: statement.verifiedVersion,
      newerVersion: statement.newerVersion,
    },
    {
      goalId: worstGoal.id,
      checkId: "C-3",
      state: "inaccessible",
      kind: "link",
      name: bank.title,
    },
  ],
} satisfies Pick<
  EvidenceForChecksProps,
  "goals" | "evidence" | "spaceId" | "seeAll"
>;
