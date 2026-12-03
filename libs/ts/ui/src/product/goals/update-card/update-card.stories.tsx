import type { Meta, StoryObj } from "@storybook/react-vite";
import { History as HistoryIcon, MessageSquare } from "lucide-react";
import { useId, useState, type ReactNode } from "react";
import {
  SegmentedControl,
  SegmentedControlItem,
} from "../../../primitives/segmented-control";
import { Tray, TrayHeader } from "../../../primitives/tray";
import { cx } from "../../../styles/cx";
import { NowLine as TaskNowLine } from "../../tasks/now-line";
import { PhoneStoryShell } from "../../story-data/phone-story-shell";
import { agent, space, world } from "../../story-data/world";
import {
  UpdateCard,
  type UpdateCardProps,
  type UpdateDate,
  type UpdateRecord,
} from "./update-card";
import styles from "./update-card-stories.module.css";

type LatestProps = Extract<UpdateCardProps, { variant?: "latest" }>;

function fixture<T>(value: T | undefined): T {
  if (value === undefined)
    throw new Error(
      "Goal updates need shared work, the reporting agent and its Space.",
    );
  return value;
}
const onboarding = fixture(
  world.goals.find(({ name }) => name === "Crew launch"),
);
const support = fixture(
  world.goals.find(({ name }) => name === "Q4 customer stories"),
);
const docs = fixture(
  world.goals.find(({ name }) => name === "Crew launch webinar"),
);
const harbor = fixture(agent("harbor"));
const quill = fixture(agent("quill"));
const ops = fixture(space(onboarding.space));
const pricing = fixture(space(docs.space));
const date = (day: number): UpdateDate => ({
  dateTime: `2026-11-${String(day).padStart(2, "0")}`,
  label: `Nov ${String(day)}`,
});
const nextDue = date(23);
const onboardingRecords = [
  {
    author: harbor.name,
    date: date(16),
    reportedState: "on",
    text: "List signed off; Crew launch preview drafted",
  },
  {
    author: harbor.name,
    date: date(9),
    reportedState: "on",
    text: "Partner list collected",
  },
] as const satisfies readonly UpdateRecord[];

const latest: LatestProps = {
  goal: { name: support.name, space: ops.name },
  derivedState: support.state,
  update: {
    author: harbor.name,
    date: date(19),
    reportedState: "on",
    text: "Refund macros are in every refund reply; the rating check waits on next week's report.",
    age: "2 d",
    harness: harbor.harness,
  },
  nextDue: date(24),
};

const onboardingLatest: LatestProps = {
  goal: { name: onboarding.name, space: ops.name },
  derivedState: onboarding.state,
  update: { ...onboardingRecords[0], age: "5 d", harness: harbor.harness },
  nextDue,
};
const disagreement: LatestProps = {
  ...onboardingLatest,
  reason: "Off track comes from the checks: C-2 failed on Nov 19.",
};
const docsDemo = { name: docs.name, space: `Demo copy · ${pricing.name}` };

const frames = {
  Latest: latest,
  History: { ...onboardingLatest, history: [onboardingRecords[1]] },
  Missing: {
    variant: "missing",
    goal: docsDemo,
    derivedState: docs.state,
    due: date(14),
    author: quill.name,
  },
  New: { variant: "new", goal: docsDemo, due: nextDue, author: quill.name },
  Disagreement: disagreement,
  "Now line": { ...disagreement, nowLine: <WorkingNow /> },
} satisfies Record<string, UpdateCardProps>;

type Frame = keyof typeof frames;

function WorkingNow() {
  return (
    <TaskNowLine
      state="working"
      what="Fixing the Crew launch preview"
      size="compact"
      detail="T-47, T-48"
    />
  );
}

function UpdatesTray({
  children,
  className,
  history = false,
  heading = history ? "Updates" : "Latest update",
}: {
  children: ReactNode;
  className?: string;
  history?: boolean;
  heading?: string;
}) {
  return (
    <Tray className={cx(styles.tray, className)}>
      <TrayHeader
        icon={history ? HistoryIcon : MessageSquare}
        heading={<h2>{heading}</h2>}
      />
      {children}
    </Tray>
  );
}

function FramePreview({ frame }: { frame: Frame }) {
  return (
    <UpdatesTray history={frame === "History"}>
      <UpdateCard {...frames[frame]} />
    </UpdatesTray>
  );
}

function FrameSelector() {
  const [frame, setFrame] = useState<Frame>("Latest");
  const id = useId();

  return (
    <div className={styles.selectorStory}>
      <div className={styles.selector}>
        <span className={styles.selectorLabel} id={id}>
          Frame
        </span>
        <SegmentedControl
          aria-labelledby={id}
          className={styles.segments}
          value={frame}
          onValueChange={(value) => {
            setFrame(value as Frame);
          }}
        >
          {(Object.keys(frames) as Frame[]).map((name) => (
            <SegmentedControlItem
              className={styles.segment}
              key={name}
              value={name}
            >
              {name}
            </SegmentedControlItem>
          ))}
        </SegmentedControl>
      </div>
      <FramePreview frame={frame} />
      <span className={styles.visuallyHidden} role="status">
        {frame} frame
      </span>
    </div>
  );
}

const meta = {
  title: "Product/Goals/UpdateCard",
  component: UpdateCard,
} satisfies Meta<typeof UpdateCard>;

export default meta;
type Story = StoryObj;

export const Latest: Story = { render: () => <FrameSelector /> };

export const History: Story = {
  render: () => <FramePreview frame="History" />,
};

export const Missing: Story = {
  render: () => <FramePreview frame="Missing" />,
};

export const EmptySlot: Story = { render: () => <FramePreview frame="New" /> };

export const Disagreement: Story = {
  render: () => <FramePreview frame="Disagreement" />,
};

export const NowLine: Story = {
  render: () => <FramePreview frame="Now line" />,
};

export const HistoryRows: Story = {
  render: () => (
    <UpdatesTray history heading={`${onboarding.name}, updates`}>
      <UpdateCard
        variant="history"
        history={onboardingRecords}
        nextDue={nextDue}
      />
    </UpdatesTray>
  ),
};

export const Phone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <PhoneStoryShell
      tab="Spaces"
      push={{ back: "Goals", title: "Crew launch" }}
    >
      <UpdatesTray className={styles.phoneTray}>
        <UpdateCard {...disagreement} className={styles.phoneCard} />
      </UpdatesTray>
    </PhoneStoryShell>
  ),
};

export const WorstCase: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <UpdatesTray>
      <UpdateCard
        {...disagreement}
        goal={{ name: "Müller GmbH · International customer onboarding" }}
        update={{
          ...disagreement.update,
          author: "Aleksandra Wiśniewska-Kowalczyk",
          text: "Müller GmbH signed off the new materials. The next email will go to partnerships.onboarding@internationalcustomeroperations.example.com after the accessibility review.",
        }}
        history={[
          onboardingRecords[1],
          { ...onboardingRecords[1], text: "The first draft went to Elena." },
        ]}
      />
    </UpdatesTray>
  ),
};
