import { scenarioAgents } from "../story-data/scenario-cast";
import {
  researchListRows,
  researchStressRows,
} from "../story-data/task-list-examples";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { FilterExample } from "../../patterns/filter-bar/filter-bar.examples";
import { AgentMark } from "../shared/agent-mark";
import { StatusLabel } from "../shared/status-label";
import { agent, person, world } from "../story-data/world";

const tones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;

const meta = {
  title: "Product/Compositions/FilterBar",
  component: FilterExample,
  parameters: { layout: "fullscreen" },
  args: {
    source: researchListRows,
    address: `lorebay.example.com/${world.org.slug}/research/tasks`,
    parts: {
      status: ({ state, age }) =>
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
            who={state === "Waiting" ? person("miles")?.name : undefined}
            viewer={world.me.name}
            since={age}
          />
        ),
      agent: ({ agent: name }) => {
        const details = agent(name);
        return (
          <AgentMark
            name={name}
            harness={details?.harness}
            tone={details && tones[details.tint]}
            nested
          />
        );
      },
    },
  },
} satisfies Meta<typeof FilterExample>;

export default meta;
type Story = StoryObj<typeof meta>;

export const LabeledChips: Story = {};
export const WorstCase: Story = {
  args: {
    scenario: "worst",
    source: researchStressRows,
    initialFilters: { agent: [scenarioAgents.emea.name] },
  },
};
const excludedGoal = world.goals.find(({ key }) => key === "G-1")?.name;
const harborSponsor = agent("Harbor")?.sponsor ?? world.me.name;
const stagedFilters = { agent: ["Harbor"], for: [harborSponsor] };

export const Empty: Story = {
  args: {
    scenario: "empty",
    emptyGoal: excludedGoal,
    initialFilters: {
      agent: ["Tide"],
      goal: excludedGoal ? [excludedGoal] : [],
    },
  },
};
export const PhoneClosed: Story = {
  args: { scenario: "staged", initialFilters: stagedFilters },
};
export const OpenOnPhone: Story = {
  args: {
    scenario: "staged",
    initialFilters: stagedFilters,
    defaultOpen: true,
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};
