import { agent, person, world } from "../../story-data/world";
import type { ActorIdentity } from "../../shared/actor-mark";
import type {
  CheckEvidence,
  CheckEvidenceAccessReport,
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

const evidence = [
  {
    goalId: "ops-G-1",
    checkId: "C-1",
    state: "verified",
    name: "partner-list.pdf",
    kind: "file",
    version: "v2",
  },
  {
    goalId: "ops-G-1",
    checkId: "C-2",
    state: "reported",
    name: "Crew launch preview folder",
    kind: "link",
  },
  {
    goalId: "ops-G-1",
    checkId: "C-3",
    state: "verified",
    name: "send-log.csv",
    kind: "file",
    version: "v1",
    showVerified: false,
  },
  { goalId: "ops-G-1", checkId: "C-4", state: "missing" },
  {
    goalId: "ops-G-2",
    checkId: "C-1",
    state: "newer",
    name: "weekly-report.pdf",
    kind: "file",
    verifiedVersion: "v2",
    newerVersion: "v3",
  },
  {
    goalId: "ops-G-2",
    checkId: "C-2",
    state: "verified",
    name: "queue-export.csv",
    kind: "file",
    version: "v1",
  },
  {
    goalId: "ops-G-2",
    checkId: "C-3",
    state: "verified",
    name: "sampled-replies.pdf",
    kind: "file",
    version: "v1",
  },
  {
    goalId: "ops-G-3",
    checkId: "C-1",
    state: "copy",
    name: "Job post",
    kind: "link",
    copiedAsOf: "Nov 3",
  },
  {
    goalId: "ops-G-3",
    checkId: "C-2",
    state: "unknown",
    name: "Hiring scorecard",
    kind: "link",
  },
  {
    goalId: "ops-G-3",
    checkId: "C-3",
    state: "newer",
    name: "interview-notes.md",
    kind: "file",
    verifiedVersion: "v1",
    newerVersion: "v2",
  },
  {
    goalId: "ops-G-3",
    checkId: "C-4",
    state: "verified",
    name: "interview-notes.md",
    kind: "file",
    version: "v2",
  },
] satisfies readonly CheckEvidence[];

const accessReports = [
  {
    goalId: "ops-G-1",
    checkId: "C-2",
    reporter: { name: person("Miles Carter")?.name ?? "Miles Carter" },
    ask: { name: person("Elena Ortiz")?.name ?? "Elena Ortiz" },
  },
] satisfies readonly CheckEvidenceAccessReport[];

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

const worstGoalId = "vendor-reconciliation";

export const storyEvidenceForChecksWorstCase = {
  spaceId: "ops",
  seeAll: { href: "/spaces/ops/files#evidence" },
  goals: [
    {
      id: worstGoalId,
      spaceId: "ops",
      name: "Reconcile every vendor invoice from the October and November batches before the year closes",
      deadline: "2026-12-31",
      checks: [
        {
          id: "C-12",
          key: "C-12",
          state: "says",
          actor: actor("Reconciliation helper for EMEA"),
          text: "Every vendor invoice from the October and November batches is matched to a payment, a credit note or a written reason, and each reason names who approved it",
        },
        {
          id: "C-3",
          key: "C-3",
          state: "failed",
          actor: actor("Dana Brooks"),
          text: "請求書の確認",
        },
        {
          id: "C-1",
          key: "C-1",
          state: "passed",
          actor: actor("Priya Nair"),
          text: "Überweisung an Müller GmbH bestätigt",
        },
      ],
    },
  ],
  evidence: [
    {
      goalId: worstGoalId,
      checkId: "C-12",
      state: "newer",
      kind: "file",
      name: "Überweisung an Müller GmbH, Kontoauszug November 2026, alle Konten.pdf",
      verifiedVersion: "v12",
      newerVersion: "v13",
    },
    {
      goalId: worstGoalId,
      checkId: "C-3",
      state: "inaccessible",
      kind: "link",
      name: "Bank portal",
    },
  ],
} satisfies Pick<
  EvidenceForChecksProps,
  "goals" | "evidence" | "spaceId" | "seeAll"
>;
