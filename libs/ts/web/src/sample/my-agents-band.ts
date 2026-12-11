import {
  storyAgentSpendInput,
  storyConnectedToolsHome,
} from "@lorebay/ui/story-data";
import type { MyAgentsViewProps } from "../views/agents/my-agents/my-agents-view";
import { cedar, larkRecord, moss, tern } from "./people";

type Widgets = Pick<
  MyAgentsViewProps,
  "agentSpend" | "connectedTools" | "returnedAndFailed"
>;

const sponsored = [moss, larkRecord, cedar, tern];

/** The band's widgets, with the reader's own agents as their subject. */
export const myAgentsWidgets = {
  agentSpend: {
    days: storyAgentSpendInput.days,
    records: storyAgentSpendInput.records
      .slice(0, sponsored.length)
      .map((record, index) => {
        const { id, name, vendor, harness, tone } = sponsored[index] ?? moss;
        return {
          ...record,
          id,
          agent: { name, vendor, harness, tone },
          agentHref: `/agents/${id}`,
        };
      }),
  },
  connectedTools: {
    records: storyConnectedToolsHome.records.map((record) => {
      const { id, name, tone } = record.agent.id === "tide" ? moss : tern;
      return {
        ...record,
        agent: { ...record.agent, id, name, tone, sponsorLabel: "you" },
      };
    }),
  },
  returnedAndFailed: {
    records: [
      {
        id: "crew-launch",
        spaceId: "crew",
        goal: "Crew launch",
        current: 3,
        previous: 1,
        currentKinds: {
          checksFailed: 1,
          resultsReturned: 2,
          resultsDeclined: 0,
          tasksFailed: 0,
        },
      },
      {
        id: "vendor-payments",
        spaceId: "ops",
        goal: "Vendor payments",
        current: 1,
        previous: 2,
        currentKinds: {
          checksFailed: 0,
          resultsReturned: 0,
          resultsDeclined: 0,
          tasksFailed: 1,
        },
      },
    ],
  },
} satisfies Widgets;

export const emptyMyAgentsWidgets = {
  agentSpend: { days: storyAgentSpendInput.days, records: [] },
  connectedTools: { records: [] },
  returnedAndFailed: { records: [] },
} satisfies Widgets;
