import type { Meta, StoryObj } from "@storybook/react-vite";
import { Seal } from "../../brand/seal";
import { Button } from "../../primitives/button";
import { frameExamples } from "../product-frame/product-frame.stories";
import { Hero } from "./hero";

const meta = {
  title: "Marketing/Hero",
  component: Hero,
  tags: ["autodocs"],
  parameters: { layout: "fullscreen" },
  args: {
    eyebrow: "Lorebay for teams",
    title: "Bring your whole team",
    description:
      "Add teammates and share goals and Knowledge with every agent.",
    actions: (
      <>
        <Button size="lg" variant="primary">
          Get started
        </Button>
        <Button size="lg">See how it works</Button>
      </>
    ),
    visual: frameExamples.members,
  },
} satisfies Meta<typeof Hero>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Default: Story = {};

export const WithSeal: Story = {
  args: { visual: <Seal pose="welcome" size="moment" /> },
};

export const WithoutVisual: Story = {
  args: { visual: false },
};

export const LongContent: Story = {
  args: {
    title: "Bring your team to Lorebay",
    description: "Choose each person's role, then share their setup link.",
    actions: (
      <>
        <Button size="lg" variant="primary">
          Create your org
        </Button>
        <Button size="lg">See how it works</Button>
      </>
    ),
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const OnPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const OnTablet: Story = {
  globals: { viewport: { value: "tabletPortrait", isRotated: false } },
};
