import type { Meta, StoryObj } from "@storybook/react-vite";
import { InfoTip } from "./info-tip";
import {
  InfoTipExample,
  InfoTipPhoneExample,
  sharedTip,
  storageTip,
} from "./info-tip.examples";

const meta = {
  title: "Primitives/InfoTip",
  component: InfoTip,
  tags: ["autodocs"],
  parameters: { layout: "fullscreen" },
  args: sharedTip,
  render: (args) => <InfoTipExample tip={args} />,
} satisfies Meta<typeof InfoTip>;
export default meta;
type Story = StoryObj<typeof meta>;

export const Default: Story = {};

export const TextOnly: Story = {
  args: { ...storageTip, presentation: "popover", defaultOpen: true },
  render: (args) => <InfoTipExample tip={args} storageOpen />,
};

export const WithAnAction: Story = {
  args: { presentation: "popover", defaultOpen: true },
};

export const OpenOnPhone: Story = {
  args: { presentation: "sheet", defaultOpen: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  render: (args) => <InfoTipPhoneExample tip={args} />,
};

export const Disabled: Story = { args: { disabled: true } };

export const WorstCase: Story = {
  args: {
    ...storageTip,
    label:
      "Storage limit for Rowanfield Holdings International Research & Development",
    presentation: "popover",
    defaultOpen: true,
  },
  render: (args) => (
    <InfoTipExample
      tip={args}
      storageOpen
      account="elena.ortiz.operations.lead-release-coordination@rowanfield.example"
    />
  ),
};
