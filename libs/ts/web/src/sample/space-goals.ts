import { sampleBases } from "./ways-in";
import { requiredFixture } from "./required-fixture";
import type { GoalListGoal } from "../views/spaces/goals/goals-list/goals-list-model";
import { world } from "@lorebay/ui/story-data";
import { goalSample, sampleUpdates } from "./goal";
import { tokenFindingGoal } from "./goal-findings";
import { crewProposals, proposalWords } from "./goal-proposals";
import { octoberPrintGate, requests, storyGoalConfirmation } from "./inbox";
import { routePath, matchRoute } from "../routes";

const reader = world.me.name;
type FixtureGoal = Omit<GoalListGoal, "href" | "agent" | "spaceId"> & {
  agent?: string;
  agentId?: string;
};

export const notInForceGoal = {
  id: "gid-crew-not-in-force",
  key: "G-7",
  title: "Crew partner onboarding",
  owner: "Sam Ortiz",
  ownerId: "sam",
  health: "Proposed",
  reason: "Waiting for Sam to approve",
  outcome: "Give Crew partners one guide for getting started.",
  checks: [],
} satisfies FixtureGoal;
const payment = requiredFixture(
  requests.find(({ id }) => id === "R-33"),
  "October print approval",
);

function goalRecord(key: "G-1" | "G-4" | "G-5"): FixtureGoal {
  const record = requiredFixture(
    world.goals.find((goal) => goal.key === key),
    key,
  );
  const pricing = key === "G-4";
  const crew = key === "G-1";
  const scene = goalSample(pricing ? "target" : "default");
  return {
    id: record.id,
    key,
    title: record.name,
    health: crew ? "Off track" : pricing ? "At risk" : "On track",
    healthWithoutFailedChecks: crew
      ? { health: "On track", reason: "Harbor says on track" }
      : undefined,
    reason: crew
      ? "C-1 failed · Nov 20"
      : pricing
        ? "48% of budget spent, 35% of time gone"
        : "Speakers confirmed · Nov 12",
    owner: record.owner,
    ownerId: record.ownerId,
    agent: record.agent,
    agentId: record.agentId,
    due: record.due,
    spend: record.budget?.used,
    budget: record.budget?.cap,
    checks: crew
      ? scene.checks
      : pricing
        ? scene.checks.map((check) =>
            check.target ? { ...check, hideTargetTerms: true as const } : check,
          )
        : record.checks.map((item) => ({
            id: item.key,
            number: item.key,
            title: item.text,
            state: item.state === "says" ? "claimed" : item.state,
            finding: item.proof,
            summary: item.state === "passed" ? "Passed" : "Not checked yet",
            canCheck: true,
          })),
    updated: crew ? "1 d ago" : undefined,
    updates: crew ? sampleUpdates(scene) : undefined,
    statedHealth: crew ? "Harbor says on track" : undefined,
    workSummary: crew
      ? "1 waiting · 3 to review · 1 failed · 1 quiet · 2 working · 1 planned · 1 done"
      : undefined,
    workQuestions: crew
      ? [
          {
            id: "R-32",
            title:
              "Send the launch email to Starter customers on Dec 10 or Dec 12?",
            about: "Launch email schedule · Elena Ortiz · 14 h",
          },
        ]
      : undefined,
    workResults: crew
      ? [
          { id: "T-19", title: "Crew FAQ and emails", about: "To review" },
          { id: "T-62", title: "Starter upgrade guide", about: "To review" },
          { id: "T-64", title: "Help center introduction", about: "To review" },
        ]
      : undefined,
    outcome: crew || pricing ? scene.outcome : undefined,
    gate: crew ? octoberPrintGate : undefined,
    request: crew
      ? {
          kind: "approval",
          id: payment.id,
          spaceId: "crew",
          goalKey: key,
          asker: payment.asker,
          askerId: "tide",
          decider: reader,
          deciderId: world.me.personal,
          question: payment.question,
          minutes: payment.minutes,
          age: payment.age,
          approval: payment,
        }
      : undefined,
  };
}

function fixture(
  key: string,
  title: string,
  reason: string,
  owner: string,
  passing: number,
  extra: Partial<FixtureGoal> & Pick<FixtureGoal, "ownerId" | "id">,
): FixtureGoal {
  return {
    key,
    title,
    reason,
    owner,
    checks: Array.from({ length: 3 }, (_, index) => ({
      id: "C-" + String(index + 1),
      title:
        index === 0
          ? "Review the launch evidence"
          : index === 1
            ? "Confirm the latest results"
            : "Share the approved material",
      finding: "Launch notes",
      summary: index < passing ? "Passed" : "Not checked yet",
      state: index < passing ? "passed" : "unchecked",
    })),
    ...extra,
  };
}

const finished = [
  fixture(
    "G-13",
    "Write the launch checklist",
    "Achieved Nov 19 · confirmed by Elena",
    reader,
    3,
    {
      id: "gid-crew-launch-checklist",
      ownerId: "elena",
      finished: "Achieved",
      due: "Nov 19",
      finishedOn: "2026-11-19",
    },
  ),
  fixture(
    "G-14",
    "Prepare a separate print kit",
    "“The buyer kit already covers this” · Priya, Nov 21",
    "Priya Nair",
    1,
    {
      id: "gid-crew-print-kit",
      ownerId: "priya",
      finished: "Dropped",
      due: "Nov 29",
      finishedOn: "2026-11-21",
    },
  ),
];
const newGoal = fixture(
  "G-301",
  "Gather Crew customer questions",
  "New · no agent yet",
  reader,
  0,
  {
    id: "gid-crew-customer-questions",
    ownerId: "elena",
    due: "Dec 12",
    budget: 400,
    prompt: {
      text: "Work on G-301 in crew:\nlorebay.example.com/g/3vb8yt6c",
      label: "Copy a prompt for Lark",
    },
    outcome:
      "Collect the recurring questions we hear about Crew and send them to Support.",
  },
);
const passedTo = fixture(
  "G-16",
  "Prepare the buyer follow-up",
  "Passed to Elena from Alex · Alex left Crew launch",
  reader,
  1,
  {
    id: "gid-crew-buyer-follow-up",
    ownerId: "elena",
    health: "On track",
    due: "Dec 11",
    agent: "Quill",
    agentId: "quill",
  },
);
const standing = fixture(
  "G-9",
  "Answer crew questions within a day",
  "Held 7 of 8 weeks",
  "Miles Carter",
  3,
  {
    id: "gid-crew-answer-within-day",
    ownerId: "miles",
    health: "On track",
    agent: "Lark",
    agentId: "lark",
    period: "week",
    periodEnds: "2026-11-29",
    periods: [1, 2, 3, 4, 5, 6, 7, 8, 9].map((week) => ({
      id: `G-9-week-${String(week)}`,
      label: `Week ${String(week)}`,
      outcome: week === 9 ? "open" : week === 6 ? "failed" : "held",
    })),
  },
);
const healthExamples = [
  fixture(
    "G-8",
    "Partner launch materials",
    "3 d past deadline",
    "Priya Nair",
    1,
    {
      id: "gid-crew-partner-materials",
      ownerId: "priya",
      health: "Off track",
      due: "Nov 22",
      agent: "Quill",
      agentId: "quill",
    },
  ),
  fixture(
    "G-10",
    "Review launch support coverage",
    "Update missing · due Nov 23 from Lark",
    reader,
    1,
    {
      id: "gid-crew-support-coverage",
      ownerId: "elena",
      health: "Update missing",
      due: "Dec 6",
      agent: "Lark",
      agentId: "lark",
    },
  ),
  newGoal,
];

const proposalGoals: readonly FixtureGoal[] = crewProposals.map((proposal) => ({
  id: proposal.id,
  key: proposal.key,
  title: proposal.title,
  owner: proposal.owner,
  ownerId: proposal.ownerId,
  health: "Proposed",
  reason: `Proposed by ${proposal.asker} for ${proposal.owner.split(" ")[0] ?? proposal.owner} · ${proposal.age}`,
  due: proposal.due?.date,
  budget: proposal.budget?.limit,
  gate: proposal.gate && proposalWords(proposal.gate),
  cadence: proposal.cadence && proposalWords(proposal.cadence),
  outcome: proposalWords(proposal.outcome),
  constraints: proposal.constraints && proposalWords(proposal.constraints),
  checks: proposal.checks.map(({ id, wording }) => ({
    id,
    title: proposalWords(wording),
    state: "proposed",
    finding: "Not checked yet.",
    summary: "Not checked yet",
  })),
  request: {
    id: proposal.requestId,
    spaceId: "crew",
    goalKey: proposal.key,
    goalId: proposal.id,
    kind: "proposal",
    asker: proposal.asker,
    askerId: proposal.askerId,
    decider: proposal.owner,
    deciderId: proposal.ownerId,
    question: proposal.question,
    minutes: proposal.minutes,
    age: proposal.age,
  },
}));

function waitingExamples(webinar: FixtureGoal): FixtureGoal[] {
  return [
    fixture(
      "G-12",
      "Prepare partner training",
      "Approve change · Lark for you · 3 h",
      reader,
      1,
      {
        id: "gid-crew-partner-training",
        ownerId: "elena",
        health: "On track",
        due: "Dec 18",
        agent: "Lark",
        agentId: "lark",
        request: {
          id: "R-52",
          spaceId: "crew",
          goalKey: "G-12",
          kind: "change",
          asker: "Lark",
          askerId: "lark",
          decider: reader,
          deciderId: world.me.personal,
          question: "Approve the new partner-training deadline?",
          terms: "Due Dec 18 → Dec 21",
          minutes: 180,
          age: "3 h",
        },
      },
    ),
    fixture(
      "G-17",
      "Review the partner handout",
      "All 3 checks pass · confirm it’s achieved",
      reader,
      3,
      {
        id: "gid-crew-partner-handout",
        ownerId: "elena",
        health: "On track",
        due: "Dec 2",
        agent: "Lark",
        agentId: "lark",
        request: {
          id: "R-53",
          spaceId: "crew",
          goalKey: "G-17",
          kind: "confirm",
          asker: "Lark",
          askerId: "lark",
          decider: reader,
          deciderId: world.me.personal,
          question: "Can you confirm Review the partner handout is achieved?",
          minutes: 90,
          age: "1 h",
        },
      },
    ),
    fixture(
      "G-18",
      "Set up the launch dry run",
      "Waiting on Priya: ‘staging login’ · 1 d",
      "Priya Nair",
      1,
      {
        id: "gid-crew-launch-dry-run",
        ownerId: "priya",
        health: "Blocked goal",
        due: "Nov 29",
        agent: "Quill",
        agentId: "quill",
        request: {
          id: "R-54",
          spaceId: "crew",
          goalKey: "G-18",
          kind: "blocked",
          asker: "Quill",
          askerId: "quill",
          decider: "Priya Nair",
          deciderId: "priya",
          question:
            "I need the staging login before I can run the launch dry run.",
          minutes: 1440,
          age: "1 d",
        },
      },
    ),
    ...proposalGoals,
    {
      ...webinar,
      reason: "Ownership offer · Miles for you · 4 h",
      request: {
        id: "R-42",
        spaceId: "crew",
        goalKey: webinar.key,
        kind: "offer",
        asker: "Miles Carter",
        askerId: "miles",
        decider: reader,
        deciderId: world.me.personal,
        question: "Miles asks you to own Crew launch webinar",
        minutes: 240,
        age: "4 h",
      },
    },
  ];
}

function worldGoal(source: (typeof world.goals)[number]): FixtureGoal {
  const healthByState = {
    off: "Off track",
    risk: "At risk",
    on: "On track",
    achieved: undefined,
  } as const;
  return {
    id: source.id,
    key: source.key,
    title: source.name,
    reason: ("reason" in source ? source.reason : undefined) ?? source.name,
    health: healthByState[source.state],
    finished: source.state === "achieved" ? "Achieved" : undefined,
    finishedOn: "achievedOn" in source ? source.achievedOn : undefined,
    owner: source.owner,
    ownerId: source.ownerId,
    agent: source.agent,
    agentId: source.agentId,
    due: source.due,
    spend: source.budget?.used,
    budget: source.budget?.cap,
    checks: source.checks.map((item) => ({
      id: item.key,
      title: item.text,
      state: item.state === "says" ? "claimed" : item.state,
      finding: item.proof,
      summary: item.state === "passed" ? "Passed" : "Not checked yet",
      canCheck: true,
    })),
  };
}

function listFixtures(worst: boolean, state: string, spaceId: string) {
  if (state.startsWith("empty")) return [];
  if (spaceId !== "crew") {
    return world.goals
      .filter(({ space }) => space === spaceId)
      .map((source): FixtureGoal => {
        const goal = worldGoal(source);
        if (
          state !== "goal-achieved" ||
          source.space !== storyGoalConfirmation.spaceId ||
          source.key !== storyGoalConfirmation.goalKey
        )
          return goal;
        const preview = storyGoalConfirmation.confirmation.preview;
        return {
          ...goal,
          reason: storyGoalConfirmation.question,
          request: storyGoalConfirmation,
          checks: goal.checks.map((check) => {
            const checked = preview.checks.find(({ key }) => key === check.id);
            const firstEvidence = checked?.evidence[0];
            return checked
              ? {
                  ...check,
                  state: "passed",
                  summary: checked.state_line,
                  finding: firstEvidence?.label ?? check.finding,
                  proof: firstEvidence?.url
                    ? { label: firstEvidence.label, href: firstEvidence.url }
                    : check.proof,
                  by: { kind: "text", text: checked.source },
                }
              : check;
          }),
        };
      });
  }
  const sample = (["G-1", "G-4", "G-5"] as const).map((key) => goalRecord(key));
  if (state === "only-finished") return [...finished];
  if (state === "default" || state === "timeline") {
    const starts: Record<string, string> = {
      "G-1": "2026-11-02",
      "G-4": "2026-11-09",
      "G-5": "2026-11-16",
      "G-8": "2026-10-27",
      "G-10": "2026-11-10",
      "G-16": "2026-11-18",
      "G-301": "2026-11-24",
    };
    return [
      ...sample,
      ...healthExamples,
      passedTo,
      standing,
      ...finished,
      ...proposalGoals.slice(0, 1),
    ].map((goal) => ({
      ...goal,
      started: starts[goal.key],
      due: goal.key === "G-301" ? "2027-01-08" : goal.due,
    }));
  }
  if (state === "waiting-group")
    return [
      ...sample.slice(0, 2),
      ...waitingExamples(requiredFixture(sample[2], "waiting goal")),
    ];
  if (state === "all-health")
    return [...sample, ...healthExamples, passedTo, ...finished];
  if (state === "finished") return [...sample, passedTo, ...finished];
  if (state === "passed-to") return [...sample, passedTo];
  if (state === "new-unpursued" || state === "viewer-unpursued")
    return [...sample, newGoal];
  if (!worst) return sample;
  return [
    ...sample,
    ...Array.from({ length: 297 }, (_, index) =>
      fixture(
        "G-" + String(index + 20),
        index % 2
          ? "InternationalCustomerImplementationAndPartnerReadinessChecklist " +
              String(index + 1)
          : "Έλεγχος υλικών κυκλοφορίας και όρων ανά περιοχή " +
              String(index + 1),
        "Launch evidence received Nov 24",
        "María Alejandra von Überlingen-Fernández · Александра",
        1,
        {
          id: `gid-worst-${String(index + 1)}`,
          health: "On track",
          agent: "Harbor",
          agentId: "harbor",
          ownerId: `worst-owner-${String(index + 1)}`,
          due: "Dec 19",
        },
      ),
    ),
  ];
}

export function goalAddress(spaceId: string, key: string) {
  return routePath("goal", { namespace: world.org.slug, space: spaceId, key });
}

export function listGoalFixtures(
  state: string,
  canWrite: boolean,
  spaceId = "crew",
  currentReader = reader,
  currentReaderId?: string,
): GoalListGoal[] {
  const owners =
    state === "many-owners"
      ? [
          "Rosa",
          "Riley",
          "Sana",
          "Tobi",
          "Vivian",
          "Yara",
          "Zee",
          "Amara",
          "Inés",
          "Noor",
          "Mateo",
          "Nina",
          "Wes",
          "Omar",
          "Val",
        ].flatMap((first) =>
          [
            "García",
            "Park",
            "Lin",
            "Ferrer",
            "Morgan",
            "Patel",
            "Hughes",
            "Nguyen",
            "Kwan",
            "Ahmed",
            "Hale",
            "Singh",
            "Ng",
            "Moreau",
            "Costa",
            "Reed",
            "Tan",
            "Okafor",
            "Lee",
            "Khan",
          ].map((last) => `${first} ${last}`),
        )
      : undefined;
  return listFixtures(
    state === "worst-case" || Boolean(owners),
    state,
    spaceId,
  ).map((goal, index) =>
    projectGoalFixture(
      owners?.[index] && goal.ownerId.startsWith("worst-owner-")
        ? { ...goal, owner: owners[index] }
        : goal,
      canWrite,
      spaceId,
      currentReader,
      currentReaderId,
    ),
  );
}

function projectGoalFixture(
  goal: FixtureGoal,

  canWrite: boolean,
  spaceId: string,
  currentReader: string,
  currentReaderId?: string,
): GoalListGoal {
  const worker = goal.agentId
    ? world.agents.find(({ id }) => id === goal.agentId)
    : undefined;
  const readerId = currentReaderId;
  return {
    ...goal,
    id: goal.id,
    reason:
      goal.request?.kind === "proposal" &&
      readerId &&
      goal.request.deciderId === readerId
        ? `Proposed by ${goal.request.asker} for you · ${goal.request.age}`
        : goal.reason,
    href: goalAddress(spaceId, goal.key),
    spaceId,
    ownerId: goal.ownerId,
    checks: goal.checks.map((check) => ({
      ...check,
      state: goal.health === "Proposed" ? "proposed" : check.state,
      canCheck:
        canWrite &&
        !goal.finished &&
        goal.health !== "Proposed" &&
        check.canCheck !== false,
      mayDecide:
        canWrite && (!check.decider || check.decider === currentReader),
    })),
    agent: worker
      ? { ...worker, id: goal.agentId, sponsor: worker.sponsor }
      : undefined,
    mayCheck: canWrite,
    prompt: canWrite ? goal.prompt : undefined,
    request: goal.request && {
      ...goal.request,
      spaceId,
      goalKey: goal.key,
      goalId: goal.id,
      mayDecide:
        canWrite &&
        Boolean(
          readerId &&
          goal.request.deciderId &&
          goal.request.deciderId === readerId,
        ),
    },
  };
}

export function reservedGoalKeys(spaceId: string) {
  const keys = new Set(
    world.goals.filter(({ space }) => space === spaceId).map(({ key }) => key),
  );
  if (spaceId === "crew") {
    keys.add(tokenFindingGoal.key);
    keys.add(notInForceGoal.key);
    for (const proposal of proposalGoals) keys.add(proposal.key);
  }
  return keys;
}

export function addressedGoal(
  href: string,

  mayCheck: boolean,
  currentReader: string,
  state = "default",
  currentReaderId?: string,
): GoalListGoal | undefined {
  const route = matchRoute(new URL(href, sampleBases.web).pathname);
  if (route?.id !== "goal" || route.params.namespace !== world.org.slug) return;
  const { space, key } = route.params;
  if (!space || !key) return undefined;
  const listed = listGoalFixtures(
    state,
    mayCheck,
    space,
    currentReader,
    currentReaderId,
  ).find((item) => item.key === key);
  if (listed) return listed;
  if (space === "crew") {
    const fixture = [tokenFindingGoal, notInForceGoal, ...proposalGoals].find(
      (goal) => goal.key === key,
    );
    if (fixture)
      return projectGoalFixture(
        fixture,

        mayCheck,
        space,
        currentReader,
        currentReaderId,
      );
  }
  const source = world.goals.find(
    (item) => item.key === key && item.space === space,
  );
  if (!source) return undefined;
  const goal = projectGoalFixture(
    worldGoal(source),
    mayCheck,
    space,
    currentReader,
    currentReaderId,
  );
  return {
    ...goal,
    checks: goal.checks.map((check) => ({
      ...check,
      canCheck: mayCheck && !goal.finished && check.canCheck !== false,
      mayDecide:
        mayCheck && (!check.decider || check.decider === currentReader),
    })),
    href: goalAddress(space, key),
    mayCheck,
  };
}
