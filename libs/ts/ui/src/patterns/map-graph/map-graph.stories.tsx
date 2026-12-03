import type { Meta, StoryObj } from "@storybook/react-vite";
import { MapGraph } from ".";
import {
  MapGraphExample,
  mapGraphStoryProps,
  storyMaps,
} from "./map-graph-story";

const meta = {
  title: "Patterns/Figures/MapGraph",
  component: MapGraph,
  parameters: { docs: { source: { type: "code" } } },
} satisfies Meta<typeof MapGraph>;

export default meta;
type Story = StoryObj<typeof meta>;

function example(
  name: keyof typeof storyMaps,
  variant: "graph" | "outline",
  phone = false,
): Story {
  const { goal, tasks, title } = storyMaps[name];
  return {
    args: mapGraphStoryProps(goal, tasks, variant),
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
