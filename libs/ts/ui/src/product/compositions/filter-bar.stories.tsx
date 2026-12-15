import { scenarioAgents } from "../story-data/scenario-cast";
import {
  researchListRows,
  researchStressRows,
} from "../story-data/task-list-examples";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { expect, within } from "storybook/test";
import type { FilterSelections } from "../../patterns/filter-bar";
import { FilterExample } from "../../patterns/filter-bar/filter-bar.examples";
import { AgentMark } from "../shared/agent-mark";
import { StatusLabel } from "../shared/status-label";
import { PhoneListTools } from "../spaces/space-list";
import { storyTaskStatus } from "../story-data/task-status";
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
      status: ({ state, age }) => (
        <StatusLabel
          {...storyTaskStatus(state)}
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

function PhoneFilterExclusion() {
  const [query, setQuery] = useState("");
  const [filters, setFilters] = useState<FilterSelections>({});
  return (
    <PhoneListTools
      label="Search tasks"
      query={query}
      onQueryChange={setQuery}
      filters={filters}
      onFiltersChange={setFilters}
      fields={[
        {
          id: "mine",
          label: "Mine",
          single: true,
          clears: ["status"],
          options: [{ value: "1", label: "Working or waiting" }],
        },
        {
          id: "status",
          label: "State",
          single: true,
          clears: ["mine"],
          options: [{ value: "failed", label: "Failed" }],
        },
      ]}
    />
  );
}

export const MineThenFailedOnPhone: Story = {
  render: () => <PhoneFilterExclusion />,
  parameters: { layout: "padded" },
  globals: { viewport: { value: "phone", isRotated: false } },
  play: async ({ canvas, canvasElement, userEvent }) => {
    await userEvent.click(canvas.getByRole("button", { name: "Filters" }));
    const sheet = await within(canvasElement.ownerDocument.body).findByRole(
      "dialog",
      { name: "Filters" },
    );
    const mine = within(sheet).getByRole("checkbox", {
      name: "Working or waiting",
    });
    const failed = within(sheet).getByRole("checkbox", { name: "Failed" });
    await userEvent.click(mine);
    await expect(mine).toBeChecked();
    await userEvent.click(failed);
    await expect(failed).toBeChecked();
    await expect(mine).not.toBeChecked();
  },
};
