import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { EnlargedText } from "../../story-data/enlarged-text";
import { rightToLeft } from "../../story-data/right-to-left";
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
  detail = true,
  mixedOwners = false,
  phone = false,
}: {
  detail?: boolean;
  mixedOwners?: boolean;
  phone?: boolean;
}) {
  const rows = world.goals.filter(
    (goal) => goal.space === crewSpace?.id && goal.state !== "achieved",
  );
  return (
    <main>
      <h1>Goals</h1>
      <HomeGoals
        variant="check-progress"
        detail={detail && !phone}
        phone={phone}
        limit={phone ? 1 : detail ? 5 : 3}
        day="2026-11-25"
        spaces={world.spaces.map(({ id, name }) => ({
          id,
          name,
          href: `/${world.org.slug}/${id}`,
        }))}
        goals={rows.map((goal, index) => ({
          id: goal.id,
          key: goal.key,
          name: goal.name,
          space: goal.space,
          state: goal.state,
          owner: mixedOwners
            ? [world.worstCase.long.name, undefined, goal.owner][index]
            : goal.owner,
          ownerId: mixedOwners ? undefined : goal.ownerId,
          passed: goal.passed,
          total: goal.total,
          reason: "reason" in goal ? goal.reason : undefined,
        }))}
      />
    </main>
  );
}

function PhoneGoals({ arabic = false }: { arabic?: boolean }) {
  const names = [
    rightToLeft.titles.short,
    rightToLeft.titles.long,
    rightToLeft.titles.withQuote,
  ];
  return (
    <main>
      <h1>Goals</h1>
      <HomeGoals
        phone
        day="2026-11-25"
        spaces={world.spaces.map(({ id, name }) => ({
          id,
          name,
          href: `/${world.org.slug}/${id}`,
        }))}
        goals={world.goals
          .filter((goal) => goal.state !== "achieved")
          .slice(0, arabic ? names.length : 5)
          .map((goal, index) => ({
            key: goal.key,
            name: arabic ? (names[index] ?? goal.name) : goal.name,
            space: goal.space,
            state: goal.state,
            passed: goal.passed,
            total: goal.total,
            due: "due" in goal ? `${goal.due}, 2026` : undefined,
            reason: arabic
              ? rightToLeft.quotes[index % rightToLeft.quotes.length]
              : "reason" in goal
                ? goal.reason
                : undefined,
          }))}
        onOpen={() => undefined}
      />
    </main>
  );
}

const phone = { viewport: { value: "phone", isRotated: false } };

export const PhoneRows: Story = {
  render: () => <PhoneGoals />,
  globals: phone,
  tags: ["rtl"],
};
export const PhoneRightToLeft: Story = {
  render: () => <PhoneGoals arabic />,
  globals: { ...phone, direction: "rtl" },
};
export const PhoneLargeText: Story = {
  render: () => (
    <EnlargedText>
      <PhoneGoals />
    </EnlargedText>
  ),
  globals: phone,
  tags: ["rtl"],
};

export const AggregateChecks: Story = {
  render: () => <OverviewGoalsAggregate />,
  tags: ["rtl"],
};
export const AggregateChecksSmall: Story = {
  render: () => <OverviewGoalsAggregate detail={false} />,
  tags: ["rtl"],
};
export const MixedOwnersAndLargeText: Story = {
  render: () => (
    <EnlargedText>
      <OverviewGoalsAggregate mixedOwners />
    </EnlargedText>
  ),
  tags: ["rtl"],
};
export const AggregateChecksOnPhone: Story = {
  render: () => <OverviewGoalsAggregate phone />,
  tags: ["rtl"],
  globals: { viewport: { value: "phone", isRotated: false } },
};
