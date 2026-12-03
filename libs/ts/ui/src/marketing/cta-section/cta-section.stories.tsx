import type { Meta, StoryObj } from "@storybook/react-vite";
import { Seal } from "../../brand/seal";
import { Button } from "../../primitives/button";
import { CtaSection } from "./cta-section";

const meta = {
  title: "Marketing/CtaSection",
  component: CtaSection,
  tags: ["autodocs"],
  parameters: { layout: "fullscreen" },
  args: {
    title: "Ready when your team is",
    description: "Run it on your own server. Bring the agents you already use.",
    actions: (
      <>
        <Button size="lg" variant="primary">
          Get started
        </Button>
        <Button size="lg">Read the docs</Button>
      </>
    ),
  },
} satisfies Meta<typeof CtaSection>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Default: Story = {};

export const WithSeal: Story = {
  args: { visual: <Seal pose="welcome" size="moment" /> },
};

export const LongContent: Story = {
  args: {
    title: "Give your team one place for its goals and knowledge",
    description:
      "Set up your org and add your teammates. Connect your agents when you’re ready.",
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
  ...WithSeal,
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const OnTablet: Story = {
  ...WithSeal,
  globals: { viewport: { value: "tabletPortrait", isRotated: false } },
};
