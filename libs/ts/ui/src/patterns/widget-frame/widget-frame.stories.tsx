"use client";

import type { Meta, StoryObj } from "@storybook/react-vite";
import { Calendar, Coins, History, Inbox, Target } from "lucide-react";
import { useState } from "react";
import { Button } from "../../primitives/button";
import {
  Toast,
  ToastAction,
  ToastRegion,
  ToastTitle,
  createToaster,
} from "../../primitives/toast";
import { VisuallyHidden } from "../../primitives/visually-hidden";
import {
  WidgetFrame,
  type WidgetFrameDesktopSize,
  type WidgetFrameSize,
  type WidgetFrameState,
} from "./widget-frame";
import styles from "./widget-frame.stories.module.css";

const meta = {
  title: "Patterns/Widgets/WidgetFrame",
  component: WidgetFrame,
  tags: ["autodocs"],
} satisfies Meta<typeof WidgetFrame>;

export default meta;
type Story = StoryObj;

function TitleActionExample({ phone = false }: { phone?: boolean }) {
  const [opened, setOpened] = useState(false);
  return (
    <main>
      <h1>Crew launch</h1>
      <WidgetFrame
        title={
          phone
            ? "Kundendienstvereinbarungsdokumentationsfreigabe · ملفات الإطلاق"
            : "Goals"
        }
        headingLevel={2}
        icon={Target}
        size={phone ? "phone" : "M"}
        onTitleOpen={() => {
          setOpened(true);
        }}
      >
        <p role="status">{opened ? "Opened" : "3 goals"}</p>
      </WidgetFrame>
    </main>
  );
}

export const WithOpen: Story = { render: () => <TitleActionExample /> };
export const WithOpenOnPhone: Story = {
  render: () => <TitleActionExample phone />,
};

const goalOrders = [
  { value: "health", label: "Worst health first" },
  { value: "deadline", label: "Nearest deadline" },
];

const changeOrders = [
  { value: "changes", label: "Most change" },
  { value: "kind", label: "By kind" },
];

function GoalPreview({
  size,
  order = "health",
}: {
  size: WidgetFrameSize;
  order?: string;
}) {
  const compact = size === "S" || size === "phone";
  const goals =
    order === "deadline"
      ? ["Customer interview round", "Crew launch"]
      : ["Crew launch", "Customer interview round"];
  return (
    <>
      {compact ? (
        <div className={styles.goalSummary}>
          <p>
            <strong>1 off track</strong> · 0 at risk · <strong>1</strong> on
            track
          </p>
          <div className={styles.split} aria-hidden="true" />
        </div>
      ) : (
        <div className={styles.ringSummary}>
          <span className={styles.ring} aria-hidden="true" />
          <p>
            <strong>1 of 2 on track.</strong> One is off track.
          </p>
        </div>
      )}
      <ul className={styles.rows}>
        {goals.map((name) => {
          const onboarding = name === "Crew launch";
          return (
            <li key={name} data-history={size === "L" || undefined}>
              <div>
                <h4>{name}</h4>
                <p>{onboarding ? "C-2 failed · Nov 19" : "due Nov 30"}</p>
              </div>
              <span
                className={styles.status}
                data-off-track={onboarding || undefined}
              >
                {onboarding ? "Off track" : "On track"}
              </span>
              <div className={styles.progress}>
                <span
                  data-onboarding={onboarding || undefined}
                  aria-hidden="true"
                />
                {onboarding ? "1 of 4" : "4 of 5"}
              </div>
              {size === "L" && (
                <span
                  className={styles.history}
                  role="img"
                  aria-label={
                    onboarding ? "Off track this week" : "On track this week"
                  }
                />
              )}
            </li>
          );
        })}
      </ul>
      <p className={styles.legend}>
        <span>Passed</span>
        <span>Claimed pass</span>
        <span>Not checked</span>
      </p>
    </>
  );
}

function Goals({ size }: { size: WidgetFrameSize }) {
  const [order, setOrder] = useState("health");
  const [expanded, setExpanded] = useState(false);
  return (
    <WidgetFrame
      title="My goals"
      aria-label={size === "phone" ? undefined : `My goals, size ${size}`}
      icon={Target}
      size={size}
      menu={{
        order: { value: order, options: goalOrders, onChange: setOrder },
        remove: {
          label: "Remove from Home",
          onRemove: () => {
            setExpanded(false);
          },
        },
      }}
      seeAll={{
        label: "See all 2 goals",
        onClick: () => {
          setExpanded(true);
        },
      }}
    >
      <GoalPreview size={size} order={order} />
      {expanded && <p role="status">All 2 goals are visible.</p>}
    </WidgetFrame>
  );
}

export const Sizes: Story = {
  render: () => (
    <div className={styles.sizes}>
      <div>
        <Goals size="S" />
      </div>
      <div>
        <Goals size="M" />
      </div>
      <div>
        <Goals size="L" />
      </div>
    </div>
  ),
};

export const Phone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <div className={styles.phone}>
      <Goals size="phone" />
    </div>
  ),
};

function Spend({ state }: { state: WidgetFrameState }) {
  return (
    <WidgetFrame
      title="Agent spend"
      aria-label={
        state.kind === "empty" && state.illustration === false
          ? "Agent spend, empty without illustration"
          : `Agent spend, ${state.kind}`
      }
      icon={Coins}
      size="S"
      state={state}
      loadingPlaceholder={<div className={styles.loadedSpend} />}
    >
      <div className={styles.spend}>
        <div>
          <p>$38.10</p>
          <span>today</span>
        </div>
        <span className={styles.spendMarks} aria-hidden="true" />
      </div>
      <p className={styles.muted}>1 on a subscription · 1 not reporting</p>
    </WidgetFrame>
  );
}

function RetryPreview() {
  const [failed, setFailed] = useState(true);
  return (
    <WidgetFrame
      title="Waiting on you"
      icon={Inbox}
      size="S"
      state={
        failed
          ? {
              kind: "failed",
              onRetry: () => {
                setFailed(false);
              },
            }
          : { kind: "ready" }
      }
      cardClassName={styles.retryCard}
      seeAll={{ label: "See all 2 requests", href: "#requests" }}
    >
      <div id="requests">
        <p className={styles.lead}>2 requests need your answer.</p>
        <ul className={styles.simpleRows}>
          <li>Refund order #4821 in full?</li>
          <li>Approve the new deploy checklist?</li>
        </ul>
      </div>
    </WidgetFrame>
  );
}

export const States: Story = {
  render: () => (
    <div className={styles.states}>
      <Spend state={{ kind: "loading" }} />
      <RetryPreview />
      <Spend state={{ kind: "empty", message: "Nothing reported yet" }} />
      <Spend state={{ kind: "stale", age: "2 h" }} />
      <Spend
        state={{
          kind: "empty",
          illustration: false,
          message: "Nothing reported yet",
        }}
      />
    </div>
  ),
};

export const LoadingShapes: Story = {
  render: () => (
    <div className={styles.states}>
      <WidgetFrame
        title="Waiting on you"
        icon={Inbox}
        size="S"
        state={{ kind: "loading", shape: "rows" }}
        loadingPlaceholder={<div className={styles.retryCard} />}
      />
      <WidgetFrame
        title="Done lately"
        icon={Target}
        size="S"
        state={{ kind: "loading", shape: "stat" }}
      />
    </div>
  ),
};

export const EmptyBesideReady: Story = {
  render: () => (
    <div className={styles.inRow}>
      <Goals size="M" />
      <Spend state={{ kind: "empty", message: "Nothing reported yet" }} />
    </div>
  ),
};

export const EmptyContentOnPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <main className={styles.states}>
      <h1>Partner launch</h1>
      <WidgetFrame
        title="Goals"
        icon={Target}
        size="phone"
        headingLevel={2}
        state={{
          kind: "empty",
          content: (
            <Button size="page-action" variant="ghost">
              New goal
            </Button>
          ),
        }}
      />
      <WidgetFrame
        title="Deadlines"
        icon={Calendar}
        size="phone"
        headingLevel={2}
        state={{ kind: "empty", content: <span>No deadlines</span> }}
      />
    </main>
  ),
};

function MenuPreview({
  context,
  disabled = false,
}: {
  context: "home" | "space" | "phone";
  disabled?: boolean;
}) {
  const [size, setSize] = useState<WidgetFrameDesktopSize>("S");
  const [order, setOrder] = useState(context === "home" ? "changes" : "health");
  const [first, setFirst] = useState(true);
  const [removed, setRemoved] = useState(false);
  const [added, setAdded] = useState(false);
  const [toaster] = useState(() => createToaster());
  const home = context === "home";
  const shownSize = context === "phone" ? "phone" : size;
  const frame = (
    <WidgetFrame
      key="changes"
      title={home ? "Since you looked" : "Goals"}
      icon={home ? History : Target}
      size={shownSize}
      menu={{
        disabled,
        order: {
          value: order,
          options: home ? changeOrders : goalOrders,
          onChange: setOrder,
        },
        layout: home
          ? {
              first,
              last: !first,
              onMove: (direction) => {
                setFirst(direction === "up");
              },
              onResize: setSize,
              sizes: ["S", "M"],
            }
          : undefined,
        remove: home
          ? {
              label: "Remove from Home",
              onRemove: () => {
                setRemoved(true);
                toaster("Removed Since you looked from Home", {
                  duration: 10000,
                  action: {
                    label: "Undo",
                    onAction: () => {
                      setRemoved(false);
                    },
                  },
                });
              },
            }
          : undefined,
        onAddToHome:
          !home && !added
            ? () => {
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
              }
            : undefined,
      }}
      seeAll={
        home
          ? { label: "See all in Feed", href: "#changes" }
          : { label: "See all 2 goals", href: "#goal-list" }
      }
    >
      {home ? (
        <div className={styles.changes} id="changes">
          <p className={styles.lead}>
            19 changes <span>in 3 spaces</span>
          </p>
          <span className={styles.changeBar} aria-hidden="true" />
          <p>
            {order === "kind"
              ? "5 goal updates · 7 results · 3 Knowledge changes"
              : "5 goal updates · 7 results · 4 new tasks · 3 Knowledge changes"}
          </p>
        </div>
      ) : (
        <div id="goal-list">
          <GoalPreview size={shownSize} order={order} />
        </div>
      )}
    </WidgetFrame>
  );
  return (
    <>
      <div className={styles.menuPreview} data-size={shownSize}>
        {home && !first && <Week key="this-week" />}
        {!removed && frame}
        {home && first && <Week key="this-week" />}
        {removed && (
          <VisuallyHidden role="status">
            Since you looked was removed from Home.
          </VisuallyHidden>
        )}
      </div>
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

export const HomeMenu: Story = { render: () => <MenuPreview context="home" /> };
export const SpaceMenu: Story = {
  render: () => <MenuPreview context="space" />,
};
export const PhoneMenu: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <MenuPreview context="phone" />,
};
export const DisabledMenu: Story = {
  render: () => <MenuPreview context="home" disabled />,
};

function Week({
  scoped = false,
  wide = false,
}: {
  scoped?: boolean;
  wide?: boolean;
}) {
  const [scope, setScope] = useState(scoped);
  const [removed, setRemoved] = useState(false);
  const label = wide
    ? "Müller GmbH · International Customer Operations and Infrastructure"
    : "Customer research";
  return (
    <div className={styles.single}>
      {!removed && (
        <WidgetFrame
          title={
            wide
              ? "Deadlines for international customer operations and infrastructure"
              : "This week"
          }
          icon={Calendar}
          size="S"
          scope={
            scope
              ? [
                  {
                    id: "research",
                    label,
                    clearLabel: `Show every space, not only ${label}`,
                    onClear: () => {
                      setScope(false);
                    },
                  },
                ]
              : undefined
          }
          menu={{
            remove: {
              label: "Remove from Home",
              onRemove: () => {
                setRemoved(true);
              },
            },
          }}
        >
          <p className={styles.lead}>
            {scope ? "2 deadlines." : "3 deadlines."}{" "}
            <span>The first is today, by 5:00 PM.</span>
          </p>
          <ul className={styles.simpleRows}>
            <li>
              Refund order #4821 in full?
              <p>Customer research · Harbor asks you · today by 5:00 PM</p>
            </li>
            <li>
              Q4 customer stories due<p>Customer research · Miles · in 6 d</p>
            </li>
            {!scope && (
              <li>
                Review the new deploy checklist
                <p>Customer research · Priya · in 6 d</p>
              </li>
            )}
          </ul>
          {scoped && !scope && (
            <VisuallyHidden role="status">
              This week shows every space.
            </VisuallyHidden>
          )}
        </WidgetFrame>
      )}
      {removed && (
        <Button
          onClick={() => {
            setRemoved(false);
          }}
        >
          Restore This week
        </Button>
      )}
    </div>
  );
}

export const Scoped: Story = { render: () => <Week scoped /> };
export const WorstCase: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <Week scoped wide />,
};
