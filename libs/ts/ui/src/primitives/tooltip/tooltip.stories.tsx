import type { Meta, StoryObj } from "@storybook/react-vite";
import { Info, UserPlus } from "lucide-react";
import { IconButton } from "../icon-button";
import { Tooltip, TooltipContent, TooltipTrigger } from "./tooltip";
import { TooltipExample } from "./tooltip.examples";

const meta = {
  title: "Primitives/Tooltip",
  component: Tooltip,
  tags: ["autodocs"],
} satisfies Meta<typeof Tooltip>;
export default meta;
type Story = StoryObj<typeof meta>;

export const Default: Story = {
  render: (args) => (
    <TooltipExample defaultTip="search" showLongName tooltipProps={args} />
  ),
};

export const HoverAndFocus: Story = {
  render: (args) => <TooltipExample tooltipProps={args} />,
};

export const KeySequence: Story = {
  render: (args) => <TooltipExample defaultTip="inbox" tooltipProps={args} />,
};

export const Disabled: Story = {
  render: (args) => (
    <Tooltip {...args} disabled>
      <TooltipTrigger
        render={<IconButton icon={UserPlus} label="Add people" />}
      />
      <TooltipContent>Add a teammate to Rowanfield</TooltipContent>
    </Tooltip>
  ),
};

export const PressToToggle: Story = {
  render: (args) => (
    <Tooltip {...args} toggleable>
      <TooltipTrigger
        render={
          <IconButton
            icon={Info}
            label="About approving Crew release checklist"
          />
        }
      />
      <TooltipContent>Approve Crew release checklist</TooltipContent>
    </Tooltip>
  ),
};

export const OpenOnPhone: Story = {
  ...Default,
  globals: { viewport: { value: "phone", isRotated: false } },
};
