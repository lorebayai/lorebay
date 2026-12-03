import type { Meta, StoryObj } from "@storybook/react-vite";
import { DeclineExample, GoalFiltersExample } from "./toggle-chips.examples";
import {
  ChoiceChip,
  FilterChip,
  MoreFiltersChip,
  ToggleChips,
} from "./toggle-chips";

const meta = {
  title: "Primitives/ToggleChips",
  component: ToggleChips,
  tags: ["autodocs"],
  parameters: { layout: "padded" },
} satisfies Meta<typeof ToggleChips>;

export default meta;
type Story = StoryObj<typeof meta>;
const phone = { viewport: { value: "phone", isRotated: false } };

export const Set: Story = { render: () => <GoalFiltersExample /> };
export const Unset: Story = {
  render: () => <GoalFiltersExample state="unset" />,
};
export const NoResults: Story = {
  render: () => <GoalFiltersExample state="none" />,
};
export const OpenMenu: Story = {
  render: () => <GoalFiltersExample defaultOpen="space" />,
};
export const MoreFilters: Story = {
  render: () => <GoalFiltersExample defaultOpen="more" />,
};
export const OnPhone: Story = {
  parameters: { layout: "fullscreen" },
  globals: phone,
  render: () => <GoalFiltersExample mode="phone" />,
};
export const OpenOnPhone: Story = {
  parameters: { layout: "fullscreen" },
  globals: phone,
  render: () => <GoalFiltersExample mode="phone" defaultOpen="space" />,
};
export const DeclineReasons: Story = { render: () => <DeclineExample /> };
export const PressedReasons: Story = {
  render: () => <DeclineExample selected />,
};
export const LongFilterValues: Story = {
  globals: phone,
  render: () => <GoalFiltersExample worst />,
};
export const LongReasons: Story = {
  globals: phone,
  render: () => <DeclineExample worst />,
};
export const Disabled: Story = {
  render: () => (
    <ToggleChips>
      <FilterChip label="Space" disabled />
      <FilterChip
        label="Owner"
        value="Elena Ortiz"
        onClear={() => undefined}
        disabled
      />
      <MoreFiltersChip label="More filters" disabled />
      <ChoiceChip disabled>Wrong amount</ChoiceChip>
      <ChoiceChip disabled pressed>
        Not now
      </ChoiceChip>
    </ToggleChips>
  ),
};
