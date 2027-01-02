import { englishTranslator } from "./translator";
import { goalOutcome } from "../views/spaces/requests/goal-outcome";
import type { GoalListRequest } from "../views/spaces/goals/goals-list/goals-list-model";
import type { InboxUpdate } from "../api/notifications";
import type {
  InboxDecisionBinding,
  InboxRequestSubject,
} from "../views/catch-up/notifications/inbox/inbox-model";
import { routePath } from "../routes";
import type { PeopleRequest } from "../views/spaces/requests/waiting-on-people/waiting-on-people-view";
import {
  type Activity,
  listUpdateActivity,
  requestActivity,
} from "../views/catch-up/notifications/inbox/activity";
import type { ActivityKind } from "@lorebay/ui/kind-mark";
import { agent, world } from "@lorebay/ui/story-data";
import { formats } from "@lorebay/ui/format";
import { knowledgeLinks } from "../views/spaces/knowledge/library/model";
import {
  spaceOnlyTarget,
  type Outcome,
  type Request,
  type ResultEvidence,
  type Settled,
} from "../views/spaces/requests/request";
import {
  settledWords,
  type OwnAgentApproval,
} from "../views/spaces/requests/own-agent-approval/model";
import { knowledgeSample } from "./knowledge";
import { quotedWords } from "./goal-words";

function required<T>(value: T | undefined, label: string): T {
  if (value === undefined)
    throw new Error(`Missing Inbox story fixture: ${label}`);
  return value;
}

type Option = NonNullable<Request["options"]>[number];

const faqResult = {
  preview: {
    kind: "md",
    head: "Crew FAQ",
    lines: ["Up to 25 users", "Phone support is Fleet-only"],
  },
  checks: { passed: 1, claimed: 1, total: 3 },
} satisfies ResultEvidence;

export const spaceNames: Record<string, string> = {
  ...Object.fromEntries(world.spaces.map(({ id, name }) => [id, name])),
  "field-operations": "Field Operations and Customer Enablement",
};
export const spaceHref = (id: string) =>
  routePath("space", { namespace: world.org.slug, space: id });

function task(key: string) {
  const row = required(
    world.tasks.find((entry) => entry.key === key),
    "Rowanfield record",
  );
  return {
    spaceId: row.space,
    section: "tasks" as const,
    objectKey: row.key,
    objectId: row.id,
    title: row.title,
    href: routePath("task", {
      namespace: world.org.slug,
      space: row.space,
      key: row.key,
    }),
  };
}

export function byline(name: string, display = name) {
  const actor = agent(name);
  if (!actor) throw new Error(`Unknown Rowanfield agent: ${name}`);
  return {
    kind: "agent" as const,
    name: display,
    forName: actor.sponsor,
    harness: { harness: actor.harness },
  };
}

function options(labels: readonly string[], recommended?: string): Option[] {
  return labels
    .map((label, index) => ({
      id: String(index + 1),
      label,
      recommended: label === recommended,
    }))
    .sort((a, b) => Number(b.recommended) - Number(a.recommended));
}

const goal = required(
  world.goals.find(({ key }) => key === "G-1"),
  "Rowanfield record",
);
const interview = required(
  world.goals.find(({ key }) => key === "G-3"),
  "Rowanfield record",
);
const launch = required(
  world.requests.find(({ id }) => id === "r14"),
  "Rowanfield record",
);
export const octoberPrintGate = "Ask the owner before paying a vendor.";

const payment = required(
  world.requests.find(({ id }) => id === "r1"),
  "Rowanfield record",
);

export function goalTarget(item: typeof goal) {
  return {
    spaceId: item.space,
    section: "goals" as const,
    objectKey: item.key,
    objectId: item.id,
    title: item.name,
    href: routePath("goal", {
      namespace: world.org.slug,
      space: item.space,
      key: item.key,
    }),
  };
}

export const requests = [
  {
    id: "R-31",
    recordId: "request-demo-crew-rule-support",
    askerId: "quill",
    assignedToId: "elena",
    kind: "Question",
    asker: "Quill",
    age: "25 min",
    minutes: 25,
    target: task("T-89"),
    blocking: true,
    due: 30,
    question: "Can I use the Crew Rule as written in the launch FAQ?",
    meanwhile: "Editing the rest of the FAQ.",
    options: options(
      ["Use the Rule as written", "Add a support example"],
      "Use the Rule as written",
    ),
  },
  {
    id: "R-32",
    recordId: "request-demo-launch-send-date",
    askerId: "harbor",
    assignedToId: "elena",
    kind: "Question",
    asker: launch.agent,
    age: launch.age,
    minutes: 840,
    target: task("T-22"),
    blocking: true,
    due: 180,
    question: launch.q,
    meanwhile: "Drafting the Fleet email.",
    options: options(launch.options, "Dec 12"),
  },
  {
    id: "R-33",
    recordId: "request-demo-print-order",
    askerId: "tide",
    assignedToId: "elena",
    kind: "Approval",
    asker: "Tide",
    age: "2 h",
    minutes: 120,
    target: goalTarget(goal),
    question: payment.q,
    approval: {
      values: [
        { name: "Payee", value: "Tidewater Print" },
        { name: "Amount", value: "$1,240.00" },
        { name: "Period", value: "October" },
      ],
      gateWording: "ask me over $1,000",
    },
    due: 240,
    meanwhile: "Holding the print order.",
  },
  {
    id: "R-34",
    askerId: "quill",
    assignedToId: "elena",
    kind: "Review",
    asker: "Quill",
    age: "3 h",
    minutes: 180,
    target: {
      spaceId: "crew",
      section: "knowledge",
      title: "Crew plan limits",
      href: `${spaceHref("crew")}/knowledge/crew-plan-limits`,
    },
    due: 300,
    question: "Review three changes to Crew plan limits.",
    knowledgeEntries: knowledgeLinks(
      knowledgeSample("default").root,
      `${spaceHref("crew")}/knowledge`,
    ).markdown,
    changes: [
      {
        id: "crew-users",
        title: "Users per crew",
        before: "Crew includes up to 20 users.",
        after: "Crew includes up to 25 users.",
      },
      {
        id: "phone-support",
        title: "Phone support",
        before: "Phone support is included with Crew and Fleet.",
        after:
          "[Phone support](entry:phone-support-hours) is included with Fleet.",
      },
      {
        id: "plan-name",
        title: "Plan name in the FAQ",
        before: "The Squad plan is billed monthly.",
        after: "The Crew plan is billed monthly.",
      },
    ],
  },
  {
    id: "R-35",
    recordId: "request-demo-faq-review",
    askerId: "harbor",
    assignedToId: "elena",
    kind: "Review",
    submittedVersion: 2,
    asker: "Harbor",
    age: "1 d",
    minutes: 1440,
    target: task("T-19"),
    due: 1440,
    question:
      "Check answers 4 and 9 against the plan sheet before support uses them.",
    meanwhile: "Checking the links in the email drafts.",
    result: {
      name: "Crew FAQ and emails",
      ...faqResult,
    },
  },
  {
    id: "R-36",
    recordId: "request-demo-interview-topic",
    askerId: "scout",
    assignedToId: "miles",
    kind: "Question",
    asker: "Scout",
    age: "2 d",
    minutes: 2880,
    target: goalTarget(interview),
    question: "Which topic should lead the next round of customer interviews?",
    meanwhile: "Sending the calendar holds.",
    options: options(["Dispatch handoffs", "Schedule changes"]),
  },
] as const satisfies readonly Request[];

export const relayedRequest: Request = {
  id: "R-29",
  recordId: "request-demo-launch-help-center",
  kind: "Question",
  asker: "Harbor",
  age: "3 h",
  minutes: 180,
  target: task("T-22"),
  question: "Should the launch email include the Crew FAQ?",
  options: options(["Include the FAQ", "Send the email without the FAQ"]),
};

export type Resolved = {
  request: Request;
  verb: string;
  answer: string;
  channel: string;
  minutes: number;
  updateId?: string;
  relayedBy?: string;
  reply?: string;
  effect?: string;
  noActor?: boolean;
};

export const resolvedToday: readonly Resolved[] = [
  {
    request: relayedRequest,
    verb: "Answered",
    answer: "Include the FAQ",
    channel: "Relayed by Lark",
    updateId: relayedRequest.id,
    relayedBy: "Lark",
    reply: "yes, include it",
    minutes: 190,
  },
  {
    request: {
      id: "R-27",
      kind: "Approval",
      asker: "Tide",
      age: "5 h",
      minutes: 300,
      target: goalTarget(goal),
      question: "Send the Crew launch proof to print?",
      result: {
        name: "Crew launch print proof",
        fact: "Version 2",
        preview: {
          kind: "md",
          head: "Crew launch print proof",
          lines: ["500 tabletop cards", "Printed on both sides"],
        },
      },
    },
    verb: "Approved",
    answer: "version 2",
    channel: "On the web",
    minutes: 250,
  },
  {
    request: {
      id: "R-24",
      kind: "Question",
      asker: "Quill",
      age: "6 h",
      minutes: 360,
      target: task("T-19"),
      question: "Should the Crew email link to the Help Center?",
      options: options(["Yes, link to it", "Leave it out"]),
    },
    verb: "Answered",
    answer: "Yes, link to it",
    channel: "On the web",
    minutes: 295,
  },
];

export type UpdateKind =
  "Requests" | "Results and tasks" | "Goals" | "People and spaces" | "Security";
export const updateKinds: readonly UpdateKind[] = [
  "Requests",
  "Results and tasks",
  "Goals",
  "People and spaces",
  "Security",
];
function dataset(worst: boolean) {
  if (!worst) return requests;
  return requests.map((request, index) =>
    index === 0
      ? {
          ...request,
          question: (
            "Can we keep the Crew service limit as written while the dispatch team checks the first release? " +
            "Перед выпуском уточним у команды в Варшаве? " +
            "The customer success note lists München, São Paulo and Łódź. " +
            "Does this match the guidance for accounts that have both full-time and seasonal dispatchers? "
          )
            .repeat(2)
            .trimEnd(),
          who: "Aleksandra Wiśniewska-Kowalczyk",
          target: {
            ...request.target,
            spaceId: "field-operations",
            title:
              "Crew FAQ and launch emails for dispatchers, service coordinators, and field teams across North America and Europe",
          },
          options: options(
            [
              "Keep the current wording",
              "Open the FAQ with an example",
              "Describe the Fleet support options for teams working in multiple time zones",
              "Ask Priya for a review",
              "Review in chat",
              "Send to Support",
              "Wait for the launch call",
              "Уточнить у команды в Варшаве",
              "Publish with the release notes",
            ],
            "Keep the current wording",
          ),
        }
      : index === 5
        ? {
            ...request,
            who: "J",
            target: { ...request.target, objectKey: undefined },
          }
        : request,
  );
}

const foldTopics = [
  "installation timing",
  "Crew plan limits",
  "dispatch hours",
  "holiday coverage",
  "the first launch date",
  "the region list",
  "support contacts",
  "training dates",
  "email examples",
  "seat changes",
  "release notes",
  "the translated FAQ",
];
const foldChildren = foldTopics.map((topic, index): Request => ({
  ...requests[0],
  id: `R-F${String(index + 1)}`,
  asker: "Harbor",
  question: `Should I include ${topic} in the Crew launch FAQ?`,
  options: options(["Include it", "Leave it out"]),
  note: undefined,
}));
const fold: Request = {
  ...requests[0],
  id: "R-fold",
  asker: "Harbor",
  question: "12 questions",
  due: 20,
  target: goalTarget(goal),
  options: undefined,
  fold: foldChildren,
};

const busySubjects = [
  "dispatch check-in",
  "Crew launch notes",
  "support handover",
  "interview follow-up",
  "training guide",
  "field visit",
  "regional schedule",
  "partner briefing",
  "customer webinar",
  "help center update",
  "launch checklist",
  "onboarding draft",
] as const;
const busyTemplates = [
  (subject: string) => `Can we use the new wording for the ${subject}?`,
  (subject: string) => `Approve the print cost for the ${subject}?`,
  (subject: string) => `Please review the ${subject} before it goes out.`,
];
const storyGoal = required(
  world.goals.find(({ key }) => key === "G-2"),
  "Rowanfield record",
);
const webinar = required(
  world.goals.find(({ key }) => key === "G-5"),
  "Rowanfield record",
);

export const storyGoalReady = { ...storyGoal, passed: 3 };

export const storyGoalEvidence = {
  checks: storyGoal.checks.map((check, index) => ({
    key: check.key,
    text: check.text,
    by: ["Miles", "Dana", "Priya"][index] ?? "Tide",
    when: ["Nov 14", "Nov 24", "Nov 25"][index] ?? "Nov 25",
    proof: check.proof,
    href: `${goalTarget(storyGoal).href}#${check.key}`,
    claim:
      check.state === "says"
        ? `${check.by} says it passes · ${check.when}`
        : undefined,
  })),
  effect: "Takes Tide off G-2 · tells 1 working task’s agent",
  spend: "Final spend: $63 of $150 · Reported by agents",
};

export const storyGoalConfirmation = {
  id: "R-41",
  recordId: "request-demo-research-achievement",
  spaceId: storyGoal.space,
  goalKey: storyGoal.key,
  kind: "confirm",
  asker: "Tide",
  askerId: "tide",
  decider: storyGoal.owner,
  deciderId: "elena",
  question: "Can you confirm Q4 customer stories is achieved?",
  age: "20 min",
  minutes: 20,
  confirmation: {
    revision: 1,
    preview: {
      revision: 1,
      checks: storyGoalEvidence.checks.map((check) => ({
        key: check.key,
        wording: quotedWords(check.text, storyGoal.owner),
        state: "passed",
        state_line: `${check.by} checked this · ${check.when}`,
        source: check.by,
        evidence: [{ label: check.proof, url: check.href, attached: null }],
      })),
      effects: [storyGoalEvidence.effect],
      spend: [storyGoalEvidence.spend],
    },
  },
} satisfies GoalListRequest;

export const webinarOwnershipRequest = {
  ...requests[5],
  id: "R-42",
  recordId: "request-demo-webinar-ownership",
  askerId: "miles",
  assignedToId: "elena",
  kind: "Goal decision",
  asker: webinar.owner,
  person: true,
  question: "Miles asks you to own Crew launch webinar",
  target: goalTarget(webinar),
  goalAction: "ownership",
  meanwhile: undefined,
  options: undefined,
} satisfies Request;

const goalRequests: readonly Request[] = [
  {
    ...requests[5],
    id: storyGoalConfirmation.id,
    recordId: storyGoalConfirmation.recordId,
    askerId: storyGoalConfirmation.askerId,
    assignedToId: "elena",
    kind: "Goal decision",
    asker: storyGoalConfirmation.asker,
    assignedTo: storyGoalConfirmation.decider,
    question: storyGoalConfirmation.question,
    age: storyGoalConfirmation.age,
    minutes: storyGoalConfirmation.minutes,
    target: goalTarget(storyGoalReady),
    goalAction: "confirm",
    achievementChecks: storyGoalEvidence.checks.map((check) => ({
      key: check.key,
      wording: quotedWords(check.text, storyGoal.owner),
      evidence: check.proof ? [`${check.href} · ${check.proof}`] : [],
      source: check.claim ?? `${check.by} checked this · ${check.when}`,
    })),
    meanwhile: undefined,
    options: undefined,
  },
  webinarOwnershipRequest,
  {
    ...requests[5],
    id: "R-44",
    recordId: "request-demo-stories-release",
    askerId: "tide",
    assignedToId: "elena",
    kind: "Question",
    asker: "Tide",
    blocking: true,
    question:
      "I need the signed release form from Northlight before I can quote them.",
    target: goalTarget(storyGoal),
    goalAction: "provide",
    meanwhile: "Drafting the other two stories.",
    options: undefined,
  },
];

export const alsoRequest: Request = {
  ...requests[2],
  id: "R-43",
  recordId: "request-demo-november-handouts",
  assignedToId: "dana",
  asker: "Tide",
  question: "Can we pay Tidewater Print for the November handouts?",
  approval: {
    values: [
      { name: "Payee", value: "Tidewater Print" },
      { name: "Amount", value: "$380" },
      { name: "Period", value: "November" },
    ],
  },
  note: "Waiting on Dana Brooks",
};

export function stateRequests(
  state: string,
  worst: boolean,
  later: boolean,
): readonly Request[] {
  const base = dataset(worst || state === "worst-case");
  if (
    ["empty", "empty-resolved", "first-run", "all-empty", "no-access"].includes(
      state,
    )
  )
    return [];
  if (state === "one-question") return base.filter(({ id }) => id === "R-31");
  if (state === "two-questions")
    return base.filter(({ id }) => id === "R-31" || id === "R-32");
  if (state === "folds" || state === "newcomer")
    return [
      {
        ...fold,
        note: state === "newcomer" ? "1 not viewed" : undefined,
        fold:
          state === "newcomer"
            ? [
                {
                  ...required(foldChildren.at(-1), "newest fold child"),
                  note: "Not viewed",
                },
                ...foldChildren.slice(0, -1),
              ]
            : foldChildren,
      },
      ...base,
    ];
  if (state === "agent-open")
    return [
      ...base.map((request) =>
        request.asker === "Harbor" ? { ...request, note: "7 open" } : request,
      ),
      ...foldChildren
        .slice(0, 5)
        .map((request) => ({ ...request, note: "7 open" })),
    ];
  if (state === "busy" || state === "busy-max") {
    const total = state === "busy" ? 60 : 108;
    return [
      ...base,
      ...Array.from({ length: total - base.length }, (_, index): Request => {
        const kind = index % busyTemplates.length;
        const example =
          kind === 0 ? requests[0] : kind === 1 ? requests[2] : requests[4];
        const writeSubject = busyTemplates[kind];
        const subject =
          busySubjects[Math.floor(index / 3) % busySubjects.length] ??
          busySubjects[0];
        const minutes = 60 + Math.floor(index / 36) * 1440 + index * 15;
        return {
          ...example,
          id: `R-B${String(index + 1)}`,
          recordId: `request-demo-busy-${String(index + 1)}`,
          blocking: index % 8 === 0,
          question: writeSubject?.(subject) ?? subject,
          minutes,
          age: formats("en").age(minutes),
        };
      }),
    ];
  }
  if (
    later &&
    [
      "default",
      "all",
      "goal-achieved",
      "goal-offered",
      "goal-blocked",
    ].includes(state)
  )
    return [
      ...base,
      ...goalRequests.map((request) =>
        state === "goal-achieved" && request.id === storyGoalConfirmation.id
          ? {
              ...request,
              submittedVersion: storyGoalConfirmation.confirmation.revision,
            }
          : request,
      ),
    ];
  return base
    .filter(
      (request) =>
        state !== "lost-space" || request.target.spaceId !== "research",
    )
    .map((request) => {
      if (state === "no-target" && request.id === "R-31")
        return {
          ...request,
          target: spaceOnlyTarget(
            englishTranslator,
            request.target.spaceId,
            request.asker,
            request.kind,
          ),
        };
      if (request.id !== "R-33") return request;
      if (state === "refused")
        return {
          ...request,
          approval: {
            ...request.approval,
            values: request.approval.values.map((row) =>
              row.name === "Amount" ? { ...row, value: "$1,310" } : row,
            ),
          },
        };
      if (state === "already-holds")
        return {
          ...request,
          alreadyHolds: "Tidewater Print has already been paid for October.",
        };
      if (state === "step-up")
        return {
          ...request,
          stepUpHref: routePath("request_link", { token: "R-33" }),
        };
      return request;
    });
}

const allServerResolved: Resolved = {
  request: {
    id: "R-25",
    kind: "Approval",
    asker: "Tide",
    age: "5 h",
    minutes: 300,
    target: {
      spaceId: "",
      section: "tasks",
      title: world.org.name,
      href: routePath("namespace", { namespace: world.org.slug }),
    },
    question: "Create Launch notes?",
    result: { name: "Create Launch notes" },
  },
  verb: "Approved",
  answer: "Launch notes",
  channel: "On the web",
  minutes: 110,
  noActor: true,
};

export function stateResolved(state: string): readonly Resolved[] {
  if (["empty", "first-run", "all-empty", "no-access"].includes(state))
    return [];
  if (state === "all-server") return [...resolvedToday, allServerResolved];
  if (state === "not-me-effects")
    return resolvedToday.map((entry) =>
      entry.relayedBy
        ? {
            ...entry,
            request: {
              ...requests[4],
              id: relayedRequest.id,
              effect: "Returns 1 result to Delivered and reopens 1 review.",
            },
            verb: "Accepted",
            answer: "Crew FAQ and emails",
            reply: "yes, accept the FAQ",
            effect: "Returns 1 result to Delivered and reopens 1 review.",
          }
        : entry,
    );
  return resolvedToday;
}

const crew = (path: string) => `${spaceHref("crew")}/${path}`;
const research = (path: string) => `${spaceHref("research")}/${path}`;
const ops = (path: string) => `${spaceHref("ops")}/${path}`;
const crewGoal = crew("goals/G-1");

const phrases: Record<
  string,
  Partial<
    Pick<Activity, "verb" | "after" | "note" | "title" | "fact" | "result">
  >
> = {
  result: { note: "Harbor delivered a result", result: faqResult },
  member: { note: "Priya Nair added you", fact: "12 people · 1 agent" },
  verdict: {
    verb: "accepted",
    note: "Miles Carter accepted the result",
    result: {
      preview: {
        kind: "md",
        head: "Launch email schedule",
        lines: ["Starter launch email", "Fleet launch email"],
      },
    },
  },
  security: { note: "Security notice", title: "Sign-in from a new browser" },
  "task-failed": { note: "Lark couldn’t finish" },
  "goal-health": {
    verb: "",
    after: "is off track",
    note: "Goal is off track",
    fact: "0 of 3 checks pass",
  },
  reply: {
    verb: "answered you:",
    note: "Dana Brooks answered your question",
  },
  goal: {
    verb: "marked",
    after: "achieved",
    note: "Miles Carter marked it achieved",
    fact: "3 of 3 checks pass",
  },
  "task-abandoned": {
    verb: "canceled",
    after: "as abandoned",
    note: "Alex Novak canceled it as abandoned",
  },
  knowledge: { verb: "must redo", note: "Quill’s proposal needs redoing" },
  "removed-space": { note: "Alex Novak removed you" },
  "lost-research": { note: "Alex Novak removed you" },
  "passed-space": {
    verb: "left:",
    after: "passed to you",
    note: "Dana Brooks left · passed to you",
  },
  viewer: {
    verb: "became a Viewer:",
    after: "passed to you",
    note: "Remy Vale became a Viewer · passed to you",
  },
  lead: { note: "Alex Novak made you an Owner", fact: "4 people · 3 agents" },
  "join-org": { note: "Jordan Ellis added you" },
  "passed-org": {
    verb: "left Rowanfield:",
    after: "passed to you",
    note: "Remy Vale left Rowanfield · passed to you",
  },
  older: { note: "Alex Novak added you", fact: "6 people · 1 agent" },
  "older-result": {
    note: "Quill delivered a result",
    result: {
      preview: {
        kind: "md",
        head: "Crew pricing notes",
        lines: ["Crew plan limits", "Fleet support"],
      },
    },
  },
};

function update(
  id: string,
  actor: string,
  verb: string,
  object: string,
  kind: ActivityKind,
  group: UpdateKind,
  minutes: number,
  href: string,
  space?: string,
  unread?: boolean,
  earlier?: boolean,
): Activity {
  return {
    id,
    updateId: id,
    actor,
    by: agent(actor)?.name,
    verb,
    object,
    note: `${actor} ${verb}`,
    kind,
    group,
    space,
    minutes,
    href,
    unread,
    earlier,
    ...phrases[id],
  };
}

const work = "Results and tasks";
const people = "People and spaces";

export const updates: readonly Activity[] = [
  update(
    "result",
    "Harbor",
    "delivered",
    "Crew FAQ and emails",
    "Result",
    work,
    12,
    `${task("T-19").href}#result`,
    "crew",
    true,
  ),
  update(
    "member",
    "Priya Nair",
    "added you to",
    "Customer research",
    "Space",
    people,
    60,
    research("members"),
    "research",
    true,
  ),
  update(
    "verdict",
    "Miles Carter",
    "accepted the result for",
    "Launch email schedule",
    "Result",
    work,
    82,
    `${task("T-22").href}#result`,
    "crew",
    true,
  ),
  update(
    "security",
    "Lorebay",
    "saw",
    "a sign-in from a new browser",
    "Security",
    "Security",
    240,
    routePath("settings_security"),
    undefined,
    true,
  ),
  update(
    "task-failed",
    "Lark",
    "couldn’t finish",
    "Support reply review",
    "Task",
    work,
    310,
    ops("tasks/T-28"),
    "ops",
  ),
  update(
    "goal-health",
    "Lorebay",
    "marked at risk",
    "Crew launch",
    "Goal",
    "Goals",
    360,
    crewGoal,
    "crew",
  ),
  update(
    "reply",
    "Dana Brooks",
    "answered your question on",
    "“Hold the October print order until Friday.”",
    "Reply",
    "Requests",
    920,
    crewGoal,
    "crew",
  ),
  update(
    "goal",
    "Miles Carter",
    "marked achieved",
    "Customer interview round",
    "Goal",
    "Goals",
    1450,
    routePath("goal", {
      namespace: world.org.slug,
      space: interview.space,
      key: interview.key,
    }),
    "research",
  ),

  update(
    "task-abandoned",
    "Alex Novak",
    "closed as abandoned",
    "Help Center link audit",
    "Task",
    work,
    1605,
    ops("tasks/T-26"),
    "ops",
  ),
  update(
    "knowledge",
    "Quill",
    "needs to redo",
    "Crew plan limits",
    "Knowledge",
    work,
    1750,
    crew("knowledge/crew-plan-limits"),
    "crew",
  ),
  {
    ...update(
      "removed-space",
      "Alex Novak",
      "removed you from",
      "Partnerships",
      "Space",
      people,
      1960,
      routePath("namespace", { namespace: "rowanfield" }),
    ),
    removedFromSpace: true,
  },
  update(
    "passed-space",
    "Dana Brooks",
    "passed to you",
    "Q4 customer stories and 2 requests",
    "Space",
    people,
    2620,
    research("goals/G-2"),
    "research",
  ),
  update(
    "viewer",
    "Remy Vale",
    "",
    "Crew launch webinar",
    "Goal",
    "Goals",
    2760,
    crew("goals/G-5"),
    "crew",
  ),
  update(
    "lead",
    "Alex Novak",
    "made you an Owner of",
    "Crew launch",
    "Space",
    people,
    2910,
    crew("members"),
    "crew",
  ),
  update(
    "join-org",
    "Jordan Ellis",
    "added you to",
    "Rowanfield",
    "Org",
    people,
    2990,
    routePath("namespace", { namespace: "rowanfield" }),
  ),
  update(
    "passed-org",
    "Remy Vale",
    "passed to you",
    "Customer advisory board and 1 request",
    "Org",
    people,
    3100,
    research("goals/G-4"),
    "research",
  ),
  update(
    "older",
    "Alex Novak",
    "added you to",
    "Ops & support",
    "Space",
    people,
    4480,
    ops("members"),
    "ops",
    false,
    true,
  ),
  update(
    "older-result",
    "Quill",
    "delivered",
    "Crew pricing notes",
    "Result",
    work,
    4870,
    `${task("T-19").href}#result`,
    "crew",
    false,
    true,
  ),
];

export function resolvedActivity(resolved: readonly Resolved[]): Activity[] {
  return resolved.map(
    ({
      request,
      verb,
      answer,
      channel,
      relayedBy,
      reply,
      minutes,
      effect,
      updateId,
      noActor,
    }) => ({
      ...requestActivity(request, { verb, answer }),
      minutes,
      updateId,
      receipt: {
        verb,
        text: answer,
        channel,
        reply,
        effect,
        takeBack: relayedBy ? { operation: "void", version: 1 } : undefined,
        undoTakeBack: relayedBy ? { operation: "void", version: 1 } : undefined,
      },
      ...(relayedBy && {
        actor: relayedBy,
        actorIsYou: undefined,
        noteKind: undefined,
        outcomeState: undefined,
        by: relayedBy,
        note: `${relayedBy} ${verb.toLowerCase()}`,
        state: "In your name",
      }),
      ...(noActor && {
        actor: undefined,
        actorIsYou: undefined,
        noteKind: undefined,
        note: "",
      }),
    }),
  );
}

export const accessLost = {
  ...update(
    "lost-research",
    "Alex Novak",
    "removed you from",
    "Customer research",
    "Space",
    people,
    3,
    routePath("namespace", { namespace: "rowanfield" }),
    undefined,
    true,
  ),
  removedFromSpace: true,
};

const sampleNow = Date.UTC(2026, 10, 25, 15);
const serverPayloads: readonly InboxUpdate[] = [
  {
    id: "up_7k2m9x4q",
    kind: "space",
    label: "",
    text: "You were added to Customer research by Priya Nair",
    occurred_at: "2026-11-25T14:00:00Z",
    account: false,
    org: null,
    space: { id: "research", name: "Customer research", slug: "research" },
    agent: null,
    record_id: null,
    record_title: null,
    record_key: null,
    short_link: null,
    position: "2",
    read: false,
  },
  {
    id: "up_4f7k2m9q",
    kind: "task",
    label: "",
    text: "Lark's T-28 failed · Customer research",
    occurred_at: "2026-11-25T13:45:00Z",
    account: false,
    org: null,
    space: { id: "research", name: "Customer research", slug: "research" },
    agent: { id: "lark", name: "Lark" },
    record_id: null,
    record_title: null,
    record_key: "T-28",
    short_link: null,
    position: "3",
    read: true,
  },
  {
    id: "up_5j6v9r2n",
    kind: "security",
    label: "",
    text: "New sign-in to your Lorebay account",
    occurred_at: "2026-11-25T13:30:00Z",
    account: true,
    org: null,
    space: null,
    agent: null,
    record_id: null,
    record_title: null,
    record_key: null,
    short_link: null,
    position: "4",
    read: false,
  },
  {
    id: "up_2n8p4v6w",
    kind: "goal",
    label: "",
    text: "Customer interview round marked achieved",
    occurred_at: "2026-11-25T13:25:00Z",
    account: false,
    org: null,
    space: { id: "research", name: "Customer research", slug: "research" },
    agent: null,
    record_id: null,
    record_title: null,
    record_key: "G-3",
    short_link: null,
    position: "5",
    read: true,
  },
  {
    id: "up_6m3t8k5z",
    kind: "comment",
    label: "",
    text: "Dana Brooks answered your question on “Hold the October print order until Friday.”",
    occurred_at: "2026-11-25T13:20:00Z",
    account: false,
    org: null,
    space: { id: "crew", name: "Crew launch", slug: "crew" },
    agent: null,
    record_id: null,
    record_title: null,
    record_key: "G-1",
    short_link: null,
    position: "6",
    read: true,
  },
  {
    id: "up_9b4r7d2y",
    kind: "org",
    label: "",
    text: "Remy Vale left Rowanfield: Customer advisory board and 1 request passed to you",
    occurred_at: "2026-11-25T13:15:00Z",
    account: false,
    org: { id: "rowanfield", name: "Rowanfield" },
    space: { id: "research", name: "Customer research", slug: "research" },
    agent: null,
    record_id: null,
    record_title: null,
    record_key: null,
    short_link: null,
    position: "7",
    read: true,
  },
];
function finished(
  id: string,
  { id: agentId, name }: { id: string; name: string },
  key: string,
  title: string,
  occurred_at: string,
): Activity {
  const payload: InboxUpdate = {
    id,
    kind: "result",
    label: "",
    text: `${name} delivered a result on ${key} · Crew launch`,
    occurred_at,
    account: false,
    org: null,
    space: { id: "crew", name: "Crew launch", slug: "crew" },
    agent: { id: agentId, name },
    record_id: id,
    record_key: key,
    record_title: title,
    task_activity: `${name} delivered a result · Crew launch`,
    short_link: null,
    position: id,
    read: false,
  };
  const address = { namespace: world.org.slug, space: "crew", key };
  return {
    ...listUpdateActivity(payload, sampleNow),
    href: routePath("task", address),
  };
}

/** Finished results their reader hasn't opened. */
const harbor = required(agent("harbor"), "Harbor");
const lark = required(agent("lark"), "Lark");
export const newWork: readonly Activity[] = [
  finished(
    "new-faq",
    harbor,
    "T-19",
    "Crew FAQ and emails",
    "2026-11-25T14:48:00Z",
  ),
  finished(
    "new-schedule",
    lark,
    "T-22",
    "Launch email schedule",
    "2026-11-25T13:25:00Z",
  ),
  finished(
    "new-summary",
    harbor,
    "T-51",
    "Launch week summary",
    "2026-11-25T12:40:00Z",
  ),
];

export const serverTaskResults = newWork
  .filter(({ id }) => id === "new-faq" || id === "new-summary")
  .map((result, index) => ({ ...result, minutes: 12 + index }));
export const serverUpdates: readonly Activity[] = [
  ...serverTaskResults,
  ...serverPayloads.map((item) => listUpdateActivity(item, sampleNow)),
];

const finishedWork = [
  "Refund letters",
  "Price list",
  "Help center article",
  "Launch email",
  "Support macros",
  "Onboarding checklist",
  "Webinar invite",
];
const finishedFor = ["Crew", "Fleet", "Starter", "Support"] as const;

/** Thirty results, as a few days away leave them. */
export const manyNewWork: readonly Activity[] = [
  ...newWork,
  ...finishedWork
    .flatMap((work) => finishedFor.map((who) => `${work} for ${who}`))
    .slice(0, 30 - newWork.length)
    .map((title, index) =>
      finished(
        `new-${String(index)}`,
        index % 2 ? lark : harbor,
        `T-${String(120 + index)}`,
        title,
        new Date(
          Date.parse("2026-11-25T12:00:00Z") - index * 47 * 60_000,
        ).toISOString(),
      ),
    ),
];
const dayFormat = new Intl.DateTimeFormat("en-US", {
  month: "short",
  day: "numeric",
  timeZone: "UTC",
});
const timeFormat = new Intl.DateTimeFormat("en-US", {
  hour: "numeric",
  minute: "2-digit",
  timeZone: "UTC",
});

export function activityTime(minutes: number) {
  const date = new Date(sampleNow - Math.max(0, minutes) * 60_000);
  const day = date.getUTCDate();
  return {
    day:
      day === 25 ? "Today" : day === 24 ? "Yesterday" : dayFormat.format(date),
    label: formats("en").age(minutes),
    clock: timeFormat.format(date),
    dateTime: date.toISOString(),
  };
}

export function inboxPreset(state: string) {
  const all = [
    "all",
    "all-read",
    "all-server",
    "in-your-name",
    "all-filtered",
    "all-empty",
    "lost-space",
    "older-loading",
    "older-error",
  ].includes(state);
  const target =
    (
      {
        busy: "",
        "busy-max": "",
        decision: "R-33",
        "step-up": "R-33",
        refused: "R-33",
        "already-holds": "R-33",
        "ask-before": "R-33",
        "result-review": "R-35",
        "knowledge-review": "R-34",
        "goal-achieved": "R-41",
        "goal-offered": "R-42",
        "goal-blocked": "R-44",
        "also-decide": "R-43",
        folds: "R-fold",
        newcomer: "R-fold",
        "agent-open": "R-32",
        filtered: "R-31",
      } as Record<string, string>
    )[state] ?? "R-31";
  const receipt = [
    "resolved",
    "relayed",
    "receipt",
    "taken-back",
    "not-me-effects",
    "in-your-name",
  ].includes(state)
    ? "R-29"
    : "";
  const hasPane = [
    "held",
    "lost",
    "resolved-elsewhere",
    "folds",
    "newcomer",
    "decision",
    "result-review",
    "knowledge-review",
    "step-up",
    "refused",
    "already-holds",
    "pick-error",
    "receipt",
    "not-me-effects",
    "in-your-name",
    "offline",
    "worst-case",
    "goal-achieved",
    "goal-offered",
    "goal-blocked",
    "ask-before",
    "request-menu",
    "hand-off",
    "answer-later",
    "read-only",
    "no-target",
  ].includes(state);

  return { all, target, receipt, hasPane };
}

const launchGoal = required(
  world.goals.find(({ key }) => key === "G-1"),
  "Rowanfield record",
);
const interviewTask = required(
  world.tasks.find(({ key }) => key === "T-48"),
  "Rowanfield record",
);
export const crewPricingWait = {
  question: required(
    world.waitingOnOthers.find(({ id }) => id === "o4"),
    "Crew pricing question",
  ),
  goal: required(
    world.goals.find(({ key }) => key === "G-4"),
    "Crew pricing page",
  ),
};

const askedBy = (asker: string) => ({
  asker,
  askerId: asker.toLowerCase(),
  askerHarness: agent(asker)?.harness,
});
const miles = {
  person: "Miles Carter",
  personId: "miles",
  goal: launchGoal.name,
};
const priya = {
  person: "Priya Nair",
  personId: "priya",
  goal: launchGoal.name,
};

export const waitingOnPeople: readonly PeopleRequest[] = [
  ...requests
    .filter(({ target }) => target.spaceId === "crew")
    .map((request) => ({
      request: { ...request, askerHarness: agent(request.asker)?.harness },
      person: "You",
      personId: world.me.personal,
      goal: launchGoal.name,
    })),
  {
    ...miles,
    canDecide: true,
    request: {
      id: "R-37",
      kind: "Review",
      ...askedBy("Lark"),
      age: "2 d",
      minutes: 2880,
      question: "Review the Fleet support wording in the Crew FAQ.",
      target: task("T-19"),
    },
  },
  {
    ...miles,
    request: {
      id: "R-71",
      kind: "Question",
      ...askedBy("Harbor"),
      age: "1 d",
      minutes: 1500,
      blocking: true,
      question: "Should the Fleet email name the support hours?",
      target: task("T-22"),
    },
  },
  {
    ...miles,
    request: {
      id: "R-72",
      kind: "Question",
      ...askedBy("Scout"),
      age: "35 min",
      minutes: 35,
      question: "Which photo leads the Fleet page?",
      target: task("T-19"),
    },
  },
  {
    ...priya,
    request: {
      id: "R-38",
      kind: "Question",
      ...askedBy("Lark"),
      age: "4 h",
      minutes: 240,
      question: "Does this launch checklist cover the Help Center update?",
      target: goalTarget(launchGoal),
    },
  },
  {
    ...priya,
    request: {
      id: "R-73",
      kind: "Review",
      ...askedBy("Quill"),
      age: "5 h",
      minutes: 300,
      question: "Review the returns wording on the order page.",
      target: task("T-89"),
    },
  },
  {
    person: "Aleksandrs Konstantīns von Überlingen-Fernández",
    personId: "aleksandrs",
    goal: launchGoal.name,
    request: {
      id: "R-74",
      kind: "Approval",
      ...askedBy("Scout"),
      age: "3 d",
      minutes: 4320,
      question:
        "Approve sending the Fleet launch note to every workshop on the list?",
      target: task("T-22"),
    },
  },
];
export const askedByYou: readonly PeopleRequest[] = [
  ...waitingOnPeople.filter(
    ({ request, person }) => request.asker === "Lark" && person !== "You",
  ),
  {
    person: miles.person,
    personId: miles.personId,
    goal: interviewTask.goal,
    request: {
      id: "R-39",
      kind: "Question",
      ...askedBy("Lark"),
      age: "3 h",
      minutes: 180,
      question: "Which customers should we interview first?",
      target: task(interviewTask.key),
    },
  },
];

type BaseInboxState =
  | "default"
  | "one-question"
  | "two-questions"
  | "held"
  | "undo-offline"
  | "decision-not-received"
  | "answer-unknown"
  | "decision-unverifiable"
  | "decision-refused"
  | "lost"
  | "resolved-elsewhere"
  | "folds"
  | "agent-open"
  | "newcomer"
  | "busy"
  | "busy-max"
  | "filtered"
  | "no-results"
  | "empty"
  | "empty-resolved"
  | "first-run"
  | "decision"
  | "result-review"
  | "knowledge-review"
  | "step-up"
  | "refused"
  | "already-holds"
  | "pick-error"
  | "resolved"
  | "relayed"
  | "relayed-empty"
  | "receipt"
  | "taken-back"
  | "not-me-effects"
  | "all"
  | "all-read"
  | "all-server"
  | "in-your-name"
  | "all-filtered"
  | "all-empty"
  | "lost-space"
  | "older-loading"
  | "older-error"
  | "loading"
  | "list-error"
  | "filter-error"
  | "offline"
  | "no-access"
  | "worst-case"
  | "space-switcher"
  | "search"
  | "search-empty"
  | "shortcuts"
  | "shortcuts-off"
  | "goal-achieved"
  | "goal-offered"
  | "goal-blocked"
  | "ask-before"
  | "also-decide"
  | "request-menu"
  | "hand-off"
  | "answer-later"
  | "waiting-on-people"
  | "asked-by-you"
  | "waiting-on-people-empty"
  | "asked-by-you-empty"
  | "read-only"
  | "no-target"
  | "search-names";
type DecisionStory = {
  base: BaseInboxState;
  agentGone?: true;
  reason?: number;
  knowledgeDecline?: true;
  write?: true;
  outcome?: Outcome;
  settled?: Settled;
};

const decisionFixture = (
  verb: string,
  answer: string,
  message?: string,
): Outcome => ({ verb, answer, message });
const changeOutcomes = (mixed: boolean, declined = false): Settled =>
  Object.fromEntries(
    requests[3].changes.map(({ id }, index) => [
      id,
      declined || (mixed && index === 0)
        ? { verb: "Declined", reason: "Not true" }
        : { verb: "Approved", reason: "" },
    ]),
  );

const decisionStories = {
  "writing-answer": { base: "default", write: true },
  "written-answer": {
    base: "default",
    outcome: decisionFixture(
      "Answered",
      "Keep the wording and link to the FAQ.",
    ),
  },
  "declining-approval": { base: "decision", reason: 0 },
  "approval-approved": {
    base: "decision",
    outcome: {
      ...decisionFixture("Approved", "$1,240.00"),
      byReader: true,
      when: "10:42 AM",
    },
  },
  "approval-declined": {
    base: "decision",
    outcome: {
      ...decisionFixture("Declined", "Confirm the revised quote first."),
      byReader: true,
      when: "10:42 AM",
    },
  },
  "declining-knowledge": { base: "knowledge-review", knowledgeDecline: true },
  "knowledge-approved": {
    base: "knowledge-review",
    settled: changeOutcomes(false),
    outcome: decisionFixture("Approved", "3 Knowledge changes"),
  },
  "knowledge-declined": {
    base: "knowledge-review",
    settled: changeOutcomes(false, true),
    outcome: decisionFixture("Declined", "3 Knowledge changes"),
  },
  "knowledge-mixed": {
    base: "knowledge-review",
    settled: changeOutcomes(true),
    outcome: decisionFixture(
      "Decided",
      "3 Knowledge changes",
      "2 approved · 1 declined",
    ),
  },
  "knowledge-change-approved": {
    base: "knowledge-review",
    outcome: decisionFixture("Approved", "1 Knowledge change"),
  },
  "knowledge-change-refused": { base: "knowledge-review" },
  "requesting-result-changes": { base: "result-review", reason: 0 },
  "requesting-result-changes-gone": {
    base: "result-review",
    reason: 0,
    agentGone: true,
  },
  "declining-result": { base: "result-review", reason: 1 },
  "result-accepted": {
    base: "result-review",
    outcome: decisionFixture("Accepted", "Crew FAQ and emails"),
  },
  "result-changes-requested": {
    base: "result-review",
    outcome: decisionFixture(
      "Changes requested",
      "Crew FAQ and emails",
      "Changes requested · Needs evidence · Link the approval.",
    ),
  },
  "result-declined": {
    base: "result-review",
    outcome: decisionFixture(
      "Declined",
      "Crew FAQ and emails",
      "Declined · Wrong approach",
    ),
  },
  "keeping-goal-open": { base: "goal-achieved", reason: 0 },
  "goal-confirmed": {
    base: "goal-achieved",
    outcome: goalOutcome(englishTranslator, "confirm_goal", {
      name: "Dana Brooks",
      channel: "web",
      channel_code: "web",
    }),
  },
  "goal-not-yet": {
    base: "goal-achieved",
    outcome: goalOutcome(englishTranslator, "not_yet_goal", {
      you: true,
      channel: "web",
      channel_code: "web",
      reason: "Northlight still needs a release.",
    }),
  },
  "ownership-accepted": {
    base: "goal-offered",
    outcome: decisionFixture("Accepted", "Goal ownership"),
  },
  "ownership-declined": {
    base: "goal-offered",
    outcome: decisionFixture("Declined", "Goal ownership"),
  },
  "goal-unblocked": {
    base: "goal-blocked",
    outcome: decisionFixture(
      "Provided",
      "https://example.com/northlight-release",
    ),
  },
} satisfies Readonly<Record<string, DecisionStory>>;

export function decisionStory(
  state: InboxStoryState,
): DecisionStory | undefined {
  return (decisionStories as Readonly<Partial<Record<string, DecisionStory>>>)[
    state
  ];
}

export type InboxStoryState = BaseInboxState | keyof typeof decisionStories;

export type OwnAgentCase = "one" | "three" | "twelve" | "create";
export type OwnAgentState = OwnAgentApproval["state"];

const launchMaterials = [
  "Crew FAQ",
  "Launch email",
  "Fleet email",
  "Publication checklist",
  "Help Center copy",
  "Regional handoff",
  "Field notes",
  "Dispatch checklist",
  "Support replies",
  "Partner launch kit",
  "Training notes",
  "Launch links",
];

export const ownAgentViewer = {
  name: world.me.name,
  initial: world.me.initial,
  email: world.me.email,
};

const ownAgentItems: Record<OwnAgentCase, number> = {
  one: 1,
  three: 3,
  twelve: 12,
  create: 1,
};

export function ownAgentApprove(
  scenario: OwnAgentCase,
  title: string,
): { label: string; accessibleName: string } {
  const count = ownAgentItems[scenario];
  const label = count > 1 ? `Approve ${String(count)} items` : "Approve";
  return { label, accessibleName: `${label}: ${title}` };
}

export function ownAgentApproval(
  scenario: OwnAgentCase,
  state: OwnAgentState = "waiting",
  channel = "in Lorebay",
): OwnAgentApproval {
  const creates = scenario === "create";
  const count = ownAgentItems[scenario];
  const items = launchMaterials.slice(0, count);
  const harbor = required(agent("Harbor"), "Harbor");
  const requestKey = creates ? "R-61" : "R-60";
  const words =
    state === "decided"
      ? creates
        ? "Launch notes created"
        : "Launch material shared"
      : state === "declined"
        ? creates
          ? "Nothing created"
          : "Nothing sent"
        : state === "withdrawn"
          ? "You no longer have permission to decide this request."
          : undefined;
  return {
    id: requestKey,
    requestKey,
    age: "1 min",
    asker: {
      name: harbor.name,
      harness: harbor.harness,
      tone: "tint-2",
      sponsor: ownAgentViewer.name,
    },
    kind: creates ? "create_launch_space" : "share_launch_material",
    verb: creates ? "Create" : "Share",
    title: creates
      ? "Create Launch notes"
      : scenario === "one"
        ? "Share the Crew FAQ"
        : `Share ${String(count)} launch items`,
    facts: creates
      ? [{ label: "Namespace", value: `${ownAgentViewer.name}'s org` }]
      : items.length > 1
        ? [{ label: "Items", value: items.join(", ") }]
        : [],
    state,
    receipt: words
      ? {
          actor: ownAgentViewer.name,
          channel,
          time: "10:42 AM",
          words,
        }
      : undefined,
  };
}

export function ownAgentRequest(
  approval: OwnAgentApproval,
  namespace: string = approval.kind === "create_launch_space"
    ? world.me.personal
    : world.org.slug,
): Request {
  const personal = approval.kind === "create_launch_space";
  return {
    id: approval.id,
    kind: "Approval",
    asker: approval.asker.name,
    age: approval.age,
    minutes: 1,
    question: approval.title,
    target: {
      spaceId: personal ? "" : "crew",
      section: "tasks",
      title: personal ? `${ownAgentViewer.name}'s org` : "Crew launch",
      href: personal
        ? routePath("namespace", { namespace })
        : routePath("tasks", { namespace, space: "crew" }),
    },
    ownAgentApproval: approval,
  };
}

export function ownAgentOutcome(
  approval: OwnAgentApproval,
  recorded: boolean,
): Outcome | undefined {
  const by = {
    answer: approval.title,
    actor: approval.receipt?.actor ?? ownAgentViewer.name,
    channel: approval.receipt?.channel ?? "",
  };
  switch (approval.state) {
    case "decided":
      return recorded
        ? {
            ...by,
            verb: "Approved",
            message: approval.receipt?.words ?? settledWords(approval),
          }
        : { ...by, verb: "Approved", channel: "", message: "Already decided" };
    case "declined":
      return {
        ...by,
        verb: "Declined",
        message: approval.receipt?.words ?? "Declined",
      };
    case "withdrawn":
      return {
        answer: approval.title,
        actor: approval.asker.name,
        verb: "Withdrawn",
        channel: "",
        message: approval.receipt?.words ?? "Withdrawn",
      };
    default:
      return undefined;
  }
}

export function decisionActions(request: Request) {
  // The server offers nothing on a change it keeps from the reader's list.
  const readOnly =
    request.review?.kind === "knowledge" &&
    request.review.proposals.every(({ unlisted }) => unlisted);
  const change = request.review?.kind === "goal" && request.review.change;
  const freshSignIn = change && "freshSignIn" in change && change.freshSignIn;
  const commands: Readonly<Record<string, string>> =
    request.kind === "Approval" || request.ownAgentApproval
      ? { Approved: "approve_request", Declined: "decline_request" }
      : request.goalAction === "dismiss"
        ? freshSignIn
          ? { Dismissed: "decline_goal" }
          : { Approved: "approve_goal", Dismissed: "decline_goal" }
        : request.goalAction === "change" && freshSignIn
          ? { Declined: "decline_goal" }
          : request.goalAction === "proposal" || request.goalAction === "change"
            ? { Approved: "approve_goal", Declined: "decline_goal" }
            : request.goalAction === "ownership"
              ? { Accepted: "accept_goal", Declined: "decline_goal" }
              : request.kind === "Review" && request.target.section === "tasks"
                ? {
                    Accepted: "accept_task",
                    "Changes requested": "return_task",
                    Declined: "decline_task",
                  }
                : request.goalAction === "confirm"
                  ? request.submittedVersion === undefined
                    ? {}
                    : { Confirmed: "confirm_goal", "Not yet": "not_yet_goal" }
                  : request.taskFinished
                    ? {
                        Answered: "answer_request",
                        Dismissed: "decline_request",
                      }
                    : { Answered: "answer_request" };
  const version = (change ? change.version : request.submittedVersion) ?? 1;
  const action = (operation: string) => ({
    operation,
    version,
    targetId: request.id,
  });
  return {
    inline: Object.fromEntries(
      Object.entries(readOnly ? {} : commands).map(([verb, operation]) => [
        verb,
        action(operation),
      ]),
    ),
    changes:
      request.review?.kind === "knowledge"
        ? Object.fromEntries(
            request.review.proposals
              .filter(({ state, unlisted }) => state === "open" && !unlisted)
              .map(({ id, out_of_date }) => [
                id,
                {
                  // The server offers no approval for an out-of-date change.
                  approve: out_of_date
                    ? undefined
                    : action("approve_knowledge"),
                  decline: action("decline_knowledge"),
                },
              ]),
          )
        : undefined,
    undo: action("undo"),
  };
}

export function decisionVerb(
  request: Request,
  subject: InboxRequestSubject,
  binding: InboxDecisionBinding,
  namespaceId: string = world.org.slug,
) {
  if (
    subject.namespaceId !== namespaceId ||
    subject.spaceId !== (request.target.spaceId || undefined) ||
    subject.id !== request.id ||
    subject.targetId !== request.id ||
    binding.targetId !== request.id ||
    binding.version !== (request.submittedVersion ?? 1)
  )
    return;
  return Object.entries(decisionActions(request).inline).find(
    ([, action]) => action.operation === binding.operation,
  )?.[0];
}

export const handoffSupportRecipient = {
  id: "maya-support",
  name: world.commentAuthor.name,
};
export const handoffOperationsRecipient = {
  id: "maya-operations",
  name: world.commentAuthor.name,
};
