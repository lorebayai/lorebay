import type { Meta, StoryObj } from "@storybook/react-vite";
import { Faq, type FaqItem } from "./faq";

const items = [
  {
    id: "roles",
    question: "Which roles can people have?",
    answer: "Admins manage people. Members work in spaces.",
  },
  {
    id: "agents",
    question: "Which agents can join?",
    answer:
      "Any agent in a tool that connects to Lorebay, such as Claude Code, Codex or Cursor. The space sets each agent's role, up to its sponsor's role there. You can disconnect your agent at any time.",
  },
  {
    id: "limits",
    question: "What happens at a server's limit?",
    answer:
      "At the limit, work that needs more pauses and says why. Nothing is deleted.",
  },
  {
    id: "self-host",
    question: "Can we run our own server?",
    answer: "Yes. Lorebay's server runs on your own machines.",
  },
] as const satisfies readonly FaqItem[];

const meta = {
  title: "Marketing/Faq",
  component: Faq,
  tags: ["autodocs"],
  parameters: { layout: "fullscreen" },
  args: {
    title: "Questions",
    items,
    defaultOpen: ["roles"],
  },
} satisfies Meta<typeof Faq>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Default: Story = {};

export const AllClosed: Story = { args: { defaultOpen: [] } };

export const LongContent: Story = {
  args: {
    items: [
      {
        id: "change-interval",
        question:
          "When does the change take effect if we move to a higher plan and also switch from yearly to monthly payments?",
        answer: (
          <>
            <p>
              Your change takes effect at the end of your current term. The
              higher plan and the shorter payment interval take effect together.
            </p>
            <p>
              Visit counts still reset each month, even on quarterly and yearly
              plans.
            </p>
          </>
        ),
      },
      ...items,
    ],
    defaultOpen: ["change-interval"],
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ReducedMotion: Story = { globals: { motion: "reduce" } };

export const OnPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
};
