import type { Meta, StoryObj } from "@storybook/react-vite";
import { Calendar, History, Target } from "lucide-react";
import { useEffect, useState, type ReactNode } from "react";
import {
  WidgetGrid,
  type WidgetGridDefinition,
  type WidgetGridValue,
} from "../../patterns/widget-grid";
import {
  createToaster,
  Toast,
  ToastAction,
  ToastProgress,
  ToastRegion,
  ToastTitle,
} from "../../primitives/toast";
import { VisuallyHidden } from "../../primitives/visually-hidden";
import { PhoneStoryShell } from "../story-data/phone-story-shell";
import { AgentSpend } from "../widgets/agent-spend";
import { storyAgentSpendInput } from "../widgets/agent-spend/agent-spend.fixtures";
import { Goals } from "../widgets/goals";
import {
  storyGoalsInput,
  storyGoalsSpace,
} from "../widgets/goals/goals.fixtures";
import { MyGoals } from "../widgets/my-goals";
import {
  storyGoals,
  storyViewerId,
} from "../widgets/my-goals/my-goals.fixtures";
import { SinceYouLooked } from "../widgets/since-you-looked";
import { storySinceYouLookedHome } from "../widgets/since-you-looked/since-you-looked.fixtures";
import { ThisWeek } from "../widgets/this-week";
import {
  storyThisWeekHome,
  storyThisWeekInOps,
} from "../widgets/this-week/this-week.fixtures";
import { WaitingOnYou } from "../widgets/waiting-on-you";
import { storyWaitingOnYouInput } from "../widgets/waiting-on-you/waiting-on-you.fixtures";
import styles from "./widget-frame.stories.module.css";

const meta = {
  title: "Product/Compositions/WidgetFrame",
  decorators: [
    (Story) => (
      <div className={styles.stage}>
        <Story />
      </div>
    ),
  ],
} satisfies Meta;

export default meta;
type Story = StoryObj<typeof meta>;

const goals = {
  goals: storyGoals,
  ownerId: storyViewerId,
  seeAll: { href: "/goals" },
};
const spend = {
  ...storyAgentSpendInput,
  seeAll: { href: "/goals/spend" },
};

function Specimen({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className={styles.specimen}>
      <p className={styles.caption}>{label}</p>
      {children}
    </div>
  );
}

export const Sizes: Story = {
  render: () => (
    <div className={styles.sizes}>
      <Specimen label="S · a third of a row">
        <MyGoals {...goals} size="S" aria-label="My goals, small" />
      </Specimen>
      <Specimen label="M · two thirds">
        <MyGoals {...goals} size="M" aria-label="My goals, medium" />
      </Specimen>
      <Specimen label="L · the full row">
        <MyGoals {...goals} size="L" aria-label="My goals, large" />
      </Specimen>
    </div>
  ),
};

export const Phone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  parameters: { viewport: { defaultViewport: "phone" } },
  render: () => (
    <div className={styles.phone}>
      <PhoneStoryShell>
        <div className={styles.phoneWidget}>
          <MyGoals {...goals} size="phone" />
        </div>
      </PhoneStoryShell>
    </div>
  ),
};

function RetryRequests() {
  const [status, setStatus] = useState<"failed" | "retrying" | "ready">(
    "failed",
  );

  useEffect(() => {
    if (status !== "retrying") return;
    const timer = setTimeout(() => {
      setStatus("ready");
    }, 700);
    return () => {
      clearTimeout(timer);
    };
  }, [status]);

  return (
    <WaitingOnYou
      {...storyWaitingOnYouInput}
      records={status === "ready" ? storyWaitingOnYouInput.records : []}
      size="S"
      state={
        status === "ready"
          ? { kind: "ready" }
          : {
              kind: "failed",
              retrying: status === "retrying",
              onRetry: () => {
                setStatus("retrying");
              },
            }
      }
    />
  );
}

export const States: Story = {
  render: () => (
    <div className={styles.states}>
      <Specimen label="Loading: a still skeleton">
        <AgentSpend
          {...spend}
          size="S"
          state={{ kind: "loading" }}
          aria-label="Agent spend, loading"
        />
      </Specimen>
      <Specimen label="Failed, then Retry">
        <RetryRequests />
      </Specimen>
      <Specimen label="Empty: one line">
        <AgentSpend
          {...spend}
          records={[]}
          size="S"
          aria-label="Agent spend, empty"
        />
      </Specimen>
      <Specimen label="Stale: gray, with its age">
        <AgentSpend
          {...spend}
          size="S"
          state={{ kind: "stale", age: "2 h" }}
          aria-label="Agent spend, stale"
        />
      </Specimen>
    </div>
  ),
};

export const EmptyBesideReady: Story = {
  render: () => (
    <Specimen label="In a row: an empty widget keeps its one line, a ready one its full height">
      <div className={styles.neighbors}>
        <MyGoals {...goals} size="M" />
        <AgentSpend {...spend} records={[]} size="S" />
      </div>
    </Specimen>
  ),
};

const homeWidgets = {
  "since-you-looked": {
    title: "Since you looked",
    icon: History,
    render: (item, { frameProps }) => (
      <SinceYouLooked
        {...storySinceYouLookedHome}
        {...frameProps}
        scopeIds={item.scope}
      />
    ),
  },
  "this-week": {
    title: "This week",
    icon: Calendar,
    render: (item, { frameProps }) => (
      <ThisWeek {...storyThisWeekHome} {...frameProps} scopeIds={item.scope} />
    ),
  },
} satisfies Record<string, WidgetGridDefinition>;

function HomeBoard() {
  const [value, setValue] = useState<WidgetGridValue>({
    items: [
      { key: "changes", id: "since-you-looked", size: "S" },
      { key: "deadlines", id: "this-week", size: "S" },
    ],
  });

  return (
    <WidgetGrid
      className={styles.single}
      showHeader={false}
      compactOnNarrow={false}
      widgets={homeWidgets}
      value={value}
      onChange={setValue}
    />
  );
}

export const HomeMenu: Story = {
  render: () => <HomeBoard />,
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(
      canvas.getByRole("button", { name: "Since you looked options" }),
    );
  },
};

function WidgetToast({
  toaster,
}: {
  toaster: ReturnType<typeof createToaster>;
}) {
  return (
    <ToastRegion toaster={toaster}>
      {() => (
        <Toast>
          <ToastTitle />
          <ToastAction />
          <ToastProgress />
        </Toast>
      )}
    </ToastRegion>
  );
}

const overview: WidgetGridValue = {
  items: [{ key: "goals", id: "goals", size: "S" }],
};

function OpsBoard() {
  const [addedToHome, setAddedToHome] = useState(false);
  const [toaster] = useState(createToaster);
  const widgets = {
    goals: {
      title: "Goals",
      icon: Target,
      menu: () => ({
        onAddToHome: () => {
          setAddedToHome(true);
          toaster.dismiss();
          toaster("Added Goals to your Home", {
            duration: 10000,
            action: {
              label: "Undo",
              onAction: () => {
                setAddedToHome(addedToHome);
              },
            },
          });
        },
      }),
      render: (_item, { frameProps }) => (
        <Goals
          {...frameProps}
          goals={storyGoalsInput}
          spaceId={storyGoalsSpace?.id}
          seeAll={{ href: "/spaces/research/goals" }}
        />
      ),
    },
  } satisfies Record<string, WidgetGridDefinition>;

  return (
    <>
      <WidgetGrid
        className={styles.single}
        context="overview"
        spaceName={storyGoalsSpace?.name}
        showHeader={false}
        compactOnNarrow={false}
        editable={false}
        value={overview}
        widgets={widgets}
      />
      <VisuallyHidden role="status">
        {addedToHome ? "Goals is on your Home" : ""}
      </VisuallyHidden>
      <WidgetToast toaster={toaster} />
    </>
  );
}

export const SpaceMenu: Story = {
  render: () => <OpsBoard />,
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(
      canvas.getByRole("button", { name: "Goals options" }),
    );
  },
};

function ScopedWeek() {
  const [scopeIds, setScopeIds] = useState<readonly string[]>(
    storyThisWeekInOps.scopeIds,
  );
  const [visible, setVisible] = useState(true);
  const [toaster] = useState(createToaster);

  return (
    <div className={styles.single}>
      {visible && (
        <ThisWeek
          {...storyThisWeekInOps}
          size="S"
          scopeIds={scopeIds}
          scope={scopeIds.map((id) => ({
            id,
            label: "Customer research",
            clearLabel: "Show every space, not only Customer research",
            onClear: () => {
              setScopeIds([]);
            },
          }))}
          menu={{
            remove: {
              label: "Remove from Home",
              onRemove: () => {
                setVisible(false);
                toaster("Removed This week from Home", {
                  duration: 10000,
                  action: {
                    label: "Undo",
                    onAction: () => {
                      setVisible(true);
                    },
                  },
                });
              },
            },
          }}
        />
      )}
      <WidgetToast toaster={toaster} />
    </div>
  );
}

export const Scoped: Story = {
  render: () => <ScopedWeek />,
};
