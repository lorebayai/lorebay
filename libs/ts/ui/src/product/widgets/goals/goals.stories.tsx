import { world } from "../../story-data/world";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import {
  Toast,
  ToastAction,
  ToastRegion,
  ToastTitle,
  createToaster,
} from "../../../primitives/toast";
import {
  storyGoalsInput,
  storyGoalsSpace,
  storyGoalsWorstCase,
} from "./goals.fixtures";
import styles from "./goals.module.css";
import { Goals, type GoalsProps } from "./goals";
import { HomeGoals } from "./home-content";

const meta = {
  title: "Product/Widgets/Goals",
  component: Goals,
  args: {
    goals: storyGoalsInput,
    spaceId: storyGoalsSpace?.id,
    seeAll: { href: "/spaces/crew/goals" },
  },
  decorators: [
    (Story, { args, parameters }) => (
      <div
        className={styles.story}
        data-size={args.size ?? "M"}
        data-width={parameters.width as string | undefined}
      >
        <Story />
      </div>
    ),
  ],
} satisfies Meta<typeof Goals>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Small: Story = { args: { size: "S" } };
export const Large: Story = { args: { size: "L" } };

function SpaceGoals(args: GoalsProps) {
  const [added, setAdded] = useState(false);
  const [toaster] = useState(() => createToaster());
  return (
    <>
      <Goals
        {...args}
        menu={{
          ...args.menu,
          onAddToHome: added
            ? undefined
            : () => {
                setAdded(true);
                toaster("Added Goals to your Home", {
                  duration: 10000,
                  action: {
                    label: "Undo",
                    onAction: () => {
                      setAdded(false);
                    },
                  },
                });
              },
        }}
      />
      <ToastRegion toaster={toaster}>
        {() => (
          <Toast>
            <ToastTitle />
            <ToastAction />
          </Toast>
        )}
      </ToastRegion>
    </>
  );
}

export const Medium: Story = {
  args: { size: "M" },
  render: (args) => <SpaceGoals {...args} />,
};

export const Phone: Story = {
  args: { size: "phone" },
  render: (args) => <SpaceGoals {...args} />,
  globals: { viewport: { value: "phone", isRotated: false } },
};

function OverviewGoals({ phone = false }: { phone?: boolean }) {
  const [opened, setOpened] = useState("");
  const goals = world.goals.filter(
    (goal) => goal.space === storyGoalsSpace?.id && goal.state !== "achieved",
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

export const SpaceOverview: Story = { render: () => <OverviewGoals /> };
export const SpaceOverviewOnPhone: Story = {
  render: () => <OverviewGoals phone />,
  globals: { viewport: { value: "phone", isRotated: false } },
};

function EditableGoals(args: GoalsProps) {
  const [created, setCreated] = useState(false);
  return (
    <Goals
      {...args}
      goals={created ? args.goals.slice(0, 1) : []}
      onNewGoal={() => {
        setCreated(true);
      }}
    />
  );
}

export const EmptyEditable: Story = {
  args: { size: "S" },
  render: (args) => <EditableGoals {...args} />,
};

export const EmptyViewer: Story = { args: { size: "S", goals: [] } };
export const Loading: Story = {
  args: { size: "S", state: { kind: "loading" } },
};

function FailedGoals(args: GoalsProps) {
  const [loaded, setLoaded] = useState(false);
  return (
    <Goals
      {...args}
      state={
        loaded
          ? { kind: "ready" }
          : {
              kind: "failed",
              onRetry: () => {
                setLoaded(true);
              },
            }
      }
    />
  );
}

export const FailedThenRetry: Story = {
  args: { size: "S" },
  render: (args) => <FailedGoals {...args} />,
};

export const WorstCase: Story = {
  args: { size: "M", spaceId: undefined, goals: storyGoalsWorstCase },
  parameters: { width: "case" },
};

export const WorstCasePhone: Story = {
  ...Phone,
  args: { ...WorstCase.args, size: "phone" },
};

function ScopedGoals(args: GoalsProps) {
  const [scoped, setScoped] = useState(true);
  return (
    <Goals
      {...args}
      scope={
        scoped && storyGoalsSpace
          ? [
              {
                id: storyGoalsSpace.id,
                label: storyGoalsSpace.name,
                onClear: () => {
                  setScoped(false);
                },
              },
            ]
          : undefined
      }
    />
  );
}

export const Scoped: Story = {
  args: { size: "M", spaceId: undefined },
  render: (args) => <ScopedGoals {...args} />,
};

export const MenuDisabled: Story = {
  args: { size: "S", menu: { disabled: true } },
};
