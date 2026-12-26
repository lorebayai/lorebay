import { agent, person } from "@lorebay/ui/story-data";
import type {
  StandingGrid,
  StandingGridPeriod,
} from "../views/spaces/outlines/goal-live-view/view-model";

const heldWeeks = [
  { spend: 38, oneOff: 1, decided: 1, deadEnds: 0 },
  { spend: 44, oneOff: 0, decided: 0, deadEnds: 1 },
  { spend: 52, oneOff: 1, decided: 1, deadEnds: 0 },
  { spend: 47, oneOff: 0, decided: 0, deadEnds: 0 },
  { spend: 55, oneOff: 1, decided: 1, deadEnds: 1 },
  { spend: 41, oneOff: 0, decided: 1, deadEnds: 0 },
  { spend: 49, oneOff: 1, decided: 0, deadEnds: 0 },
];

function passedChecks(hours: number): StandingGridPeriod["checks"] {
  return {
    "C-1": { state: "passed", value: `${String(hours)} h` },
    "C-2": { state: "passed" },
    "C-3": { state: "passed" },
  };
}

export function standingGrid(
  week: number,
  dateAt: (week: number, offset?: number) => string,
  dropped: boolean,
  instantAt: (week: number, offset?: number) => number,
): StandingGrid {
  const harbor = agent("harbor");
  const dana = person("dana");
  if (!harbor || !dana) {
    throw new Error(
      "The standing goal uses Harbor and Dana from the sample world.",
    );
  }

  const regularRuns = { daily: { runs: 5 }, weekly: { runs: 1 } };
  const completed: StandingGridPeriod[] = [
    ...heldWeeks.map<StandingGridPeriod>(
      ({ spend, oneOff, decided, deadEnds }, index) => ({
        id: `refunds-week-${String(index + 1)}`,
        number: index + 1,
        state: "held",
        spend: { amount: spend },
        checks: passedChecks(41),
        runs: { ...regularRuns, "one-off": { runs: oneOff } },
        decisions: { decided, deadEnds },
      }),
    ),
    {
      id: "refunds-week-8",
      number: 8,
      state: "failed",
      spend: { amount: 71, over: true },
      checks: {
        "C-1": { state: "failed", value: "61 h" },
        "C-2": { state: "passed" },
        "C-3": { state: "passed" },
      },
      runs: {
        ...regularRuns,
        daily: { runs: 5, failed: 2 },
        "one-off": { runs: 1 },
      },
      decisions: { decided: 2, deadEnds: 1, lines: ["Pull Friday batches"] },
    },
    {
      id: "refunds-week-9",
      number: 9,
      state: "held",
      spend: { amount: 52 },
      checks: passedChecks(40),
      runs: regularRuns,
      decisions: { decided: 1 },
    },
    {
      id: "refunds-week-10",
      number: 10,
      state: "missing",
      checks: { ...passedChecks(44), "C-3": { state: "unchecked" } },
      runs: { ...regularRuns, weekly: { runs: 0 } },
    },
    {
      id: "refunds-week-11",
      number: 11,
      state: "held",
      spend: { amount: 57 },
      checks: passedChecks(41),
      runs: regularRuns,
      decisions: { decided: 1 },
    },
    {
      id: "refunds-week-12",
      number: 12,
      state: "held",
      spend: { amount: 54 },
      checks: passedChecks(41),
      runs: regularRuns,
    },
    {
      id: "refunds-week-13",
      number: 13,
      state: "held",
      spend: { amount: 39 },
      checks: passedChecks(41),
      runs: regularRuns,
    },
  ];
  const due = dateAt(week, 6);
  return {
    unit: "week",
    checks: [
      { id: "C-1", label: "C-1 Median under 48 h" },
      { id: "C-2", label: "C-2 Over-cap approved" },
      { id: "C-3", label: "C-3 Report sent" },
    ],
    taskKinds: [
      { id: "daily", label: "Daily batch", periodic: true },
      { id: "weekly", label: "Weekly report", periodic: true },
      { id: "one-off", label: "One-off", periodic: false },
    ],
    periods: completed.slice(0, dropped ? week : week - 1),
    current: dropped
      ? undefined
      : {
          id: `refunds-week-${String(week)}`,
          number: week,
          since: instantAt(week),
          headline: "Drafting the weekly report",
          spend: 41,
          checks: {
            "C-1": { state: "says", value: `39 h so far · ${harbor.name}` },
            "C-2": {
              state: "passed",
              value: `Dana checked this · ${dateAt(week, 1)}`,
            },
            "C-3": { state: "unchecked", value: `due ${due}` },
          },
          work: [
            { kind: "daily", key: "T-311", done: 2, working: 1, planned: 3 },
            {
              kind: "weekly",
              key: "T-315",
              title: `Report wk ${String(week)}`,
              done: 0,
              working: 1,
              planned: 0,
            },
            {
              kind: "one-off",
              key: "T-318",
              title: "Fix the CSV export",
              done: 0,
              working: 0,
              planned: 1,
            },
          ],
          requests: [
            {
              id: "R-30",
              asker: dana.name,
              text: "Ask before: a $720 refund",
              age: "1 h",
            },
          ],
          decisions: [
            { text: "Skip Sunday batches", deadEnd: "hourly: “no new orders”" },
          ],
        },
    summary: dropped ? undefined : { ageMinutes: 120, due: instantAt(week, 6) },
  };
}
