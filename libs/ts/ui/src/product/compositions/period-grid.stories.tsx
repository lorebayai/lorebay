import type { Meta, StoryObj } from "@storybook/react-vite";
import { PeriodGrid, type PeriodGridProps } from "../../patterns/period-grid";
import {
  longCheck,
  missingUpdate,
  PeriodGridExample,
  weeklyClose,
} from "../../patterns/period-grid/period-grid-story";
import { CheckPip } from "../goals/check-pips";
import { StatusLabel } from "../shared/status-label";
import { space, world } from "../story-data/world";

const scout = world.agents.find(({ id }) => id === "scout");
const title = `Weekly close · ${space("ops")?.name ?? "Ops & support"}`;

type WeekGridProps = Exclude<PeriodGridProps, { variant: "table" }>;

const renderCheck: PeriodGridProps["renderCheck"] = (state, size) =>
  state === "missing" ? null : (
    <CheckPip state={state} size={size} aria-hidden="true" />
  );

const renderWeekState: WeekGridProps["renderWeekState"] = (state) =>
  state === "missing" ? <StatusLabel object="goal" state="missing" /> : null;

const meta = {
  title: "Product/Compositions/PeriodGrid",
  component: PeriodGrid,
  parameters: { docs: { source: { type: "code" } } },
  args: weeklyClose,
  render: (args) => (
    <PeriodGridExample
      title={title}
      props={{
        ...args,
        agent: scout?.name ?? args.agent,
        renderCheck,
        renderWeekState,
      }}
    />
  ),
} satisfies Meta<WeekGridProps>;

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
