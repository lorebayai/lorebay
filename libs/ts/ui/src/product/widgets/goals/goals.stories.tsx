import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { space, world } from "../../story-data/world";
import { HomeGoals } from "./home-content";

const crewSpace = space("crew");

function OverviewGoals({ phone = false }: { phone?: boolean }) {
  const [opened, setOpened] = useState("");
  const goals = world.goals.filter(
    (goal) => goal.space === crewSpace?.id && goal.state !== "achieved",
  );
  return (
    <main>
      <h1>Goals</h1>
      <HomeGoals
        variant="check-progress"
        detail
        phone={phone}
        limit={phone ? 1 : undefined}
        day="2026-11-25"
        spaces={world.spaces.map(({ id, name }) => ({
          id,
          name,
          href: `/${world.org.slug}/${id}`,
        }))}
        goals={goals.map((goal) => ({
          key: goal.key,
          name: phone ? "مراجعة ملفات الإطلاق الدولية " + goal.name : goal.name,
          space: goal.space,
          state: goal.state,
          owner: goal.owner,
          passed: goal.passed,
          total: goal.total,
          checks: "checks" in goal ? goal.checks : undefined,
          reason: "reason" in goal ? goal.reason : undefined,
        }))}
        onOpen={(title) => {
          setOpened(title);
        }}
      />
      <p role="status">{opened}</p>
    </main>
  );
}

const meta = {
  title: "Product/Widgets/Goals",
  render: () => <OverviewGoals />,
} satisfies Meta;

export default meta;
type Story = StoryObj<typeof meta>;

export const SpaceOverview: Story = { render: () => <OverviewGoals /> };
export const SpaceOverviewOnPhone: Story = {
  render: () => <OverviewGoals phone />,
  globals: { viewport: { value: "phone", isRotated: false } },
};

function OverviewGoalsAggregate({
  finishedOnly = false,
  phone = false,
}: {
  finishedOnly?: boolean;
  phone?: boolean;
}) {
  const rows = finishedOnly
    ? world.goals.filter((goal) => goal.state === "achieved")
    : world.goals.map((goal) => ({
        ...goal,
        checks: undefined,
        total: goal.key === "G-2" ? 0 : goal.total,
        passed: goal.key === "G-2" ? 0 : goal.passed,
      }));
  return (
    <main>
      <h1>Goals</h1>
      <HomeGoals
        variant="check-progress"
        detail={!phone}
        phone={phone}
        limit={phone ? 1 : 8}
        day="2026-11-25"
        spaces={world.spaces.map(({ id, name }) => ({
          id,
          name,
          href: `/${world.org.slug}/${id}`,
        }))}
        goals={rows.map((goal) => ({
          id: goal.id,
          key: goal.key,
          name: goal.name,
          space: goal.space,
          state: goal.state,
          owner: goal.owner,
          ownerId: goal.ownerId,
          passed: goal.passed,
          total: goal.total,
          reason: "reason" in goal ? goal.reason : undefined,
        }))}
      />
    </main>
  );
}

export const AggregateChecks: Story = {
  render: () => <OverviewGoalsAggregate />,
};
export const AggregateChecksOnPhone: Story = {
  render: () => <OverviewGoalsAggregate phone />,
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const FinishedOnly: Story = {
  render: () => <OverviewGoalsAggregate finishedOnly />,
};
