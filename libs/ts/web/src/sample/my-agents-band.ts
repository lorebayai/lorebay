import { storyAgentSpendInput } from "@lorebay/ui/story-data";
import type { MyAgentsViewProps } from "../views/agents/my-agents/my-agents-view";
import type { AgentRecord } from "../views/agents/my-agents/model";
import { briar, cedar, larkRecord, moss, sampleRoster, tern } from "./people";

type Widgets = Pick<
  MyAgentsViewProps,
  "agentSpend" | "connectedTools" | "returnedAndFailed"
>;

const dailyAmounts = (amounts: Readonly<Record<number, number>>) =>
  Object.fromEntries(
    Object.entries(amounts).map(([day, amount]) => [
      `2026-11-${day.padStart(2, "0")}`,
      amount,
    ]),
  );

const spendSubject = ({
  id,
  name,
  vendor,
  harness,
  tone,
  spaces,
}: AgentRecord) => ({
  id,
  spaceId: spaces[0]?.id ?? "",
  agent: { name, vendor, harness, tone },
  agentHref: `/agents/${id}`,
});

/** The band's widgets, with the reader's own agents as their subject. */
export const myAgentsWidgets = {
  agentSpend: {
    days: storyAgentSpendInput.days,
    records: [
      {
        ...spendSubject(moss),
        report: { kind: "reported", amount: 3.4, age: "1 h" },
        reportAgeMinutes: 60,
        dailyAmounts: dailyAmounts({
          11: 2.2,
          12: 4.1,
          13: 5.6,
          18: 3.8,
          19: 2.9,
        }),
      },
      { ...spendSubject(larkRecord), report: { kind: "subscription" } },
      {
        ...spendSubject(cedar),
        report: { kind: "stopped", lastReported: "Nov 21", age: "3 h" },
        lastReportedDayId: storyAgentSpendInput.days.at(-1)?.id ?? "",
        dailyAmounts: dailyAmounts({ 17: 2.5, 18: 4.2, 19: 3.1, 20: 5.3 }),
      },
      { ...spendSubject(tern), report: { kind: "subscription" } },
      { ...spendSubject(briar), report: { kind: "subscription" } },
    ],
  },
  connectedTools: {
    records: sampleRoster.flatMap(
      ({ id, name, vendor, tone, spaces, signsIn }) =>
        signsIn.map(({ id: signInId, tool, used }) => ({
          id: `${id}-${signInId}`,
          agent: { id, name, harness: vendor, tone, sponsorLabel: "you" },
          spaceIds: spaces.map((space) => space.id),
          name: tool,
          status: { state: "live" as const },
          lastUsed: used,
        })),
    ),
  },
  returnedAndFailed: {
    subject: "agents",
    records: [
      {
        id: briar.id,
        agent: briar.name,
        agentHref: `/agents/${briar.id}`,
        current: 0,
        currentKinds: {
          resultsReturned: 0,
          resultsDeclined: 0,
          tasksFailed: 0,
          tasksCanceled: 0,
        },
      },
      {
        id: cedar.id,
        agent: cedar.name,
        agentHref: `/agents/${cedar.id}`,
        current: 4,
        previous: 1,
        currentKinds: {
          resultsReturned: 2,
          resultsDeclined: 1,
          tasksFailed: 1,
          tasksCanceled: 0,
        },
        previousKinds: {
          resultsReturned: 1,
          resultsDeclined: 0,
          tasksFailed: 0,
          tasksCanceled: 0,
        },
      },
      {
        id: moss.id,
        agent: moss.name,
        agentHref: `/agents/${moss.id}`,
        current: 3,
        previous: 4,
        currentKinds: {
          resultsReturned: 2,
          resultsDeclined: 0,
          tasksFailed: 0,
          tasksCanceled: 1,
        },
        previousKinds: {
          resultsReturned: 3,
          resultsDeclined: 0,
          tasksFailed: 1,
          tasksCanceled: 0,
        },
      },
    ],
  },
} satisfies Widgets;

export const emptyMyAgentsWidgets = {
  agentSpend: { days: storyAgentSpendInput.days, records: [] },
  connectedTools: { records: [] },
  returnedAndFailed: { subject: "agents", records: [] },
} satisfies Widgets;
