import type { Meta, StoryObj } from "@storybook/react-vite";
import type { ReactNode } from "react";
import {
  DeclineExample,
  GoalFiltersExample,
} from "../../primitives/toggle-chips/toggle-chips.examples";
import { GoalStatus } from "../goals/goal-status";
import { RequestRow } from "../requests/request-row";
import { StatusLabel } from "../shared/status-label";
import { PhoneStoryShell } from "../story-data/phone-story-shell";
import { agent, goalChecks, space, world } from "../story-data/world";

const request = world.requests.find(({ id }) => id === "r1");
const scout = request && agent(request.agent);
const finance = request && space(request.space);
const tones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;

if (!request || !scout || !finance) {
  throw new Error("The decline example needs a sample approval request.");
}

const approval = (
  <RequestRow
    request={{
      kind: request.kind,
      question: request.q,
      space: finance.name,
      figure: request.fig,
      age: request.age,
      asker: {
        name: scout.name,
        tone: tones[scout.tint],
        harness: scout.harness,
      },
    }}
  />
);

const meta = {
  title: "Product/Compositions/ToggleChips",
  component: GoalFiltersExample,
  parameters: { layout: "padded" },
  args: {
    goals: world.goals
      .filter((goal) => goal.state !== "achieved")
      .map((goal) => ({ ...goal, ...goalChecks(goal) })),
    spaces: world.spaces,
    agents: world.agents,
    renderGoal: (goal) => (
      <GoalStatus
        goal={{
          name: goal.name,
          space: `${goal.space} · ${goal.owner}`,
          due: goal.due,
          state: goal.state,
          checks: goal,
        }}
      />
    ),
  },
} satisfies Meta<typeof GoalFiltersExample>;

export default meta;
type Story = StoryObj<typeof meta>;
const phone = { viewport: { value: "phone", isRotated: false } };
const decline = {
  agent: scout.name,
  request: approval,
  result: <StatusLabel object="request" state="declined" />,
};

function renderPhone(body: ReactNode) {
  return (
    <PhoneStoryShell tab="Home" push={{ back: "Home", title: "Goals" }}>
      {body}
    </PhoneStoryShell>
  );
}

export const Set: Story = {};
export const Unset: Story = { args: { state: "unset" } };
export const NoResults: Story = { args: { state: "none" } };
export const OpenMenu: Story = { args: { defaultOpen: "space" } };
export const MoreFilters: Story = { args: { defaultOpen: "more" } };
export const OnPhone: Story = {
  parameters: { layout: "fullscreen" },
  globals: phone,
  args: { mode: "phone", renderPhone },
};
export const OpenOnPhone: Story = {
  ...OnPhone,
  args: { ...OnPhone.args, defaultOpen: "space" },
};
export const DeclineReasons: Story = {
  render: () => <DeclineExample {...decline} />,
};
export const PressedReasons: Story = {
  render: () => <DeclineExample {...decline} selected />,
};
export const LongFilterValues: Story = {
  globals: phone,
  args: { worst: true },
};
export const LongReasons: Story = {
  globals: phone,
  render: () => <DeclineExample {...decline} worst />,
};
