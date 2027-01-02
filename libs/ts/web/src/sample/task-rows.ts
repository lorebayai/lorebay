import { routePath } from "../routes";
import type {
  Ask,
  Fact,
  Scene,
  Tested,
} from "../views/spaces/tasks/task-page/model";
import { world } from "@lorebay/ui/story-data";
import { taskShortLink } from "./task-address";

export const headline =
  "The FAQ and both launch emails match the Crew plan sheet.";
export const supportMacrosHeadline = "Drafted the first support replies";
export const question =
  "Check answers 4 and 9 against the plan sheet before support uses them.";
export const confidence = {
  level: "Medium confidence",
  words: "Answer 9 depends on the phone-support change.",
};

export const firstReturn = {
  who: "Priya Nair",
  version: 1,
  when: "Nov 20",
  at: "2026-11-20T13:02:00+01:00",
  words: "Answer 4 still says 20 users.",
  channel: "on the web",
  tag: "Needs evidence",
};

export const supportHandoverReturn = {
  who: "Priya Nair",
  version: 2,
  at: "2026-11-22T09:08:00Z",
  when: "Nov 22",
  time: "9:08 AM",
  words: "Please add the weekend contact.",
  channel: "on the web",
};

export const secondReturn = {
  who: "Elena Ortiz",
  version: 2,
  when: "today",
  words:
    "Link the plan sheet from answer 9, so support can show where it says Fleet only.",
  channel: "on the web",
  tag: "Needs evidence",
};

export const tested: Tested[] = [
  {
    id: "V-2",
    title: "Every link opens",
    state: "claimed",
    who: "Harbor",
    when: "says it passes",
    whenKind: "claimed_pass",
    words: "All four links opened on Nov 24.",
    evidence: "link-check.txt",
  },
  { id: "V-3", title: "Reads clearly to a dispatcher", state: "unchecked" },
  {
    id: "V-1",
    title: "Plan limits match the plan sheet",
    state: "passed",
    who: "Priya Nair",
    when: "Nov 24, 10:41 AM",
    words: "Users and phone support both match.",
    evidence: "plan-sheet-check.csv",
  },
];

export const nextStep = "Publish to the help center’s Plans section.";
export const decisions = [
  "Take every limit from the plan sheet, not the pricing page.",
  "Say “phone support comes with Fleet” in the same words everywhere.",
  "Leave prices out until the pricing page is right.",
];
export const deadEnd =
  "Started from the pricing page. It disagrees with the plan sheet.";
export const otherNote =
  "The launch email gives the user limit too. Publish both together.";

const goal: Fact = {
  id: "goal",
  label: "Goal",
  value: "Crew launch",
  href: routePath("goal", {
    namespace: "rowanfield",
    space: "crew",
    key: "G-1",
  }),
  figure: "off",
};
const stories: Fact = {
  id: "goal",
  label: "Goal",
  value: "Q4 customer stories",
  href: routePath("goal", {
    namespace: "rowanfield",
    space: "research",
    key: "G-2",
  }),
  figure: "on",
};
const agentHarness = (name: string) =>
  world.agents.find((agent) => agent.name === name)?.harness;
const spaceName = (id: string) =>
  world.spaces.find((space) => space.id === id)?.name;

const harbor: Fact = {
  id: "agent",
  label: "Agent",
  value: "Harbor",
  who: "Harbor",
  harness: agentHarness("Harbor"),
};

export const review: Ask = {
  taskId: "T-19",
  spaceId: "crew",
  id: "review",
  kind: "verdict",
  who: "Harbor",
  harness: agentHarness("Harbor"),
  verb: "asks",
  age: "1 day",
  title: question,
  short: "Check answers 4 and 9",
  act: "Review",
};

const launchRequest = world.requests.find(({ id }) => id === "r14");
if (!launchRequest) throw new Error("Missing the launch schedule fixture");

const sendDate: Ask = {
  taskId: "T-22",
  spaceId: "crew",
  id: "R-32",
  recordId: "request-demo-launch-send-date",
  askerId: "harbor",
  answererId: "elena",
  kind: "answer",
  who: "Harbor",
  harness: agentHarness("Harbor"),
  verb: "asks",
  age: "14 h",
  title: launchRequest.q,
  answerer: "Elena Ortiz",
  meanwhile: launchRequest.meanwhile,
  fallback: launchRequest.fallback,
  short: "Harbor needs a send date",
  act: "Answer",
  version: 1,
  options: [
    { id: "2", label: "Dec 12", recommended: true },
    { id: "1", label: "Dec 10" },
  ],
};

export const nextAsk: Ask = {
  ...sendDate,
  id: "next",
  recordId: undefined,
  from: {
    title: "Launch email schedule",
    href: routePath("task", {
      namespace: "rowanfield",
      space: "crew",
      key: "T-22",
    }),
  },
};

const result: Scene = {
  id: "T-19",
  spaceId: "crew",
  kind: "result",
  key: "T-19",
  title: "Crew FAQ and emails",
  space: "crew",
  spaceName: spaceName("crew"),
  viewer: "Elena Ortiz",
  agent: "Harbor",
  sponsor: "Miles Carter",
  headline,
  tone: "wait",
  status: "to review",
  word: "To review",
  why: `Harbor says “${headline}”`,
  facts: [
    goal,
    {
      id: "version",
      label: "Version",
      value: "2",
      sub: "1 returned",
      figure: "versions",
    },
    harbor,
  ],
  ask: review,
  comments: 2,
};

export const scenes = {
  review: result,
  changes: result,
  accepted: result,
  panel: result,
  returned: {
    ...result,
    viewer: "Miles Carter",
    tone: "risk",
    status: "returned",
    word: "Returned",
    why: "Elena Ortiz needs evidence for answer 9",
    settledAge: "10 min",
    facts: [
      goal,
      {
        id: "version",
        label: "Version",
        value: "2",
        sub: "Both returned",
        figure: "versions",
      },
      harbor,
    ],
    ask: {
      taskId: "T-19",
      spaceId: "crew",
      id: "retry",
      kind: "prompt",
      who: "Elena Ortiz",
      verb: "asked for changes",
      age: "10 min",
      title: "Start version 3 with Harbor",
      short: "Start version 3",
      act: "Start",
      prompt: {
        button: "Copy a prompt for Harbor",
        text: `Take the next attempt on T-19: ${taskShortLink("T-19")}`,
        hint: "Paste it in your Harbor chat. Harbor gets Elena’s words with it.",
      },
    },
  },
  waiting: {
    id: "T-22",
    spaceId: "crew",
    kind: "now",
    key: "T-22",
    title: "Launch email schedule",
    space: "crew",
    spaceName: spaceName("crew"),
    viewer: "Elena Ortiz",
    agent: "Harbor",
    sponsor: "Miles Carter",
    tone: "wait",
    status: "waiting",
    word: "Waiting",
    why: "Harbor needs a send date",
    facts: [goal, harbor],
    ask: sendDate,
    comments: 0,
  },
  other: {
    id: "T-48",
    spaceId: "research",
    kind: "now",
    key: "T-48",
    title: "Book story review calls",
    space: "research",
    spaceName: spaceName("research"),
    viewer: "Elena Ortiz",
    agent: "Harbor",
    sponsor: "Miles Carter",
    tone: "wait",
    status: "waiting",
    word: "Waiting on Miles",
    face: "Miles Carter",
    why: "R-23 · Question · Asked 3 hours ago",
    facts: [stories, harbor],
    ask: {
      taskId: "T-48",
      spaceId: "research",
      id: "story-order",
      kind: "answer",
      who: "Harbor",
      harness: agentHarness("Harbor"),
      verb: "asks",
      age: "3 h",
      title: "Which customers go first?",
      short: "Which customers go first?",
      act: "Answer",
      answerer: "Miles Carter",
      options: [
        {
          id: "shortlist",
          label: "Start with customers who have cleared their stories",
        },
        { id: "oldest", label: "Start with the earliest interviews" },
      ],
      meanwhile: "Drafting the call notes.",
      fallback: "I’ll leave the call order open until you answer.",
    },
    comments: 1,
  },
  working: {
    id: "T-47",
    spaceId: "research",
    kind: "now",
    key: "T-47",
    title: "Interview follow‑up emails",
    space: "research",
    spaceName: spaceName("research"),
    viewer: "Elena Ortiz",
    agent: "Harbor",
    sponsor: "Miles Carter",
    tone: "live",
    status: "working",
    word: "Working",
    why: "Updated 20 min ago",
    facts: [stories, harbor],
    comments: 0,
  },
  failed: {
    id: "T-29",
    spaceId: "crew",
    kind: "failed",
    key: "T-29",
    title: "Crew launch preview",
    space: "crew",
    spaceName: spaceName("crew"),
    viewer: "Miles Carter",
    agent: "Harbor",
    sponsor: "Miles Carter",
    tone: "off",
    status: "failed",
    word: "Failed",
    why: "Ended on Nov 24",
    settledAge: "1 day",
    facts: [
      {
        id: "started",
        label: "Started",
        value: "Nov 23",
        sub: "Ran for 1 day",
        figure: "day",
      },
      harbor,
    ],
    ask: {
      taskId: "T-29",
      spaceId: "crew",
      id: "fix",
      kind: "prompt",
      who: "Harbor",
      verb: "needs a file",
      age: "1 day",
      title: "Share the deck, then start again",
      short: "Harbor needs the deck",
      act: "Copy prompt",
      prompt: {
        button: "Copy prompt",
        text: "",
        hint: "Paste it in your Harbor chat.",
      },
    },
    comments: 0,
  },
  delivered: {
    id: "T-51",
    spaceId: "crew",
    kind: "delivered",
    key: "T-51",
    title: "Launch week summary",
    space: "crew",
    spaceName: spaceName("crew"),
    viewer: "Elena Ortiz",
    agent: "Lark",
    sponsor: "Elena Ortiz",
    headline:
      "The launch summary records what moved, what is stuck and what Elena can do next.",
    tone: "sent",
    status: "delivered",
    word: "Done",
    why: "To you",
    facts: [
      goal,
      {
        id: "agent",
        label: "Agent",
        value: "Lark",
        who: "Lark",
        harness: agentHarness("Lark"),
      },
    ],
    comments: 0,
  },
  planned: {
    id: "T-45",
    spaceId: "ops",
    kind: "planned",
    key: "T-45",
    title: "Supplier list",
    space: "ops",
    spaceName: spaceName("ops"),
    viewer: "Elena Ortiz",
    agent: "Scout",
    sponsor: "Alex Novak",
    status: "planned",
    tone: "quiet",
    word: "Planned",
    why: "Starts Monday",
    facts: [
      { id: "starts", label: "Starts", value: "Monday", figure: "day" },
      {
        id: "agent",
        label: "Agent",
        value: "Scout",
        who: "Scout",
        harness: agentHarness("Scout"),
      },
    ],
    comments: 0,
  },
} satisfies Record<string, Scene>;

const longName = "Harbor for marketing operations and customer support";

const longHeadline = `${headline} It also covers the user limit for teams that move from Starter in the middle of a billing period, the phone-support rule for teams that share a Fleet account, the words support uses for both, and the order in which each help center article changes, so nobody reads an old limit beside a new one while the pages are being published by section.`;

export function worstCase(scene: Scene): Scene {
  return {
    ...scene,
    sponsor: "Wilhelmina Featherstonehaugh-Montgomery",
    headline: scene.headline && longHeadline,
    title:
      "Crew FAQ, launch emails and help center articles for Donaudampfschifffahrtsgesellschaft accounts in Команда Роуэнфилд",
    why:
      scene.kind === "result"
        ? `Harbor says “${longHeadline}”`
        : `${scene.why}, because the person who can decide has not been reached since Friday afternoon`,
    facts: scene.facts.map((fact) =>
      fact.id === "goal"
        ? {
            ...fact,
            value: "Launch the Crew in every region with support ready",
          }
        : fact,
    ),
    ask: scene.ask && {
      ...scene.ask,
      name: longName,
      title: `${scene.ask.title} Tell the support leads in all four regions which answer they may use in the meantime.`,
      options: scene.ask.options?.map((option) => ({
        ...option,
        label: option.recommended
          ? `${option.label}, after the pricing page and every help center article are corrected`
          : option.label,
      })),
    },
  };
}

export const manyTested: Tested[] = [
  ...tested,
  ...Array.from({ length: 37 }, (_, index): Tested => ({
    id: `V-${String(index + 4)}`,
    title: `Help center article ${String(index + 1)} says the same user limit and phone-support rule as the plan sheet`,
    state:
      index % 5 === 0 ? "passed" : index % 3 === 0 ? "claimed" : "unchecked",
    who:
      index % 5 === 0 ? "Priya Nair" : index % 3 === 0 ? "Harbor" : undefined,
    when:
      index % 5 === 0
        ? "Nov 24"
        : index % 3 === 0
          ? "says it passes"
          : undefined,
    whenKind:
      index % 5 === 0
        ? undefined
        : index % 3 === 0
          ? "claimed_pass"
          : undefined,
  })),
];

export const fourteenTestedWithFailure: Tested[] = Array.from(
  { length: 14 },
  (_, index): Tested => {
    const number = index + 1;
    const failed = number === 12;
    return {
      id: `V-${String(number)}`,
      title: `Help center article ${String(number)} matches the Crew plan sheet`,
      state: failed ? "failed" : "claimed",
      who: "Harbor",
      when: failed ? "failed" : "says it passes",
      whenKind: failed ? undefined : "claimed_pass",
      words: failed
        ? "Article 12 still lists the old user cap."
        : "Matches the current plan sheet.",
    };
  },
);
