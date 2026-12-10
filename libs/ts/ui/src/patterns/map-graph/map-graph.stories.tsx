import type { Meta, StoryObj } from "@storybook/react-vite";
import { MapGraph } from ".";
import {
  MapGraphExample,
  mapGraphStoryProps,
  storyMaps,
  storyTrees,
} from "./map-graph-story";

const meta = {
  title: "Patterns/Figures/MapGraph",
  component: MapGraph,
  parameters: { docs: { source: { type: "code" } } },
} satisfies Meta<typeof MapGraph>;

export default meta;
type Story = StoryObj<typeof meta>;

const maps = { ...storyMaps, ...storyTrees };

function example(
  name: keyof typeof maps,
  variant: "graph" | "outline",
  phone = false,
): Story {
  const map = maps[name];
  const checks = "goal" in map;
  const title = checks ? map.title : map.name;
  return {
    args: checks
      ? mapGraphStoryProps(map.goal, map.tasks, variant)
      : { ...map, variant },
    render: (props) => (
      <MapGraphExample title={title} props={props} phone={phone} />
    ),
  };
}

export const Graph = example("partner", "graph");
export const WorstCase = example("finance", "graph");
export const Outline = example("partner", "outline");
export const NoChecksYet = example("holiday", "outline");
export const OutlineWorstCase = example("finance", "outline");
export const Phone: Story = {
  ...example("partner", "outline", true),
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Tree = example("team", "graph");
export const TreeOutlinePhone: Story = {
  ...example("team", "outline", true),
  name: "Tree on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const TreeNobody: Story = {
  ...example("nobody", "graph"),
  name: "Tree, nobody leading",
};
export const TreeWorstCase: Story = {
  ...example("wideTeam", "graph"),
  name: "Tree worst case",
};
export const TreeWorstCasePhone: Story = {
  ...example("wideTeam", "outline", true),
  name: "Tree worst case on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
};
