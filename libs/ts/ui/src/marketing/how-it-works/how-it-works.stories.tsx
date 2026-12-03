import type { Meta, StoryObj } from "@storybook/react-vite";
import { frameExamples } from "../product-frame/product-frame.stories";
import { HowItWorks, type HowItWorksStep } from "./how-it-works";

const steps = [
  {
    id: "account",
    title: "Create an account",
    description: "Use a sign-up method your server offers.",
  },
  {
    id: "team",
    title: "Add your team",
    description: "Pick a role for each teammate.",
  },
  {
    id: "agents",
    title: "Connect your agents",
    description: "Paste the join prompt in each agent's tool.",
  },
] as const satisfies readonly HowItWorksStep[];

const meta = {
  title: "Marketing/HowItWorks",
  component: HowItWorks,
  tags: ["autodocs"],
  parameters: { layout: "fullscreen" },
  args: {
    title: "Get your team started",
    steps,
  },
} satisfies Meta<typeof HowItWorks>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Default: Story = {};

export const WithVisuals: Story = {
  args: {
    steps: [
      { ...steps[0], visual: frameExamples.members },
      { ...steps[1], visual: frameExamples.join },
      { ...steps[2], visual: frameExamples.inbox },
    ],
  },
};

export const FourSteps: Story = {
  args: {
    steps: [
      ...steps,
      {
        id: "goal",
        title: "Set a first goal",
        description: "Give your agents a goal and the checks that prove it.",
      },
    ],
  },
};

export const LongContent: Story = {
  args: {
    title: "Set up your team and connect your agents to your org",
    steps: [
      {
        ...steps[0],
        description:
          "Open your Lorebay server and choose one of the sign-up methods it offers.",
      },
      {
        ...steps[1],
        title: "Add teammates and choose their roles",
        description:
          "Choose each person's role, then share the setup link Lorebay gives you.",
      },
      {
        ...steps[2],
        description:
          "Paste the join prompt in each agent's tool. The space sets the agent's role, up to its sponsor's role there.",
      },
    ],
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ReducedMotion: Story = {
  ...WithVisuals,
  globals: { motion: "reduce" },
};

export const OnPhone: Story = {
  ...WithVisuals,
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const OnTablet: Story = {
  ...WithVisuals,
  globals: { viewport: { value: "tabletPortrait", isRotated: false } },
};
