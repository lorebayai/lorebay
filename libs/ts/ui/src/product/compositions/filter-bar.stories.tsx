import { foldedWords, foldLetters, formats } from "../../format";
import { scenarioAgents, scenarioPeople } from "../story-data/scenario-cast";
import {
  researchListRows,
  researchStressRows,
} from "../story-data/task-list-examples";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { expect, within } from "storybook/test";
import {
  FilterBar,
  type FilterFind,
  type FilterOption,
  type FilterSelections,
} from "../../patterns/filter-bar";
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
type StoryContext = Parameters<NonNullable<Story["play"]>>[0];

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

const priya = person("priya")?.name ?? world.me.name;
const sortLabels = formats("en").compare;
const sampleNames = [
  ...world.people.map(({ id, name }) => ({ value: id, label: name })),
  ...Object.values(scenarioPeople).map(({ id, name }) => ({
    value: id,
    label: name,
  })),
].sort((a, b) => sortLabels(a.label, b.label));
// Two people can share a name; their usernames tell them apart.
const samplePeople: readonly FilterOption[] = sampleNames.flatMap((option) =>
  option.label === priya
    ? [
        { ...option, detail: option.value },
        { value: "priya-nair", label: priya, detail: "priya-nair" },
      ]
    : [option],
);

function peopleFinder(fails: boolean): FilterFind {
  return {
    label: "Find a person",
    loading: "Loading people…",
    more: "Type a name to find others",
    none: (query) => `No one called “${query}” in this space`,
    failed: "Couldn’t load people.",
    load: (query) => {
      if (fails) return Promise.reject(new Error("offline"));
      const words = foldedWords(query);
      return Promise.resolve({
        items:
          query.trim() && !words.length
            ? []
            : samplePeople.filter(({ label = "" }) => {
                const folded = foldLetters(label);
                return words.every((word) => folded.includes(word));
              }),
        hasMore: !query,
      });
    },
  };
}

function FindsPeopleExample({
  phone,
  fails = false,
}: {
  phone?: boolean;
  fails?: boolean;
}) {
  const [query, setQuery] = useState("");
  const [filters, setFilters] = useState<FilterSelections>({
    for: ["dana"],
  });
  const fields = [
    {
      id: "for",
      label: "For",
      single: true,
      // Like the Tasks page, which knows a chosen person by name alone.
      options: samplePeople
        .filter(({ value }) => filters.for?.includes(value))
        .map(({ value, label }) => ({ value, label })),
      find: peopleFinder(fails),
    },
  ];
  // A filter after the people, which a long list must leave in reach.
  const state = {
    id: "state",
    label: "State",
    single: true,
    options: ["Planned", "Working", "Waiting", "Done"].map((value) => ({
      value,
    })),
  };
  return phone ? (
    <PhoneListTools
      label="Search tasks"
      query={query}
      onQueryChange={setQuery}
      fields={[...fields, state]}
      filters={filters}
      onFiltersChange={setFilters}
    />
  ) : (
    <FilterBar fields={fields} value={filters} onValueChange={setFilters} />
  );
}

async function openPeople({ canvas, userEvent }: StoryContext) {
  await userEvent.click(canvas.getByRole("button", { name: /^For:/ }));
}

export const FindsPeople: Story = {
  render: () => <FindsPeopleExample />,
  parameters: { layout: "padded" },
  play: async (context) => {
    await openPeople(context);
    await within(context.canvasElement.ownerDocument.body).findByText(
      "Type a name to find others",
    );
  },
};

export const FindsPeopleNoMatch: Story = {
  render: () => <FindsPeopleExample />,
  parameters: { layout: "padded" },
  play: async (context) => {
    await openPeople(context);
    const body = within(context.canvasElement.ownerDocument.body);
    await context.userEvent.type(
      await body.findByRole("combobox", { name: "Find a person" }),
      "zel",
    );
    await body.findByText("No one called “zel” in this space");
  },
};

export const FindsPeopleFailed: Story = {
  render: () => <FindsPeopleExample fails />,
  parameters: { layout: "padded" },
  play: async (context) => {
    await openPeople(context);
    await within(context.canvasElement.ownerDocument.body).findByRole(
      "button",
      {
        name: "Try again",
      },
    );
  },
};

export const FindsPeopleFailedOnPhone: Story = {
  render: () => <FindsPeopleExample phone fails />,
  parameters: { layout: "padded" },
  globals: { viewport: { value: "phone", isRotated: false } },
  play: async ({ canvas, canvasElement, userEvent }) => {
    await userEvent.click(canvas.getByRole("button", { name: "Filters · 1" }));
    await within(canvasElement.ownerDocument.body).findByRole("button", {
      name: "Try again",
    });
  },
};

export const FindsPeopleOnPhone: Story = {
  render: () => <FindsPeopleExample phone />,
  parameters: { layout: "padded" },
  globals: { viewport: { value: "phone", isRotated: false } },
  play: async ({ canvas, canvasElement, userEvent }) => {
    await userEvent.click(canvas.getByRole("button", { name: "Filters · 1" }));
    await within(canvasElement.ownerDocument.body).findByText(
      "Type a name to find others",
    );
  },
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
