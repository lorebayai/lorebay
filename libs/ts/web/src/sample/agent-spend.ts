import type {
  AgentSpendInterval,
  AgentSpendRecord,
} from "@lorebay/ui/agent-spend";
import { storyAgentSpendInput } from "@lorebay/ui/story-data";

const scoutInterval: AgentSpendInterval = {
  id: "scout-nov-9-11",
  amount: 30,
  from: { dayId: "2026-11-09", label: "Mon 4:00 PM" },
  to: { dayId: "2026-11-11", label: "Wed 9:00 AM" },
};
const quillInterval: AgentSpendInterval = {
  id: "quill-nov-16",
  amount: 30,
  from: { dayId: "2026-11-16", label: "Mon 4:00 PM" },
};

export const agentSpendRecords = storyAgentSpendInput.records.map(
  (record): AgentSpendRecord => ({
    ...record,
    agentHref: undefined,
  }),
);

export const agentSpendKnown = agentSpendRecords.map(
  (record): AgentSpendRecord => {
    if (
      !("reportAgeMinutes" in record) ||
      (record.id !== "scout" && record.id !== "quill")
    )
      return record;
    const scout = record.id === "scout";
    const values = Object.entries(record.dailyAmounts ?? {});
    const dailyAmounts = Object.fromEntries(
      scout
        ? values.filter((_, index) => index === 0 || index >= 4)
        : values.slice(0, 8),
    );
    const todayAmount = scout ? record.report.amount : 0;
    const interval = scout ? scoutInterval : quillInterval;
    return {
      ...record,
      report: {
        ...record.report,
        amountPeriod: "cumulative",
        amount: Object.values(dailyAmounts).reduce(
          (sum, daily) => sum + daily,
          todayAmount + interval.amount,
        ),
      },
      todayAmount,
      dailyAmounts,
      knownIntervals: [interval],
    };
  },
);

export const agentSpendIntervalOnly = agentSpendKnown.flatMap(
  (record): AgentSpendRecord[] =>
    record.id === "quill" && "reportAgeMinutes" in record
      ? [
          {
            ...record,
            report: {
              ...record.report,
              amount: quillInterval.amount,
              amountPeriod: "cumulative",
            },
            todayAmount: 0,
            dailyAmounts: undefined,
          },
        ]
      : [],
);

export const agentSpendPartial = agentSpendIntervalOnly.map(
  (record): AgentSpendRecord => ({
    ...record,
    knownIntervals: [
      {
        id: "quill-nov-6-9",
        amount: quillInterval.amount,
        from: { dayId: "2026-11-06", label: "Fri 4:00 PM" },
        to: { dayId: "2026-11-09", label: "Mon 9:00 AM" },
      },
    ],
  }),
);
