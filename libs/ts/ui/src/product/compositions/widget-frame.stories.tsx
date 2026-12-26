import type { Meta, StoryObj } from "@storybook/react-vite";
import { Activity, Calendar, History } from "lucide-react";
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
import { space, world } from "../story-data/world";
import { AgentSpend } from "../widgets/agent-spend";
import { storyAgentSpendInput } from "../widgets/agent-spend/agent-spend.fixtures";
import { AskedByYou } from "../widgets/asked-by-you";
import { storyAskedByYouInput } from "../widgets/asked-by-you/asked-by-you.fixtures";
import { AtWorkNow } from "../widgets/at-work-now";
import { storyAtWorkNowInput } from "../widgets/at-work-now/at-work-now.fixtures";
import { SinceYouLooked } from "../widgets/since-you-looked";
import { storySinceYouLookedHome } from "../widgets/since-you-looked/since-you-looked.fixtures";
import { ThisWeek } from "../widgets/this-week";
import {
  storyThisWeekHome,
  storyThisWeekInOps,
} from "../widgets/this-week/this-week.fixtures";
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

const atWork = {
  ...storyAtWorkNowInput,
  seeAll: { href: "/agents" },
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
        <AtWorkNow {...atWork} size="S" aria-label="At work now, small" />
      </Specimen>
      <Specimen label="M · two thirds">
        <AtWorkNow {...atWork} size="M" aria-label="At work now, medium" />
      </Specimen>
      <Specimen label="L · the full row">
        <AtWorkNow {...atWork} size="L" aria-label="At work now, large" />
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
          <AtWorkNow {...atWork} size="phone" />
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
    <AskedByYou
      {...storyAskedByYouInput}
      records={status === "ready" ? storyAskedByYouInput.records : []}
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
        <AtWorkNow {...atWork} size="M" />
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
  play: async ({ canvasElement, userEvent }) => {
    const trigger = canvasElement.querySelector<HTMLElement>(
      '[data-grid-item="changes"] [aria-haspopup]',
    );
    if (!trigger) throw new Error("Expected widget options trigger");
    await userEvent.click(trigger);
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
  items: [{ key: "agents", id: "at-work-now", size: "S" }],
};

function OpsBoard() {
  const [addedToHome, setAddedToHome] = useState(false);
  const [toaster] = useState(createToaster);
  const widgets = {
    "at-work-now": {
      title: "At work now",
      icon: Activity,
      menu: () => ({
        onAddToHome: () => {
          setAddedToHome(true);
          toaster.dismiss();
          toaster("Added At work now to your Home", {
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
        <AtWorkNow
          {...frameProps}
          {...atWork}
          scopeIds={["research"]}
          seeAll={{ href: `/${world.org.slug}/research/tasks` }}
        />
      ),
    },
  } satisfies Record<string, WidgetGridDefinition>;

  return (
    <>
      <WidgetGrid
        className={styles.single}
        context="overview"
        spaceName={space("research")?.name}
        showHeader={false}
        compactOnNarrow={false}
        editable={false}
        value={overview}
        widgets={widgets}
      />
      <VisuallyHidden role="status">
        {addedToHome ? "At work now is on your Home" : ""}
      </VisuallyHidden>
      <WidgetToast toaster={toaster} />
    </>
  );
}

export const SpaceMenu: Story = {
  render: () => <OpsBoard />,
  play: async ({ canvasElement, userEvent }) => {
    const trigger = canvasElement.querySelector<HTMLElement>(
      '[data-grid-item="agents"] [aria-haspopup]',
    );
    if (!trigger) throw new Error("Expected widget options trigger");
    await userEvent.click(trigger);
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
