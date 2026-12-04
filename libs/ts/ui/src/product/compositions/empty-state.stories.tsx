import type { Meta, StoryObj } from "@storybook/react-vite";
import { FirstUseExample } from "../../patterns/empty-state/empty-state.examples";
import { SamplePromptAction, SampleRows } from "../shared/sample-rows";

const meta = {
  title: "Product/Compositions/EmptyState",
  component: FirstUseExample,
  parameters: { layout: "fullscreen" },
  args: {
    title: null,
    description: "Agents add tasks as they work.",
    sample: <SampleRows />,
    action: (
      <SamplePromptAction prompt="List the current tasks in Ops and summarize what needs my attention." />
    ),
  },
} satisfies Meta<typeof FirstUseExample>;

export default meta;
type Story = StoryObj<typeof meta>;

export const FirstUse: Story = {};
export const FirstUseLoading: Story = { args: { initialState: "loading" } };
