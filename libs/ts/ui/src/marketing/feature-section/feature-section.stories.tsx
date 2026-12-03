import type { Meta, StoryObj } from "@storybook/react-vite";
import { Button } from "../../primitives/button";
import { frameExamples } from "../product-frame/product-frame.stories";
import { FeatureSection } from "./feature-section";

const meta = {
  title: "Marketing/FeatureSection",
  component: FeatureSection,
  tags: ["autodocs"],
  parameters: { layout: "fullscreen" },
  args: {
    eyebrow: "Teams",
    title: "Add people in one step",
    description: "Share a setup link. Teammates join with the role you pick.",
    visual: frameExamples.join,
  },
} satisfies Meta<typeof FeatureSection>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Default: Story = {};

export const VisualStart: Story = {
  args: {
    title: "One place for the whole org",
    description: "People and agents share its goals, knowledge and files.",
    visual: frameExamples.plans,
    visualSide: "start",
  },
};

export const WithActions: Story = {
  args: { actions: <Button>See how it works</Button> },
};

export const LongContent: Story = {
  args: {
    title: "Bring your whole team to Lorebay",
    description:
      "Add a teammate and choose their role. They finish signing up from the setup link Lorebay gives them.",
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const OnPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const OnTablet: Story = {
  globals: { viewport: { value: "tabletPortrait", isRotated: false } },
};
