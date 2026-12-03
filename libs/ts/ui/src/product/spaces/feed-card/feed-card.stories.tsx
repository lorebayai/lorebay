"use client";

import { PhoneStoryShell } from "../../story-data/phone-story-shell";
import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  Collapsible,
  CollapsiblePanel,
  CollapsibleTrigger,
} from "@ui-sdk/react/collapsible";
import { Building2, Check, ChevronDown, Wrench } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { Icon } from "../../../icon";
import { Button } from "../../../primitives/button";
import { Tile } from "../../../primitives/tile";
import {
  createToaster,
  Toast,
  ToastAction,
  ToastRegion,
  ToastTitle,
} from "../../../primitives/toast";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { StatusLabel } from "../../shared/status-label";
import { FeedCard, type GroupedFeedCardProps } from "./feed-card";
import {
  compactSamples,
  earlierChange,
  feedNames,
  fiveHours,
  justNow,
  november19,
  openFileContext,
  opsChanges,
  postedChanges,
  twoHours,
  worstChanges,
} from "./feed-card-story-data";
import styles from "./feed-card-stories.module.css";

const meta = {
  title: "Product/Spaces/FeedCard",
  component: FeedCard,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof FeedCard>;

export default meta;
type Story = StoryObj;

const topics = {
  task: {
    code: "T-41",
    title: "Refunds batch 3",
    context: "Customer research",
    contextIcon: Wrench,
    time: twoHours,
    changes: postedChanges,
    muteActor: feedNames.harbor,
  },
  space: {
    title: "Customer research",
    context: "outside any goal or task",
    contextIcon: Wrench,
    time: fiveHours,
    changes: opsChanges,
    muteActor: feedNames.tide,
  },
  worst: {
    title: feedNames.longEntry,
    code: "T-1284",
    context: feedNames.longOrg,
    contextIcon: Building2,
    tone: "tint-2",
    time: justNow,
    changes: worstChanges,
    muteActor: feedNames.longAgent,
  },
  earlier: {
    title: "Crew launch",
    code: "G-1",
    context: "Customer research",
    contextIcon: Wrench,
    time: november19,
    changes: [earlierChange],
    muteActor: feedNames.harbor,
  },
} satisfies Record<string, GroupedFeedCardProps>;

type Topic = keyof typeof topics;
type FeedSceneProps = { state?: "demo" | "caught" | "worst"; phone?: boolean };

function FeedScene({ state = "demo", phone = false }: FeedSceneProps) {
  const current: readonly Topic[] =
    state === "caught" ? [] : state === "worst" ? ["worst"] : ["task", "space"];
  const [seen, setSeen] = useState<readonly Topic[]>(["earlier"]);
  const [markedAllSeen, setMarkedAllSeen] = useState(false);
  const [muted, setMuted] = useState<readonly Topic[]>([]);
  const [announcement, setAnnouncement] = useState("");
  const [toaster] = useState(() => createToaster({ duration: 10_000 }));
  const heading = useRef<HTMLHeadingElement>(null);
  const cards = useRef<Record<string, HTMLDivElement | null>>({});

  useEffect(
    () => () => {
      toaster.dismiss();
    },
    [toaster],
  );

  function focusMenu(topic: Topic | undefined) {
    requestAnimationFrame(() => {
      const target =
        topic &&
        cards.current[topic]?.querySelector<HTMLButtonElement>(
          '[aria-haspopup="menu"]',
        );
      (target || heading.current)?.focus({ preventScroll: true });
    });
  }

  function showToast(message: string, undo?: () => void) {
    toaster.dismiss();
    toaster(message, {
      action: undo ? { label: "Undo", onAction: undo } : undefined,
    });
  }

  function markAllSeen() {
    const previous = seen;
    setSeen([...new Set([...seen, ...current])]);
    setMarkedAllSeen(true);
    focusMenu(undefined);
    showToast("Marked every card seen.", () => {
      setSeen(previous);
      setMarkedAllSeen(false);
    });
  }

  function mute(topic: Topic, who: string) {
    setMuted((previous) => [...previous, topic]);
    focusMenu(
      current.find(
        (candidate) => candidate !== topic && !muted.includes(candidate),
      ),
    );
    showToast(`You muted ${who} in your Feed.`, () => {
      setMuted((previous) =>
        previous.filter((candidate) => candidate !== topic),
      );
      focusMenu(topic);
    });
  }

  function renderCard(topic: Topic) {
    const data = topics[topic];

    return (
      <FeedCard
        {...data}
        key={topic}
        ref={(node) => {
          cards.current[topic] = node;
        }}
        seen={seen.includes(topic)}
        muted={muted.includes(topic)}
        onMarkSeen={() => {
          setSeen((previous) => [...previous, topic]);
          setAnnouncement(`Marked ${data.title} seen.`);
        }}
        onMute={() => {
          mute(topic, data.muteActor);
        }}
      />
    );
  }

  return (
    <div className={styles.feed} data-size={phone ? "phone" : undefined}>
      <openFileContext.Provider
        value={(name) => {
          showToast(`Opens ${name}.`);
        }}
      >
        <header className={styles.feedHeader}>
          <h2 ref={heading} tabIndex={-1}>
            Feed
          </h2>
          {current.length > 0 && !markedAllSeen && (
            <Button type="button" onClick={markAllSeen}>
              Mark all seen
            </Button>
          )}
        </header>
        {current.length > 0 ? (
          <>
            <p className={styles.divider}>
              Since you looked · {state === "worst" ? "1,284" : "4"} changes
            </p>
            {current.map(renderCard)}
            <p className={styles.divider} data-end="">
              <Icon icon={Check} />
              You're caught up
            </p>
          </>
        ) : (
          <div className={styles.caught}>
            <span className={styles.caughtMark}>
              <Icon icon={Check} size="md" />
            </span>
            <p>You're caught up</p>
            <p>Nothing changed in your spaces since you looked this morning.</p>
          </div>
        )}
        <Collapsible className={styles.earlier}>
          <CollapsibleTrigger
            className={styles.earlierButton}
            render={
              <Button
                type="button"
                size="sm"
                variant="ghost"
                trailingIcon={ChevronDown}
              />
            }
          >
            {({ open }) => (open ? "Hide earlier" : "Earlier")}
          </CollapsibleTrigger>
          <CollapsiblePanel className={styles.earlierPanel}>
            {renderCard("earlier")}
          </CollapsiblePanel>
        </Collapsible>
        <VisuallyHidden role="status">{announcement}</VisuallyHidden>
      </openFileContext.Provider>
      <ToastRegion toaster={toaster}>
        {() => (
          <Toast>
            <ToastTitle />
            <ToastAction />
          </Toast>
        )}
      </ToastRegion>
    </div>
  );
}

export const SentenceAndFigure: Story = { render: () => <FeedScene /> };
export const CaughtUp: Story = { render: () => <FeedScene state="caught" /> };
export const OnPhone: Story = {
  globals: { viewport: { value: "phone" } },
  render: () => (
    <div className={styles.phone}>
      <PhoneStoryShell tab="Feed">
        <FeedScene phone />
      </PhoneStoryShell>
    </div>
  ),
};
export const WorstCase: Story = { render: () => <FeedScene state="worst" /> };

export const CompactKinds: Story = {
  render: () => (
    <div className={styles.compactRows}>
      {compactSamples.map(({ kind, headline, space, name, tone }, index) => (
        <FeedCard
          key={kind}
          variant="compact"
          size={index < 2 ? "sm" : index < 5 ? "md" : "lg"}
          kind={kind}
          headline={headline}
          space={space}
          actor={<Tile size="sm" letter={name.slice(0, 1)} tone={tone} />}
          byline={<strong>{name}</strong>}
          status={
            kind === "Goal" ? (
              <StatusLabel object="goal" state="achieved" />
            ) : undefined
          }
          figure={kind === "Goal" ? earlierChange.figure : undefined}
          time={twoHours}
          seen={index === 5}
        />
      ))}
    </div>
  ),
};
