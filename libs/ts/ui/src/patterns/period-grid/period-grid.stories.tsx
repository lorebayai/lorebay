import type { Meta, StoryObj } from "@storybook/react-vite";
import { PeriodGrid, type PeriodGridProps } from "./period-grid";
import {
  longCheck,
  missingUpdate,
  PeriodGridExample,
  weeklyClose,
  weeklyCloseTable,
  weeklyCloseTableWorstCase,
} from "./period-grid-story";

const meta = {
  title: "Patterns/Figures/PeriodGrid",
  component: PeriodGrid,
  parameters: { docs: { source: { type: "code" } } },
  render: (args) => <PeriodGridExample props={args} />,
} satisfies Meta<typeof PeriodGrid>;

export default meta;
type Story = StoryObj<typeof PeriodGrid> & { args: PeriodGridProps };

export const ChecksByWeek: Story = { args: weeklyClose };

export const UpdateMissing: Story = { args: missingUpdate };

export const LongCheck: Story = { args: longCheck };

export const WeekList: Story = { args: { ...weeklyClose, variant: "list" } };

export const WeekListUpdateMissing: Story = {
  args: { ...missingUpdate, variant: "list", limit: 9 },
};

export const Phone: Story = {
  args: { ...weeklyClose, variant: "phone" },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Table: Story = { args: weeklyCloseTable };

export const TableEmpty: Story = {
  name: "Table, empty",
  args: { ...weeklyCloseTable, columns: [] },
};

export const TableWorstCase: Story = {
  name: "Table worst case",
  args: weeklyCloseTableWorstCase,
};
