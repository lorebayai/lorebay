import { routePath } from "../routes";
import { agent, world } from "@lorebay/ui/story-data";
import { datedReadingWords } from "@lorebay/ui/target-readings";
import { formats } from "@lorebay/ui/format";
import { englishTranslator } from "./translator";
import type { SavedGoalTerms } from "./goal-findings";
import {
  type GoalCheck,
  type GoalTab,
  type StandingOutcome,
  type StandingPeriod,
} from "../views/spaces/goals/goal-page/goal-model";
import type { GoalGate } from "../views/spaces/goals/goals-list/goals-list-model";
import { gateWords } from "../views/spaces/goals/new-goal/goal-setup-view";
import type { GoalPageViewProps } from "../views/spaces/goals/goal-page/goal-page-view";
import type { GoalDraft } from "../views/spaces/goals/new-goal/new-goal-view";
import type { Request } from "../views/spaces/requests/request";
import { byline, octoberPrintGate, requests } from "./inbox";
import { launchProposal, proposalWords } from "./goal-proposals";
import { crewPlanProposal } from "./review-evidence";

export const standingPeriodWords: Record<StandingOutcome, string> = {
  held: "Held",
  failed: "Failed",
  "update-missing": "Update missing",
};

export const goalNow = Date.parse("2026-11-25T12:00:00Z");
export const goalHome = routePath("goals", {
  namespace: "rowanfield",
  space: "crew",
});
export const goalHref = goalHome + "/G-1";

function requestById(id: string): Request {
  const request = requests.find((item) => item.id === id);
  if (!request) throw new Error(`Missing sample request ${id}`);
  return request;
}

export const question = requestById("R-32");
const approval = requestById("R-33");
const knowledge = requestById("R-34");
const proposal: Request = {
  ...knowledge,
  changes: undefined,
  goalAction: "proposal",
  review: crewPlanProposal,
};
const result = requestById("R-35");
export const blocked: Request = {
  ...question,
  id: "R-39",
  kind: "Question",
  goalAction: "provide",
  options: undefined,
  blocking: true,
  age: "1 d",
  minutes: 1440,
  target: approval.target,
};
export const proposedChange: Request = {
  ...approval,
  id: "R-40",
  kind: "Goal decision",
  asker: "Harbor",
  question: "Move the Crew launch deadline to Dec 12?",
  amount: undefined,
  payee: undefined,
  approvalPeriod: undefined,
  age: "2 h",
  minutes: 120,
};

export function sampleQueue(state: string): Request[] {
  if (state === "two") return [question, approval];
  if (state === "three") return [question, approval, knowledge];
  if (state === "blocked") return [blocked];
  if (["question", "split", "own-answer", "answer-receipt"].includes(state))
    return [question];
  if (state === "knowledge") return [knowledge];
  if (state === "proposal-dialog") return [proposal];
  if (state === "result") return [result];
  if (state.startsWith("change") && state !== "change-stale")
    return [proposedChange];
  return ["default", "decline-payment"].includes(state) ? [approval] : [];
}

const ready = [
  "ready",
  "viewer-ready",
  "member-ready",
  "deferred",
  "confirm-sheet",
  "confirm-focused",
  "not-yet",
  "standing",
  "standing-details",
];
const review = ["review", "review-sheet", "review-focused"];
const closed = ["achieved", "achieved-owner", "dropped"];
const unassigned = ["new", "new-several", "new-none", "new-viewer", "empty"];
const readOnly = [
  "viewer",
  "viewer-ready",
  "new-viewer",
  "read-only",
  "offline",
];
const nonowner = [
  ...readOnly,
  "member",
  "member-ready",
  "proposed-other",
  "check-judgment-evidence",
];

export function checkFindingAccess(check: GoalCheck, reader: string) {
  if (!check.canCheck) return "none";
  return check.decider && check.decider !== reader ? "evidence" : "decide";
}
const longTitle =
  "Crew launch for InternationalCustomerImplementationAndPartnerReadiness · Έλεγχος εκδόσεων";
const longOutcome =
  " Review regional pricing, customer email, sales guidance and help articles. Recheck each requirement with its dated evidence before sharing the final launch materials.";
const spendReportFixtures = {
  "G-1": [
    { name: "Harbor", amount: 188 },
    { name: "Tide", amount: 47 },
  ],
  "G-4": [{ name: "Quill", amount: 96 }],
  "G-6": [{ name: "Scout", amount: 310 }],
  budget: [
    { name: "Harbor", amount: 297 },
    { name: "Tide", amount: 74 },
  ],
  "zero-budget": [{ name: "Harbor", amount: 0 }],
};

const goalOutcome =
  "Launch the Crew with a plan sheet, FAQ and emails that help buyers choose the right plan.";

export function goalSample(state: string) {
  const key = ["missing", "risk"].includes(state)
    ? "G-6"
    : state === "target" || state.startsWith("check-target")
      ? "G-4"
      : state === "achieved"
        ? "G-3"
        : "G-1";
  const record = world.goals.find((item) => item.key === key);
  if (!record) throw new Error(`Missing sample goal ${key}`);
  const source = agent(record.agent);
  const reader = nonowner.includes(state) ? "Priya Nair" : record.owner;
  const hasAgent = !unassigned.includes(state) && !state.startsWith("proposed");
  const canConfirm =
    !nonowner.includes(state) &&
    !closed.includes(state) &&
    !state.startsWith("standing") &&
    !state.startsWith("proposed");
  const canCheck =
    !readOnly.includes(state) &&
    !closed.includes(state) &&
    !state.startsWith("proposed");
  const isReady = ready.includes(state) || state === "achieved-owner";
  const isReview = review.includes(state);
  const href = routePath("goal", {
    namespace: "rowanfield",
    space: record.space,
    key: record.key,
  });
  const long = state.startsWith("worst") || state === "zero-budget";
  const title = long ? longTitle : record.name;
  const outcome =
    key === "G-6"
      ? "Match vendor invoices, approve the payment batch and send payments."
      : key === "G-4"
        ? "Publish the Crew pricing page with accurate plan rules and a fast load time."
        : key === "G-3"
          ? "Interview nine dispatch teams and share what we learned with the launch team."
          : long
            ? (goalOutcome + longOutcome.repeat(4)).slice(0, 400)
            : goalOutcome;
  const checks: GoalCheck[] = record.checks.map((item, index) => {
    const current = isReady
      ? "passed"
      : isReview && index !== 1
        ? "passed"
        : !hasAgent
          ? "unchecked"
          : state === "cleared" && index === 1
            ? "cleared"
            : state === "multiple-failures" && index === 1
              ? "failed"
              : [
                    "blocked",
                    "miles",
                    "on-track",
                    "first-update",
                    "reported",
                  ].includes(state) && index === 0
                ? "passed"
                : item.state;
    const who =
      current === "unchecked" || current === "cleared"
        ? undefined
        : (isReady || isReview) && current === "passed" && index < 2
          ? "Priya Nair"
          : "by" in item && item.by
            ? item.by
            : current === "passed"
              ? record.owner
              : undefined;
    const judgment = "judgment" in item ? item.judgment : undefined;
    const decider = judgment?.decider;
    const summary =
      current === "says"
        ? "says it passes"
        : current === "passed" || current === "failed"
          ? "when" in item && item.when
            ? item.when
            : "Nov 24"
          : current === "cleared"
            ? "Check again"
            : decider
              ? decider === reader
                ? "You decide"
                : `${decider.split(" ")[0] ?? decider} decides`
              : "Not checked yet";
    const finding =
      current === "failed" && index === 0
        ? "Priya Nair: “The user limit and phone support differ from the sheet.”"
        : current === "cleared"
          ? "Passed Nov 10 on version 1."
          : who
            ? `${who} ${current === "says" ? "says it passes" : "checked this"}`
            : summary;
    const target =
      "target" in item && item.target
        ? {
            ...item.target,
            name: item.text,
            lines: [...item.target.readings]
              .reverse()
              .map((reading) =>
                datedReadingWords(englishTranslator, formats("en"), reading),
              ),
          }
        : undefined;
    return {
      id: item.key,
      number: item.key,
      title:
        state === "check-refused" && index === 1
          ? item.text + " against the revised launch checklist"
          : item.text,
      wordingVersion: state === "check-refused" && index === 1 ? "2" : "1",
      state: current === "says" ? "claimed" : current,
      observedOn:
        (isReady || isReview) && current === "passed"
          ? index === 1
            ? "Nov 25"
            : "Nov 24"
          : "when" in item
            ? item.when
            : undefined,
      finding,
      by: who
        ? agent(who)
          ? { ...byline(who), forName: undefined }
          : { kind: "text", text: who }
        : undefined,
      badge: who ? { name: who, tint: agent(who)?.tint ?? 1 } : undefined,
      summary,
      proof: {
        href: `${href}#${item.key.toLowerCase()}-proof`,
        label: item.proof,
      },
      history:
        index === 0 && hasAgent
          ? ["Nov 13 · Harbor linked the first draft for review."]
          : undefined,
      target,
      canCheck,
      decider,
      mayDecide: decider === reader,
      evidence: judgment?.evidence.map(
        ({ by, ready, when }) =>
          `Evidence · ${ready ? "Pass" : "Fail"} · ${by} · ${when}`,
      ),
    } satisfies GoalCheck;
  });
  if (long) {
    const titles = [
      "Review the Fleet mail and regional distribution agreement without breaking existing partner terms",
      "Οι όροι και τα υλικά κυκλοφορίας συμφωνούν σε όλες τις περιοχές",
      "Eligibility rules match international implementation",
      "Market launch assets reviewed",
      "Translation and release notes checked",
      "Confirm support terms and launch ownership",
      "Customer pricing approved",
      "Verify every partner disclaimer",
      "Review implementation and migration notes",
    ];
    checks.push(
      ...titles.map((title, index) => ({
        title,
        id: `C-${String(index + 4)}`,
        number: `C-${String(index + 4)}`,
        state: "unchecked" as const,
        finding: "",
        defaultFinding: "not_checked_yet" as const,
        summary: "",
        defaultSummary: true as const,
        canCheck,
      })),
    );
  }
  const spend =
    state === "empty"
      ? undefined
      : state === "zero-budget"
        ? { used: 0, limit: 0 }
        : state.startsWith("worst")
          ? { used: 235, limit: 1_000_000 }
          : record.budget && {
              used: state === "budget" ? 371 : record.budget.used,
              limit: record.budget.cap,
            };
  const spendReports = !hasAgent
    ? []
    : state === "budget" || state === "zero-budget"
      ? spendReportFixtures[state]
      : key === "G-3"
        ? []
        : spendReportFixtures[key];
  const dueDate =
    key === "G-6" ? "2026-12-05" : key === "G-3" ? "2026-11-19" : "2026-12-10";
  const firstTab: GoalTab = ["updates", "work", "details"].includes(state)
    ? (state as GoalTab)
    : state.startsWith("proposed") ||
        state === "worst-budget" ||
        state === "zero-budget" ||
        state === "standing-details"
      ? "details"
      : state === "worst-work"
        ? "work"
        : "checks";
  return {
    key,
    title,
    outcome,
    space: record.space,
    spaceName: undefined as string | undefined,
    owner: record.owner,
    reader,
    readerId: nonowner.includes(state) ? "priya" : record.ownerId,
    agent: record.agent,
    agentId: record.agentId,
    source,
    hasAgent,
    canConfirm,
    canCheck,
    isReady,
    isReview,
    closed: closed.includes(state),
    checks,
    spend,
    spendReports,
    due: { date: dueDate, started: "2026-11-07" },
    href,
    firstTab,
    viewOnly: readOnly.includes(state),
    constraints:
      state.startsWith("proposed") && launchProposal.constraints
        ? proposalWords(launchProposal.constraints)
        : "",
    cadence: "Weekly",
    editorTerms: undefined as SavedGoalTerms | undefined,
    period: undefined as string | undefined,
    gate: (key === "G-1" ? octoberPrintGate : undefined) as
      GoalGate | undefined,
  };
}

export function sampleStatus(
  state: string,
  sample: ReturnType<typeof goalSample>,
): Pick<GoalPageViewProps["status"], "word" | "reason" | "tone"> {
  if (state === "achieved-owner")
    return { word: "Achieved", reason: "Elena confirmed Nov 25.", tone: "on" };
  if (state === "achieved")
    return { word: "Achieved", reason: "Miles confirmed Nov 19.", tone: "on" };
  if (state === "dropped")
    return {
      word: "Dropped",
      reason: "“The launch moved to next quarter.” · Elena, Nov 25",
    };
  if (state.startsWith("proposed"))
    return {
      word: "Proposed",
      reason:
        state === "proposed"
          ? "By Harbor for you, 2 h ago."
          : "By Harbor for Elena Ortiz, 2 h ago.",
    };
  if (unassigned.includes(state))
    return { word: "New", reason: "No agent yet" };
  if (state === "first-update")
    return { word: "New", reason: "First update due Nov 27." };
  if (state.startsWith("standing"))
    return { word: "On track", reason: "Update due Nov 27", tone: "on" };
  if (sample.isReady)
    return {
      word: "Ready",
      reason: `All ${String(sample.checks.length)} checks pass`,
      tone: "on",
    };
  if (sample.isReview || state === "reported")
    return {
      word: `${sample.agent} reports done`,
      reason: `${String(sample.checks.filter(({ state }) => state === "passed").length)} of ${String(sample.checks.length)} checked.`,
    };
  if (state === "budget")
    return {
      word: "Off track",
      reason: "Spend is 106% of budget.",
      tone: "off",
    };
  if (state === "multiple-failures")
    return {
      word: "Off track",
      reason: "2 checks failed, the last Nov 22",
      tone: "off",
    };
  if (state === "missing")
    return {
      word: "Update missing",
      reason: "Due Nov 20 from Scout.",
      tone: "risk",
    };
  if (state === "risk")
    return {
      word: "At risk",
      reason: "78% of budget spent, 60% of time gone.",
      tone: "risk",
    };
  if (state === "miles" || state === "blocked")
    return {
      word: "Blocked",
      reason:
        state === "miles" ? "Waiting on Miles, 1 d." : "Waiting on you, 1 d.",
      tone: "off",
    };
  if (state === "on-track" || state === "target")
    return {
      word: "On track",
      reason: `${sample.agent} says so, Nov 20`,
      tone: "on",
    };
  return { word: "Off track", reason: "A check failed Nov 20", tone: "off" };
}

export function sampleUpdates(
  sample: ReturnType<typeof goalSample>,
): GoalPageViewProps["updates"] {
  if (!sample.hasAgent) return { updates: [] };
  const by = sample.agent;
  return {
    byline: [byline(by)],
    current: sample.closed
      ? undefined
      : {
          title:
            sample.key === "G-6"
              ? "Matching November invoices"
              : "Checking the plan limits against the shipped sheet",
          age: "1 d",
        },
    next: sample.closed ? undefined : "2026-12-01",
    updates:
      sample.key === "G-6"
        ? [
            {
              date: "2026-11-13",
              title: "October invoices matched",
              text: "November’s batch is next. Dana checked the match report.",
              health: { label: "At risk", tone: "warning" },
              reportedHealth: "Scout said on track",
            },
          ]
        : [
            {
              date: "2026-11-24",
              title: "Launch FAQ and emails drafted",
              text: "The Starter and Fleet emails are ready for review. The plan limits still need a second check.",
              health: { label: "Off track", tone: "danger" },
              reportedHealth: `${by} said on track`,
            },
            {
              date: "2026-11-19",
              title: "Eight launch assets checked",
              text: "The checklist is linked for independent review.",
              health: { label: "On track", tone: "positive" },
            },
            {
              date: "2026-11-13",
              title: "First draft ready",
              text: "The launch checklist and the FAQ are in the Crew space.",
              health: { label: "On track", tone: "positive" },
            },
          ],
  };
}

export function sampleWork(
  sample: ReturnType<typeof goalSample>,
  state: string,
): GoalPageViewProps["work"] {
  if (!sample.hasAgent) return { lanes: [] };
  const goalTitle = world.goals.find(({ key }) => key === sample.key)?.name;
  const tasks = world.tasks.filter(
    (task) => "goal" in task && task.goal === goalTitle,
  );
  const extra =
    state === "worst-work"
      ? ["Quill", "Tide", "Scout", "Lark", "Relay", "Ledger", "Atlas", "Echo"]
      : [];
  const names = [
    ...new Set([sample.agent, ...tasks.map(({ agent }) => agent), ...extra]),
  ];
  return {
    lanes: names.map((name) => ({
      id: name,
      byline: [
        agent(name)
          ? byline(name)
          : { kind: "agent", name, harness: { harness: "Codex CLI" } },
      ],
      liveHref:
        name === sample.agent && !sample.closed
          ? sample.href + "/live"
          : undefined,
      tasks: tasks
        .filter((task) => task.agent === name)
        .map(({ key, title, now }) => ({
          title,
          line: `${now} · ${key}`,
          href: routePath("task", {
            namespace: "rowanfield",
            space: sample.space,
            key: key,
          }),
        })),
    })),
    finished:
      sample.key === "G-1"
        ? [
            {
              title: "Draft the launch checklist",
              line: "Finished Nov 13",
              href: sample.href + "#launch-checklist",
            },
          ]
        : undefined,
    results:
      sample.key === "G-1"
        ? [
            {
              title: "Crew FAQ and emails",
              line: "Draft 2 · ready for review",
              href:
                routePath("task", {
                  namespace: "rowanfield",
                  space: "crew",
                  key: "T-19",
                }) + "#result",
            },
          ]
        : sample.closed
          ? [
              {
                title: "Customer interview summary",
                line: "Accepted Nov 19",
                href: sample.href + "#interview-summary",
              },
            ]
          : undefined,
  };
}

const standingPeriods: readonly StandingPeriod[] = [
  {
    name: "Week 1",
    date: "2026-10-04",
    outcome: "held",
  },
  {
    name: "Week 2",
    date: "2026-10-11",
    outcome: "held",
  },
  {
    name: "Week 3",
    date: "2026-10-18",
    outcome: "held",
  },
  {
    name: "Week 4",
    date: "2026-10-25",
    outcome: "held",
  },
  {
    name: "Week 5",
    date: "2026-11-01",
    outcome: "held",
  },
  {
    name: "Week 6",
    date: "2026-11-08",
    outcome: "held",
  },
  {
    name: "Week 7",
    date: "2026-11-15",
    outcome: "held",
  },
  {
    name: "Week 8",
    date: "2026-11-22",
    outcome: "failed",
  },
];

export function sampleDetails(
  sample: ReturnType<typeof goalSample>,
  state: string,
  offer?: string,
): GoalPageViewProps["details"] {
  const standing = state.startsWith("standing");
  const inferred = state.startsWith("proposed");
  const { spend, spendReports: reports, due, agent: name } = sample;
  const paceDays = [
    "2026-11-03",
    "2026-11-08",
    "2026-11-15",
    "2026-11-22",
    "2026-11-25",
  ];
  return {
    outcome: sample.outcome,
    showHeading: !inferred,
    terms: [
      { id: "owner" as const, label: "Owner", value: sample.owner },
      { id: "key" as const, label: "Key", value: sample.key },
      ...(inferred || sample.closed
        ? [
            {
              id: "done_when" as const,
              label: "Done when",
              value: sample.checks.map(({ title }) => title).join("; "),
              inferred,
            },
          ]
        : []),
      ...(!sample.closed && !standing
        ? [
            {
              id: "due" as const,
              label: "Due",
              value: formats("en", "UTC").monthDay(due.date),
              inferred,
              narrow: !inferred,
            },
          ]
        : []),
      {
        id: "check_in" as const,
        label: "Check-in",
        value: standing ? "Every week · standing goal" : "Weekly",
      },
      ...(sample.gate
        ? [
            {
              id: "ask_before" as const,
              label: "Ask before",
              value: gateWords(englishTranslator, sample.gate),
            },
          ]
        : []),
      ...(offer
        ? [
            {
              id: "ownership_offer" as const,
              label: "Ownership offer",
              value: `Waiting for ${offer} to accept.`,
            },
          ]
        : []),
    ],
    history: inferred
      ? [
          {
            title: "Harbor proposed version 1",
            detail: `2 h ago · waiting on ${sample.owner}`,
          },
        ]
      : [
          {
            title: "Version 2 · Terms updated",
            detail: `Nov 13 · ${sample.owner}`,
          },
          { title: "Goal set", detail: `Nov 3 · ${sample.owner}` },
        ],
    periods: standing ? standingPeriods : undefined,
    spend: spend && {
      used: reports.length ? spend.used : undefined,
      budget: spend.limit,
      asOf: "2026-11-25",
      started: "2026-11-03",
      due: standing ? undefined : due.date,
      burnRate: standing ? "Spend 90% of this week's pace" : undefined,
      agent: name,
      samples: !reports.length
        ? []
        : paceDays.map((id, index) => ({
            id,
            label: formats("en", "UTC").monthDay(id),
            value: Math.round(
              spend.used * ([0, 0.16, 0.48, 0.87, 1][index] ?? 0),
            ),
          })),
      budgetUnitReportCount: reports.length,
      reports: reports.map(({ name, amount }) => ({
        agent: {
          name,
          harness: agent(name)?.harness,
          vendor: agent(name)?.vendor,
        },
        report: { kind: "reported", amount, age: "1 h", basis: "estimated" },
        days: Array.from({ length: 7 }, (_, index) => {
          const day = index + 19;
          const label = `Nov ${String(day)}`;
          return {
            id: label,
            label,
            tick: label,
            value:
              day === 22
                ? Math.round(amount * 0.39)
                : day === 25
                  ? Math.round(amount * 0.13)
                  : 0,
          };
        }),
        showInfo: false,
      })),
    },
  };
}

export function launchAssetGoalDraft(): GoalDraft {
  return {
    title: "Verify launch assets",
    outcome: "All launch assets are ready for release.",
    due: "2026-11-25",
    checks: [{ wording: "All assets have a review", proof: "" }],
    constraints: "",
    cadence: "Weekly",
    budget: null,
  };
}
