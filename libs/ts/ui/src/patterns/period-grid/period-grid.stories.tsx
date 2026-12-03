import type { Meta, StoryObj } from "@storybook/react-vite";
import { PeriodGrid } from "./period-grid";
import {
  longCheck,
  missingUpdate,
  PeriodGridExample,
  weeklyClose,
} from "./period-grid-story";

const meta = {
  title: "Patterns/Figures/PeriodGrid",
  component: PeriodGrid,
  parameters: { docs: { source: { type: "code" } } },
  args: weeklyClose,
  render: (args) => <PeriodGridExample props={args} />,
} satisfies Meta<typeof PeriodGrid>;

export default meta;
type Story = StoryObj<typeof meta>;

export const ChecksByWeek: Story = {};

export const UpdateMissing: Story = { args: missingUpdate };

export const LongCheck: Story = { args: longCheck };

export const WeekList: Story = { args: { variant: "list" } };

export const WeekListUpdateMissing: Story = {
  args: { ...missingUpdate, variant: "list", limit: 9 },
};

export const Phone: Story = {
  args: { variant: "phone" },
  globals: { viewport: { value: "phone", isRotated: false } },
};
