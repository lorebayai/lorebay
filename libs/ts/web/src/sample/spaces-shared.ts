import { routePath } from "../routes";
import { requiredFixture } from "./required-fixture";
import { agent, person, world } from "@lorebay/ui/story-data";
import type { ChapterActor } from "../views/spaces/goals/goal-page/goal-history-view";
import type { SpaceNoticeData } from "../views/spaces/spaces/space-notice";
import type { FileThumbnailPreview } from "@lorebay/ui/file-thumbnail";
import { supportHandoverReturn } from "./task-rows";

export const crewAddress = routePath("space", {
  namespace: "rowanfield",
  space: "crew",
});
export const spacesAddress = routePath("namespace", {
  namespace: world.org.slug,
});
export function spaceStoryViewer(state: string) {
  const id = state.endsWith("viewer")
    ? "dana"
    : state === "admin"
      ? "alex"
      : "elena";
  const actor = requiredFixture(person(id), id);
  return { name: actor.name, email: actor.email, initial: actor.initial };
}

export function spaceActor(name: string, person = false): ChapterActor {
  const tool = person ? undefined : agent(name);
  return tool
    ? {
        kind: "agent",
        agent: {
          name,
          letter: Array.from(name)[0],
          harness: tool.harness,
          tone: `tint-${String(tool.tint)}` as "tint-1" | "tint-2" | "tint-3",
        },
      }
    : { kind: "person", person: { name, initial: Array.from(name)[0] ?? "" } };
}

export function sampleSpaceNotice(
  state: string,
  { retry, recovered }: { retry: () => void; recovered: boolean },
): SpaceNoticeData | undefined {
  if (state === "offline" && !recovered)
    return { kind: "offline", onRetry: retry };
}

export function addressState(state: string) {
  if (state === "loading") return "loading";
  if (state === "not-found" || state === "deleted") return "unknown";
  if (state === "no-access") return "no-access";
  return "ready";
}

type Event = {
  time: string;
  author: string;
  person?: boolean;
  text: string;
  quote?: string;
  version?: number;
};
export function historyEventId(chapter: string, time: string) {
  return (
    chapter +
    "-" +
    time
      .toLowerCase()
      .replace(/[^a-z0-9]+/gu, "-")
      .replace(/-$/u, "")
  );
}
type Chapter = {
  id: string;
  month: string;
  dates: string;
  title: string;
  author: string;
  summary: string;
  events: readonly Event[];
  result?: {
    id: string;
    title: string;
    kind: "document" | "sheet" | "deck";
    version: number;
  };
};

const launch: readonly Chapter[] = [
  {
    id: "chapter-4",
    month: "November",
    dates: "Nov 21–25",
    title: "Crew FAQ and emails are ready for review",
    author: "Quill",
    summary: "1 result, 1 check",
    result: { id: "faq", title: "Crew FAQ", kind: "document", version: 2 },
    events: [
      {
        time: "Nov 25 · 9:15 AM",
        author: "Harbor",
        text: "Delivered Crew FAQ and emails, version 2",
        quote: "The FAQ and both launch emails match the Crew plan sheet.",
      },
      {
        time: "Nov 24 · 2:30 PM",
        author: "Quill",
        text: "Moved the plan sheet check ahead of the launch email",
      },
      {
        time: "Nov 21 · 10:00 AM",
        author: "Elena Ortiz",
        person: true,
        text: "Approved the plan and checks on the web",
        version: 3,
      },
    ],
  },
  {
    id: "chapter-3",
    month: "November",
    dates: "Nov 17–20",
    title: "The user limit and phone support differ from the sheet",
    author: "Quill",
    summary: "2 decisions, 1 dead end",
    events: [
      {
        time: "Nov 20 · 3:00 PM",
        author: "Priya Nair",
        person: true,
        text: "Checked “Plan limits match the shipped plan sheet” and found a difference",
        quote: "The user limit and phone support differ from the sheet.",
      },
      {
        time: "Nov 19 · 10:10 AM",
        author: "Harbor",
        text: "Ended the Fleet-only rewrite",
        quote: "The Crew email still needs the actual user limit.",
      },
      {
        time: "Nov 17 · 9:00 AM",
        author: "Elena Ortiz",
        person: true,
        text: "Approved the revised check wording on the web",
        version: 2,
      },
    ],
  },
  {
    id: "chapter-2",
    month: "November",
    dates: "Nov 11–16",
    title: "Pricing page is live. The trial email is with support.",
    author: "Quill",
    summary: "1 result, 2 decisions",
    result: { id: "plan", title: "Plan limits", kind: "sheet", version: 2 },
    events: [
      {
        time: "Nov 16 · 3:11 PM",
        author: "Quill",
        text: "Delivered the plan sheet and asked Miles to read it",
      },
      {
        time: "Nov 14 · 11:40 AM",
        author: "Miles Carter",
        person: true,
        text: "Accepted the plan sheet, version 2",
      },
    ],
  },
  {
    id: "chapter-1",
    month: "November",
    dates: "Nov 3–10",
    title: "The launch starts with three checks",
    author: "Quill",
    summary: "2 decisions, 1 dead end",
    events: [
      {
        time: "Nov 3 · 9:00 AM",
        author: "Elena Ortiz",
        person: true,
        text: "Set the goal, the three checks and Dec 10 as the due date",
        version: 1,
      },
      {
        time: "Nov 3 · 9:08 AM",
        author: "Quill",
        text: "Started working on the launch plan",
      },
    ],
  },
];
const finished: readonly Chapter[] = [
  {
    id: "chapter-2",
    month: "November",
    dates: "Nov 18–25",
    title: "All twelve interviews are in",
    author: "Scout",
    summary: "1 result, 1 decision",
    result: {
      id: "notes",
      kind: "document",
      title: "Interview notes",
      version: 2,
    },
    events: [
      {
        time: "Nov 25 · 11:00 AM",
        author: "Miles Carter",
        person: true,
        text: "Confirmed the goal achieved on the web",
      },
      {
        time: "Nov 24 · 3:25 PM",
        author: "Scout",
        text: "Delivered the interview notes, version 2",
      },
    ],
  },
  {
    id: "chapter-1",
    month: "November",
    dates: "Nov 5–17",
    title: "Dispatch teams go first",
    author: "Scout",
    summary: "1 decision",
    events: [
      {
        time: "Nov 5 · 9:00 AM",
        author: "Miles Carter",
        person: true,
        text: "Approved the interview plan",
        version: 1,
      },
    ],
  },
];
const longTitles = [
  "The regions now use one launch checklist",
  "Уточнили план перехода и обучения выездных сотрудников",
  "اعتمدنا نتائج مراجعة خطة إطلاق فريق الخدمة الميدانية",
  "Kundendienstvereinbarungsdokumentationsfreigabe steht fest",
];
const months = [
  "October",
  "September",
  "August",
  "July",
  "June",
  "May",
  "April",
];
const timeLabels = ["Oct", "Sep", "Aug", "Jul", "Jun", "May", "Apr"];
const extended: Chapter[] = [
  ...launch,
  ...Array.from({ length: 26 }, (_, index) => {
    const monthIndex = Math.floor(index / 4);
    const label = timeLabels[monthIndex] ?? "Apr";
    const day = 26 - (index % 4) * 7;
    const chapter = 30 - index;
    return {
      id: `older-${String(chapter)}`,
      month: months[monthIndex] ?? "April",
      dates: `${label} ${String(Math.max(1, day - 6))}–${String(day)}`,
      title: requiredFixture(
        longTitles[index % longTitles.length],
        "chapter title",
      ),
      author: index % 2 ? "Quill" : "Harbor",
      summary: index % 2 ? "1 decision" : "2 decisions, 1 dead end",
      events: [
        {
          time: `${label} ${String(day)} · 9:15 AM`,
          author: "Alexandria-Cassandra Montemayor-Worthington",
          person: true,
          text: "Approved the chapter’s revised terms on the web",
          version: chapter,
        },
      ],
    };
  }),
];

export function historySample(state: string) {
  const done = state === "finished";
  const standing = state === "standing-goal";
  const dropped = state === "dropped-goal";
  const long = state === "long-history" || standing || state === "worst-case";
  return {
    title: done
      ? "Customer interview round"
      : standing
        ? "Weekly launch readiness"
        : "Crew launch",
    status: done
      ? { label: "Achieved", tone: "on" as const }
      : {
          label: dropped ? "Dropped" : standing ? "Repeating" : "Off track",
          tone: dropped || standing ? ("neutral" as const) : ("off" as const),
        },
    goalHref: done
      ? routePath("goal", {
          namespace: "rowanfield",
          space: "research",
          key: "G-3",
        })
      : crewAddress + "/goals/G-1",
    spaceId: done ? "research" : "crew",
    chapters:
      state === "empty"
        ? []
        : done
          ? finished
          : long
            ? extended
            : state === "one-chapter"
              ? launch.slice(-1)
              : launch,
  } as const;
}

type CoverItem = {
  id: string;
  title: string;
  kind: "document" | "email" | "sheet" | "deck" | "link";
  version?: number;
  detail?: string;
  preview?: FileThumbnailPreview;
  state?: string;
};
export const streamSpaces = {
  crew: "Crew launch",
  ops: "Ops & support",
  research: "Customer research",
};
export type SpaceId = keyof typeof streamSpaces;
export const kinds = [
  "Goal updates",
  "Results",
  "Requests",
  "Knowledge",
  "Member and work changes",
];
export type Change = {
  kind: string;
  author: string;
  person?: boolean;
  text: string;
  status?: string;
  href?: string;
  quote?: string;
};
export type StreamCard = {
  id: string;
  space: SpaceId;
  title: string;
  key?: string;
  href: string;
  date: string;
  time: string;
  at?: string;
  author: string;
  person?: boolean;
  headline?: string;
  summary?: string;
  status?: string;
  reason?: string;
  claimedHealth?: string;
  checks?: string[];
  changes: readonly Change[];
  covers?: readonly CoverItem[];
  folded?: { changes: readonly Change[] };
  reading?: { label: string; changes: readonly Change[] };
  waits?: boolean;
  seen?: boolean;
  pending?: boolean;
};
const crew = routePath("space", { namespace: "rowanfield", space: "crew" });
const research = routePath("space", {
  namespace: "rowanfield",
  space: "research",
});
const ops = routePath("space", { namespace: "rowanfield", space: "ops" });
export const cards: readonly StreamCard[] = [
  {
    id: "crew-1",
    space: "crew",
    title: "Crew launch",
    key: "G-1",
    href: crew + "/goals/G-1",
    date: "Today",
    time: "25 min ago",
    author: "Quill",
    headline:
      "The FAQ matches the new user limit. The plan sheet check is next.",
    status: "Off track",
    reason: "Check failed Nov 20",
    claimedHealth: "says on track",
    checks: ["failed", "claimed", "pending"],
    waits: true,
    changes: [
      {
        kind: "Goal updates",
        author: "Quill",
        text: "Checkout load time · 115 ms · at most 120 ms",
        status: "Reported",
      },
      {
        kind: "Requests",
        author: "Quill",
        text: "Can I use the Crew Rule as written in the launch FAQ?",
        status: "Waiting on you",
        href: crew + "/tasks/T-19?request=R-31",
      },
    ],
    covers: [
      {
        id: "faq",
        kind: "document",
        title: "Crew FAQ",
        version: 2,
        detail: "Version 2 · To review",
      },
      {
        id: "launch",
        kind: "email",
        title: "Launch email",
        version: 2,
        detail: "Version 2",
      },
    ],
    folded: {
      changes: [
        {
          kind: "Results",
          author: "Harbor",
          text: "Delivered Crew FAQ and emails",
          status: "To review",
          href: crew + "/tasks/T-19?view=review",
        },
        {
          kind: "Results",
          author: "Harbor",
          text: "Launch email schedule · replaced an earlier version",
          status: "Delivered",
          href: crew + "/tasks/T-22",
        },
        {
          kind: "Knowledge",
          author: "Priya Nair",
          person: true,
          text: "Rules › Crew limits · from Crew FAQ and emails",
          status: "Approved",
          href: crew + "/knowledge/crew-limits",
        },
      ],
    },
    reading: {
      label: "Checkout load time",
      changes: [
        {
          kind: "Goal updates",
          author: "Quill",
          text: "115 ms · Nov 25",
          status: "Reported",
        },
        {
          kind: "Goal updates",
          author: "Priya Nair",
          person: true,
          text: "116 ms · Nov 24",
          status: "Checked",
        },
        {
          kind: "Goal updates",
          author: "Quill",
          text: "122 ms · Nov 23",
          status: "Reported",
        },
      ],
    },
  },
  {
    id: "crew-2",
    space: "crew",
    title: "Launch email schedule",
    key: "T-22",
    href: crew + "/tasks/T-22",
    date: "Today",
    time: "2 h ago",
    author: "Harbor",
    headline:
      "The Crew email is ready. I’m holding the send until you pick a day.",
    changes: [
      {
        kind: "Requests",
        author: "Harbor",
        text: "Send on Dec 10 or Dec 12?",
        status: "Waiting on you",
        href: crew + "/tasks/T-22?request=R-32",
      },
      {
        kind: "Member and work changes",
        author: "Harbor",
        text: "Watch Launch email schedule",
        status: "Live",
        href: crew + "/tasks/T-22/live",
      },
    ],
    waits: true,
  },
  {
    id: "research-1",
    space: "research",
    title: "Customer interview round",
    key: "G-3",
    href: research + "/goals/G-3",
    date: "Today",
    time: "3 h ago",
    author: "Miles Carter",
    person: true,
    headline:
      "All twelve interviews are in. We have enough to choose the next topic.",
    status: "Achieved",
    checks: ["passed", "passed", "passed"],
    changes: [
      {
        kind: "Goal updates",
        author: "Miles Carter",
        person: true,
        text: "Confirmed the goal achieved",
        status: "Achieved",
      },
      {
        kind: "Results",
        author: "Scout",
        text: "Interview notes and themes",
        status: "Accepted",
        href: research + "/tasks/T-11",
      },
    ],
    covers: [
      {
        id: "notes",
        title: "Interview notes",
        kind: "document",
        version: 2,
        detail: "Version 2 · Accepted",
      },
    ],
  },
  {
    id: "ops-1",
    space: "ops",
    title: "Ops & support",
    href: ops + "/members",
    date: "Yesterday",
    time: "4:12 PM",
    author: "Cedar",
    changes: [
      {
        kind: "Member and work changes",
        author: "Cedar",
        text: "Cedar joined Ops & support",
        status: "Joined",
      },
    ],
  },
  {
    id: "crew-3",
    space: "crew",
    title: "Crew pricing page",
    key: "G-4",
    href: crew + "/goals/G-4",
    date: "Yesterday",
    time: "2:30 PM",
    author: "Lark",
    headline: "The plan table is in. I’ll check its mobile wording next.",
    status: "At risk",
    reason: "Review requested Nov 24",
    checks: ["passed", "passed", "pending", "pending", "pending"],
    changes: [
      {
        kind: "Goal updates",
        author: "Lark",
        text: "Plan changed · +1 · 1 moved · 1 dropped",
        quote: "The new limit needs its own check.",
      },
    ],
  },
  {
    id: "crew-4",
    space: "crew",
    title: "Support handover",
    key: "T-74",
    href: crew + "/tasks/T-74",
    date: supportHandoverReturn.when,
    time: supportHandoverReturn.time,
    author: "Moss",
    seen: true,
    changes: [
      {
        kind: "Results",
        author: supportHandoverReturn.who,
        person: true,
        text: "Returned the handover",
        quote: supportHandoverReturn.words,
        status: "Returned",
      },
    ],
  },
  {
    id: "ops-2",
    space: "ops",
    title: "Supplier receipts",
    key: "T-54",
    href: ops + "/tasks/T-54",
    date: "Nov 20",
    time: "11:15 AM",
    at: "2026-11-20T11:15:00Z",
    author: "Cedar",
    seen: true,
    changes: [
      {
        kind: "Results",
        author: "Cedar",
        text: "Supplier receipts ended",
        quote: "Couldn’t open the supplier’s receipt.",
        status: "Failed",
      },
      {
        kind: "Results",
        author: "Cedar",
        text: "Canceled the earlier duplicate",
        quote: "The same receipt is already in the result.",
        status: "Canceled",
      },
    ],
  },
  {
    id: "crew-5",
    space: "crew",
    title: "Crew launch",
    key: "G-1",
    href: crew + "/goals/G-1",
    date: "Nov 19",
    time: "11:15 AM",
    author: "Quill",
    seen: true,
    status: "Update missing",
    reason: "No goal update since Nov 12. 3 results since.",
    checks: ["passed", "pending", "pending"],
    changes: [
      {
        kind: "Requests",
        author: "Elena Ortiz",
        person: true,
        text: "Approved Terms, version 2",
        status: "Approved",
      },
    ],
  },
  {
    id: "ops-new",
    space: "ops",
    title: "Ops & support",
    href: ops + "/members",
    date: "Today",
    time: "Just now",
    author: "Priya Nair",
    person: true,
    pending: true,
    changes: [
      {
        kind: "Member and work changes",
        author: "Priya Nair",
        person: true,
        text: "Priya Nair joined Ops & support",
        status: "Joined",
      },
    ],
  },
  {
    id: "crew-new",
    space: "crew",
    title: "Crew launch",
    key: "G-1",
    href: crew + "/goals/G-1",
    date: "Today",
    time: "Just now",
    author: "Quill",
    pending: true,
    headline: "The new plan sheet is ready for a check.",
    status: "Off track",
    reason: "A check failed Nov 20",
    checks: ["failed", "claimed", "pending"],
    changes: [
      {
        kind: "Goal updates",
        author: "Quill",
        text: "The plan sheet changed",
        status: "New",
      },
    ],
  },
  {
    id: "research-new",
    space: "research",
    title: "Customer research",
    href: research + "/knowledge",
    date: "Today",
    time: "Just now",
    author: "Miles Carter",
    person: true,
    pending: true,
    changes: [
      {
        kind: "Knowledge",
        author: "Miles Carter",
        person: true,
        text: "Customers › Interview prompts",
        status: "Published",
      },
    ],
  },
];

const long = [
  "Собрать результаты исследования клиентов и интервью с выездными командами",
  "إطلاق خدمة الجدولة الميدانية ومراجعة نتائج العملاء",
  "Kundendienstvereinbarungsdokumentationsfreigabe",
];
export const stressCards: StreamCard[] = Array.from({ length: 100 }, (_, i) => {
  const source = requiredFixture(cards[i % 5], "Feed card");
  return {
    ...source,
    id: "change-group-" + String(i),
    space: i % 3 === 2 ? "ops" : "crew",
    title: requiredFixture(long[i % 3], "Feed title"),
    date: i < 50 ? "Today" : "Yesterday",
    headline: undefined,
    covers: undefined,
    folded: undefined,
    reading: undefined,
    waits: false,
    seen: false,
    changes: [
      {
        kind: "Goal updates",
        author: source.author,
        text: "Goal update recorded",
        status: "Published",
      },
      {
        kind: "Requests",
        author: "Alexandria-Cassandra Montemayor-Worthington",
        person: true,
        text: "Approved Terms, version 2",
        status: "Approved",
      },
      {
        kind: "Results",
        author: source.author,
        text: "A new result is ready",
        status: "Delivered",
      },
    ],
  };
});

export function changeId(card: StreamCard, change: Change) {
  return `${card.id}:${change.kind}:${change.author}:${change.text}`;
}

export function cardChanges(card: StreamCard) {
  return [
    ...card.changes,
    ...(card.folded?.changes ?? []),
    ...(card.reading?.changes ?? []),
  ];
}

export function changesIn(card: StreamCard) {
  return [
    ...(card.headline ? [`${card.id}:headline`] : []),
    ...cardChanges(card).map((change) => changeId(card, change)),
  ];
}

export function hasUnseenChanges(card: StreamCard, seen: readonly string[]) {
  return !card.seen && changesIn(card).some((id) => !seen.includes(id));
}

export function foldedCounts(changes: readonly Change[]) {
  const nouns: Record<string, readonly [string, string]> = {
    "Goal updates": ["goal update", "goal updates"],
    Results: ["result", "results"],
    Requests: ["request", "requests"],
    Knowledge: ["Knowledge change", "Knowledge changes"],
    "Member and work changes": [
      "member and work change",
      "member and work changes",
    ],
  };
  const kinds = [...new Set(changes.map((change) => change.kind))];
  return kinds.map((kind) => {
    const count = changes.filter((change) => change.kind === kind).length;
    const options = nouns[kind] ?? ["change", "changes"];
    return { kind, count, label: options[count === 1 ? 0 : 1] };
  });
}

export function visibleCard(
  card: StreamCard,
  muted: readonly string[],
): StreamCard | undefined {
  const goalMuted = !!card.key && muted.includes(card.key);
  const authorMuted = muted.includes(card.author);
  const visible = (change: Change) =>
    change.status === "Waiting on you" ||
    (!goalMuted && !muted.includes(change.author));
  const changes = card.changes.filter(visible);
  const folded = card.folded?.changes.filter(visible) ?? [];
  const reading = card.reading?.changes.filter(visible) ?? [];
  const headline = goalMuted || authorMuted ? undefined : card.headline;
  if (!headline && !changes.length && !folded.length && !reading.length)
    return undefined;
  const covers =
    goalMuted ||
    authorMuted ||
    (card.folded && !folded.some((change) => change.kind === "Results"))
      ? undefined
      : card.covers;
  return {
    ...card,
    headline,
    changes,
    covers,
    folded: folded.length ? { changes: folded } : undefined,
    reading:
      reading.length && card.reading
        ? { ...card.reading, changes: reading }
        : undefined,
  };
}
