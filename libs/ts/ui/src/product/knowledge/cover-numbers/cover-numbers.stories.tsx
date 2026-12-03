import type { Meta, StoryObj } from "@storybook/react-vite";
import { Cover } from "../cover";
import {
  daily,
  enlargedFrame,
  narrowFrame,
  narrowOptions,
  narrowViewport,
  paneFrame,
} from "../library.story-harness";
import { CoverNumbers } from "./cover-numbers";

const meta = {
  title: "Product/Knowledge/CoverNumbers",
  component: CoverNumbers,
  decorators: [paneFrame],
} satisfies Meta<typeof CoverNumbers>;
export default meta;

type Story = StoryObj<typeof meta>;

export const OnCover: Story = {
  args: { entries: 46, fresh: 4, daily },
  render: (args) => (
    <Cover hue="pricing" title="Pricing">
      <CoverNumbers {...args} />
    </Cover>
  ),
};

export const ZeroReads: Story = {
  args: { entries: 0, daily: daily.map(() => 0) },
  render: (args) => (
    <Cover hue="brand" title="Everything">
      <CoverNumbers {...args} />
    </Cover>
  ),
};

export const Release0: Story = {
  args: { entries: 12 },
  render: (args) => (
    <Cover hue="customers" title="Customers">
      <CoverNumbers {...args} />
    </Cover>
  ),
};

export const NarrowPhone: Story = {
  args: { ...OnCover.args, entries: 312, phone: true },
  parameters: narrowOptions,
  globals: narrowViewport,
  decorators: [narrowFrame, enlargedFrame],
  render: (args) => (
    <div
      style={{
        background: "var(--color-surface)",
        color: "var(--color-on-surface)",
      }}
    >
      <CoverNumbers {...args} />
    </div>
  ),
};
