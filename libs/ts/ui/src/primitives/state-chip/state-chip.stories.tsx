import type { Meta, StoryObj } from "@storybook/react-vite";
import { StateChip } from "./state-chip";

const meta = {
  title: "Primitives/StateChip",
  component: StateChip,
  tags: ["autodocs"],
  args: { children: "On track", tone: "on" },
} satisfies Meta<typeof StateChip>;
export default meta;
type Story = StoryObj<typeof meta>;

export const Tones: Story = {
  render: () => (
    <>
      <StateChip tone="on">On track</StateChip>{" "}
      <StateChip tone="risk">At risk</StateChip>{" "}
      <StateChip tone="off">Off track</StateChip>{" "}
      <StateChip tone="info">Proposed</StateChip>{" "}
      <StateChip>Update missing</StateChip>
    </>
  ),
};

export const Appearances: Story = {
  render: () => (
    <>
      <StateChip appearance="draft">Draft</StateChip>{" "}
      <StateChip appearance="struck">Canceled</StateChip>
    </>
  ),
};

export const LongContent: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  args: { tone: "info", children: "Changed since you looked" },
};
