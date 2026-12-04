import {
  researchListRows,
  researchPaginationRows,
} from "../story-data/task-list-examples";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { GroupedExample } from "../../patterns/list-page/list-page.examples";
import { AgentMark } from "../shared/agent-mark";
import { SamplePromptAction, SampleRows } from "../shared/sample-rows";
import { StatusLabel } from "../shared/status-label";
import { agent, person, space, world } from "../story-data/world";

const tones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;

const meta = {
  title: "Product/Compositions/ListPage",
  component: GroupedExample,
  parameters: { layout: "fullscreen" },
  args: {
    source: researchListRows,
    scope: {
      name: space("research")?.name ?? "Customer research",
      path: `/${world.org.slug}/research`,
      address: `lorebay.example.com/${world.org.slug}/research/tasks`,
    },
    sample: <SampleRows />,
    promptAction: (
      <SamplePromptAction
        prompt={`List the current tasks in ${space("research")?.name ?? "Customer research"} and summarize what needs my attention.`}
      />
    ),
    parts: {
      label: ({ state, age }) =>
        state === "Returned" ? (
          <StatusLabel object="review" state="returned" />
        ) : (
          <StatusLabel
            object="task"
            state={
              state.toLowerCase() as Lowercase<
                Exclude<typeof state, "Returned">
              >
            }
            who={
              state === "Waiting"
                ? (person("Miles")?.name ?? "Miles Carter")
                : undefined
            }
            viewer={world.me.name}
            since={age}
          />
        ),
      agent: ({ agent: name }) => {
        const entry = agent(name);
        return (
          <AgentMark
            name={name}
            harness={entry?.harness}
            tone={entry && tones[entry.tint]}
            nested
          />
        );
      },
    },
  },
} satisfies Meta<typeof GroupedExample>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Grouped: Story = {};
export const WorstCase: Story = {
  args: { worst: true, source: researchPaginationRows },
};
export const Empty: Story = { args: { mode: "empty" } };
