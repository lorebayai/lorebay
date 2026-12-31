import type { FileThumbnailPreview } from "../../files/file-thumbnail";
import {
  deliveredResults,
  earlierResultArrivals,
  resultScenarios,
  type StoryResultData,
} from "../../story-data/result-examples";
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

function sheet(rows: number, cols: number, ...cells: string[]) {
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
    48,
    6,
    "Plan|Month|Year",
    "Starter|$12|$120",
    "Team|$29|$290",
    "Business|$59|$590",
    "Student|$9|$90",
  ),
  "coupon-export.csv": sheet(
    212,
    4,
    "Code|Off|Uses",
    "WELCOME10|10%|412",
    "STUDENT20|20%|188",
    "BF2026|30%|96",
    "SPRING15|15%|61",
  ),
  "november-match.xlsx": sheet(
    1240,
    9,
    "Vendor|Amount|PO",
    "Tidewater Print|$1,240.00|311",
    "Northwind Freight|$380.00|318",
    "Harbor Supply|$96.00|322",
    "Tide Paper|$214.50|324",
  ),
  "holiday-rota.xlsx": sheet(
    5,
    3,
    "Week|Lead|Backup",
    "Dec 1|Miles|Priya",
    "Dec 8|Priya|Elena",
    "Dec 15|Elena|Miles",
    "Dec 22|Miles|Priya",
  ),
  "queue-export.csv": sheet(
    318,
    7,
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

function storyResult(input: StoryResultData) {
  const { taskKey, file, kind, facts, ageMinutes, age } = input;
  const {
    name,
    harness,
    tint,
    space: agentSpace,
  } = required(agent(input.agent));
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
    agent: { name, harness, tone: tones[tint] },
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

export const storyLatestResults = deliveredResults.map((result, index) => ({
  ...storyResult(result),
  ...(index === 1 && world.people[0]
    ? {
        cantOpenNotice: `${world.people[0].name} can’t open this · Nov 18`,
      }
    : {}),
}));
export const storyLatestResultsMany = [0, 1].flatMap((round) =>
  storyLatestResults.map((result) => ({
    ...result,
    id: `${result.id}-${String(round)}`,
    ageMinutes: result.ageMinutes + round * 10_080,
  })),
);

const firstHistoricalDay = Date.parse("2026-10-23");
const historicalArrivals = Object.entries(earlierResultArrivals).flatMap(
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

const finance = required(space(resultScenarios.novemberInvoices.spaceId));

export const storyLatestResultsWorstCase = {
  results: [
    {
      id: resultScenarios.novemberInvoices.taskKey,
      taskKey: resultScenarios.novemberInvoices.taskKey,
      title: resultScenarios.novemberInvoices.title,
      href: `/${org}/${finance.id}/files?view=all&task=${resultScenarios.novemberInvoices.taskKey}`,
      space: { id: finance.id, name: finance.name },
      agent: {
        name: resultScenarios.novemberInvoices.agent,
        harness: agent(resultScenarios.novemberInvoices.agent)?.harness,
        tone: "tint-1",
      },
      goal: resultScenarios.novemberInvoices.goal,
      file: resultScenarios.novemberInvoices.file,
      review: "to-review",
      waitsOnId: elena.id,
      age: "4 min",
      ageMinutes: 4,
      deliveredOn: reportDay,
    },
  ],
  historicalArrivals: [],
} satisfies Pick<LatestResultsProps, "results" | "historicalArrivals">;
