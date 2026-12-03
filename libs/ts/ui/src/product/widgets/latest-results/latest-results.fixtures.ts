import type { FileThumbnailPreview } from "../../files/file-thumbnail";
import { agent, person, space, world } from "../../story-data/world";
import type {
  LatestResult,
  LatestResultsHistoricalArrival,
  LatestResultsProps,
} from "./latest-results";

const tones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;

function required<T>(record: T | undefined): T {
  if (!record)
    throw new Error(
      "The results example requires a sample record for each reference.",
    );
  return record;
}

function sheet(rows: string, cols: string, ...cells: string[]) {
  return {
    kind: "sheet",
    rows,
    cols,
    cells: cells.map((row) => row.split("|")),
  } satisfies FileThumbnailPreview;
}

function markdown(head: string, ...lines: string[]) {
  return { kind: "md", head, lines } satisfies FileThumbnailPreview;
}

export const storyLatestResultPreviews: Readonly<
  Record<string, FileThumbnailPreview>
> = {
  "pricing-sheet.csv": sheet(
    "48",
    "6",
    "Plan|Month|Year",
    "Starter|$12|$120",
    "Team|$29|$290",
    "Business|$59|$590",
    "Student|$9|$90",
  ),
  "coupon-export.csv": sheet(
    "212",
    "4",
    "Code|Off|Uses",
    "WELCOME10|10%|412",
    "STUDENT20|20%|188",
    "BF2026|30%|96",
    "SPRING15|15%|61",
  ),
  "november-match.xlsx": sheet(
    "1,240",
    "9",
    "Vendor|Amount|PO",
    "Tidewater Print|$1,240.00|311",
    "Northwind Freight|$380.00|318",
    "Harbor Supply|$96.00|322",
    "Tide Paper|$214.50|324",
  ),
  "holiday-rota.xlsx": sheet(
    "5",
    "3",
    "Week|Lead|Backup",
    "Dec 1|Miles|Priya",
    "Dec 8|Priya|Elena",
    "Dec 15|Elena|Miles",
    "Dec 22|Miles|Priya",
  ),
  "queue-export.csv": sheet(
    "318",
    "7",
    "Ticket|Age|Tag",
    "#4821|2 d|refund",
    "#4830|1 d|size",
    "#4833|9 h|late",
    "#4840|3 h|damage",
  ),
  "refund-macro.md": markdown(
    "Refund macro",
    "Hi {name}, your refund for order {order} is on its way. It reaches your card in 3 to 5 days.",
  ),
  "support-macros.md": markdown(
    "Support macros",
    "1. Late delivery",
    "2. Wrong size",
    "3. Damaged item",
    "4. Refund status",
  ),
  "partner-call-script.md": markdown(
    "Partner call",
    "Thank them for joining. Walk through the Crew launch preview, then book the first review.",
  ),
  "interview-notes.md": markdown(
    "Second interviews",
    "Jordan: strong on tooling.",
    "Riley: send a work sample.",
  ),
  "sampled-replies.pdf": {
    kind: "pdf",
    draw: "doc",
    title: "Sampled replies",
    sub: "9 of 10 use the macro as written.",
  },
  "crew-faq.md": markdown("Crew FAQ", "Does Crew include phone support?"),
  "discount-rules.md": markdown("Discount rules", "One code per order."),
};

const org = world.org.name.toLowerCase();
const elena = required(person(world.me.name));
const reportDay = "2026-11-21";
const dayMs = 86_400_000;

type StoryReview =
  | { review: "to-review"; waitsOn: string }
  | { review: "accepted" | "returned"; reviewedBy: string; reviewedOn: string };

type StoryResultData = {
  taskKey: string;
  title: string;
  agent: string;
  goal: string;
  space?: string;
  file: string;
  kind: string;
  facts: string;
  age: string;
  ageMinutes: number;
} & StoryReview;

function storyResult(input: StoryResultData) {
  const { taskKey, file, kind, facts, ageMinutes, age } = input;
  const { name, tint, space: agentSpace } = required(agent(input.agent));
  const goal = world.goals.find(({ name }) => name === input.goal);
  const task = world.tasks.find(({ key }) => key === taskKey);
  const spaceId = task?.space ?? goal?.space ?? input.space ?? agentSpace;
  const { id, name: spaceName } = required(space(spaceId));
  const waitsOn =
    input.review === "to-review" ? required(person(input.waitsOn)) : undefined;
  const reviewedBy =
    input.review !== "to-review"
      ? required(person(input.reviewedBy))
      : undefined;

  return {
    id: taskKey,
    taskKey,
    title: task?.title ?? input.title,
    href: `/${org}/${id}/files?view=all&task=${taskKey}`,
    reviewHref: `/${org}/${id}/tasks/${taskKey}?view=review`,
    space: { id, name: spaceName },
    goal: goal?.name ?? input.goal,
    agent: { name, tone: tones[tint] },
    file: { name: file, kind, facts, preview: storyLatestResultPreviews[file] },
    review: input.review,
    waitsOn,
    waitsOnId: waitsOn?.id,
    reviewedBy,
    reviewedOn: input.review === "to-review" ? undefined : input.reviewedOn,
    age,
    ageMinutes,
    deliveredOn: new Date(
      Date.parse(reportDay) - Math.floor(ageMinutes / 1440) * dayMs,
    )
      .toISOString()
      .slice(0, 10),
  } satisfies LatestResult & {
    waitsOn?: { id: string; name: string };
    reviewedBy?: { id: string; name: string };
    reviewedOn?: string;
    reviewHref: string;
  };
}

export const storyLatestResults = [
  storyResult({
    taskKey: "T-44",
    title: "Merge discount rules",
    agent: "Quill",
    goal: "Crew pricing page",
    file: "pricing-sheet.csv",
    kind: "CSV",
    facts: "48 rows · 6 columns",
    review: "to-review",
    waitsOn: elena.name,
    age: "3 h",
    ageMinutes: 180,
  }),
  storyResult({
    taskKey: "T-43",
    title: "Refund macro",
    agent: "Harbor",
    goal: "Refund policy refresh",
    space: "ops",
    file: "refund-macro.md",
    kind: "Markdown",
    facts: "1 page",
    review: "to-review",
    waitsOn: elena.name,
    age: "8 h",
    ageMinutes: 480,
  }),
  storyResult({
    taskKey: "T-40",
    title: "New support macros",
    agent: "Tide",
    goal: "Refund policy refresh",
    space: "ops",
    file: "support-macros.md",
    kind: "Markdown",
    facts: "12 macros",
    review: "to-review",
    waitsOn: "Miles Carter",
    age: "1 d",
    ageMinutes: 1440,
  }),
  storyResult({
    taskKey: "T-39",
    title: "Coupon export",
    agent: "Quill",
    goal: "Crew pricing page",
    file: "coupon-export.csv",
    kind: "CSV",
    facts: "212 rows · 4 columns",
    review: "to-review",
    waitsOn: "Priya Nair",
    age: "1 d",
    ageMinutes: 1500,
  }),
  storyResult({
    taskKey: "T-37",
    title: "November invoice match",
    agent: "Scout",
    goal: "Vendor payments",
    file: "november-match.xlsx",
    kind: "Sheet",
    facts: "1,240 rows · 9 columns",
    review: "to-review",
    waitsOn: "Dana Brooks",
    age: "2 d",
    ageMinutes: 2880,
  }),
  storyResult({
    taskKey: "T-31",
    title: "Holiday support rota",
    agent: "Tide",
    goal: "Holiday support rota",
    space: "ops",
    file: "holiday-rota.xlsx",
    kind: "Sheet",
    facts: "6 people · 5 weeks",
    review: "accepted",
    reviewedBy: elena.name,
    reviewedOn: "Nov 19",
    age: "2 d",
    ageMinutes: 2900,
  }),
  storyResult({
    taskKey: "T-32",
    title: "Second interview notes",
    agent: "Tide",
    goal: "Customer interview round",
    file: "interview-notes.md",
    kind: "Markdown",
    facts: "3 interviews",
    review: "accepted",
    reviewedBy: elena.name,
    reviewedOn: "Nov 18",
    age: "3 d",
    ageMinutes: 4320,
  }),
  storyResult({
    taskKey: "T-34",
    title: "Refund macros in replies",
    agent: "Harbor",
    goal: "Refund policy refresh",
    space: "ops",
    file: "sampled-replies.pdf",
    kind: "PDF",
    facts: "10 replies",
    review: "accepted",
    reviewedBy: "Miles Carter",
    reviewedOn: "Nov 18",
    age: "3 d",
    ageMinutes: 4400,
  }),
  storyResult({
    taskKey: "T-33",
    title: "Queue cleanup",
    agent: "Harbor",
    goal: "Refund policy refresh",
    space: "ops",
    file: "queue-export.csv",
    kind: "CSV",
    facts: "318 rows · 7 columns",
    review: "accepted",
    reviewedBy: "Miles Carter",
    reviewedOn: "Nov 17",
    age: "4 d",
    ageMinutes: 5760,
  }),
  storyResult({
    taskKey: "T-19",
    title: "Crew FAQ and emails",
    agent: "Harbor",
    goal: "Crew launch",
    file: "crew-faq.md",
    kind: "Markdown",
    facts: "2 pages",
    review: "to-review",
    waitsOn: "Elena Ortiz",
    age: "1 d",
    ageMinutes: 1440,
  }),
  storyResult({
    taskKey: "T-36",
    title: "Partner call script",
    agent: "Harbor",
    goal: "Crew launch",
    file: "partner-call-script.md",
    kind: "Markdown",
    facts: "2 pages",
    review: "to-review",
    waitsOn: "Miles Carter",
    age: "5 d",
    ageMinutes: 7200,
  }),
  storyResult({
    taskKey: "T-30",
    title: "Discount rule draft",
    agent: "Quill",
    goal: "Crew pricing page",
    file: "discount-rules.md",
    kind: "Markdown",
    facts: "1 page",
    review: "returned",
    reviewedBy: "Priya Nair",
    reviewedOn: "Nov 14",
    age: "7 d",
    ageMinutes: 10080,
  }),
];

const earlierArrivals = {
  ops: "10021011001201001021010",
  pricing: "00100100010010000101100",
  finance: "01001000100001001001010",
};
const firstHistoricalDay = Date.parse("2026-10-23");
const historicalArrivals = Object.entries(earlierArrivals).flatMap(
  ([spaceId, counts]) =>
    Array.from(
      counts,
      (count, index) =>
        ({
          spaceId,
          date: new Date(firstHistoricalDay + index * dayMs)
            .toISOString()
            .slice(0, 10),
          count: Number(count),
        }) satisfies LatestResultsHistoricalArrival,
    ),
);

export const storyLatestResultsInput = {
  results: storyLatestResults,
  historicalArrivals,
  readerId: elena.id,
  today: reportDay,
  seeAll: { href: `/${org}/home/results` },
} satisfies LatestResultsProps;

export const storyLatestResultsInOps = {
  ...storyLatestResultsInput,
  spaceId: "research",
  seeAll: { href: `/${org}/research/files?view=all` },
} satisfies LatestResultsProps;

const finance = required(space("ops"));

export const storyLatestResultsWorstCase = {
  results: [
    {
      id: "T-1208",
      taskKey: "T-1208",
      title:
        "Überweisung an Müller GmbH: November invoices 4410 to 4480, every credit note matched",
      href: `/${org}/ops/files?view=all&task=T-1208`,
      space: { id: finance.id, name: finance.name },
      agent: { name: "Reconciliation helper for EMEA", tone: "tint-1" },
      goal: "Reconcile every vendor invoice from the October and November batches before the year closes",
      file: { name: "emea.zip", kind: "ZIP", facts: "1,240,000 rows" },
      review: "to-review",
      waitsOnId: elena.id,
      age: "4 min",
      ageMinutes: 4,
      deliveredOn: reportDay,
    },
  ],
  historicalArrivals: [],
} satisfies Pick<LatestResultsProps, "results" | "historicalArrivals">;
