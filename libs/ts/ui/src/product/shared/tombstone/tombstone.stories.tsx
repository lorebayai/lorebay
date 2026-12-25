import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  ChevronDown,
  House,
  Inbox,
  Layers,
  Newspaper,
  Search,
  User,
  Wrench,
} from "lucide-react";
import type { ReactNode } from "react";
import { Icon } from "../../../icon";
import { Badge } from "../../../primitives/badge";
import { Card } from "../../../primitives/card";
import { Notice } from "../../../primitives/notice";
import { Tile } from "../../../primitives/tile";
import phoneStyles from "../../../primitives/timeline/timeline-stories.module.css";
import { Tray } from "../../../primitives/tray";
import { cx } from "../../../styles/cx";
import { HarnessLogo } from "../../agents/harness-logo";
import { world } from "../../story-data/world";
import { StatusLabel } from "../status-label";
import { Tombstone, TombstoneRun } from "./tombstone";
import styles from "./tombstone-stories.module.css";

const meta = {
  title: "Product/Shared/Tombstone",
  component: Tombstone,
  args: {
    subject: "v2",
    actor: "Elena",
    date: { label: "Nov 19", dateTime: "2026-11-19" },
    reason: "old drafts",
  },
  parameters: { layout: "fullscreen", controls: { disable: true } },
} satisfies Meta<typeof Tombstone>;

export default meta;
type Story = StoryObj<typeof meta>;

const erasureDate = meta.args.date;

function Record({ children }: { children: ReactNode }) {
  return <p className={styles.record}>{children}</p>;
}

function HistoryRecords({ children }: { children: ReactNode }) {
  return (
    <>
      <Record>
        <b>v3</b> · Nov 12 · written by Miles
      </Record>
      {children}
      <Record>
        <b>v1</b> · Oct 2 · written by Miles
      </Record>
    </>
  );
}

function Stage({
  label,
  children,
  notice,
  run,
}: {
  label: string;
  children: ReactNode;
  notice?: boolean;
  run?: boolean;
}) {
  return (
    <div className={styles.stage} data-run={run || undefined}>
      <p className={styles.label}>{label}</p>
      <Tray>
        <Card className={styles.sheet} data-tombstone-sheet="">
          {children}
        </Card>
      </Tray>
      {notice && (
        <Notice className={styles.notice}>
          Never a link and never an action: Lorebay keeps no trash and no
          restore window.
        </Notice>
      )}
    </div>
  );
}

export const InTimeline: Story = {
  render: (args) => (
    <Stage label="In the Timeline" notice>
      <HistoryRecords>
        <Tombstone {...args} />
      </HistoryRecords>
    </Stage>
  ),
};

export const FileVersions: Story = {
  render: () => (
    <Stage label="In a file’s versions">
      <Record>
        <b>v2</b> · Nov 19 · Scout · 180 KB
      </Record>
      <Tombstone
        variant="file-version"
        subject="v1"
        actor="Dana"
        date={erasureDate}
        reason="too large"
      />
    </Stage>
  ),
};

export const Proposal: Story = {
  render: () => (
    <Stage label="In a proposal">
      <Record>
        <b>Change from Harbor</b>{" "}
        <StatusLabel
          className={styles.status}
          object="review"
          state="to-review"
        />
      </Record>
      <Tombstone
        variant="proposal"
        subject="Change"
        actor="Miles"
        date={erasureDate}
      />
    </Stage>
  ),
};

export const CommentThread: Story = {
  render: () => (
    <Stage label="In a comment thread">
      <Record>
        <b>Priya</b> · Is the cap per order or per day?
      </Record>
      <Tombstone variant="comment" actor="Dana" date={erasureDate} />
      <Record>
        <b>Elena</b> · Per order.
      </Record>
    </Stage>
  ),
};

const tabs = [
  { name: "Home", icon: House },
  { name: "Inbox", icon: Inbox },
  { name: "Feed", icon: Newspaper },
  { name: "Spaces", icon: Layers },
  { name: "Me", icon: User },
];

export const OnPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: (args) => (
    <div
      className={cx(phoneStyles.phone, styles.phone)}
      data-tombstone-phone=""
    >
      <div className={phoneStyles.phoneIdentity}>
        <Tile icon={Wrench} size="phone" tone="tint-1" />
        <div className={phoneStyles.phoneName}>
          <strong>
            Ops <Icon icon={ChevronDown} />
          </strong>
          <small>Rowanfield</small>
        </div>
        <Icon icon={Search} size="md" />
      </div>
      <div
        className={phoneStyles.phoneSections}
        role="region"
        aria-label="Ops sections"
        tabIndex={0}
      >
        {["Overview", "Goals", "Tasks", "Knowledge", "Files", "Feed"].map(
          (section) => (
            <span
              key={section}
              aria-current={section === "Knowledge" ? "page" : undefined}
            >
              {section}
            </span>
          ),
        )}
      </div>
      <div className={phoneStyles.phoneTabs}>
        {tabs.map(({ name, icon }) => (
          <span
            key={name}
            aria-current={name === "Spaces" ? "page" : undefined}
          >
            <Icon icon={icon} size="md" />
            {name}
            {name === "Inbox" && (
              <Badge size="sm" count={3} className={phoneStyles.phoneBadge} />
            )}
          </span>
        ))}
      </div>
      <div className={styles.phoneBody}>
        <Card className={styles.sheet} data-tombstone-sheet="">
          <HistoryRecords>
            <Tombstone {...args} />
          </HistoryRecords>
        </Card>
      </div>
    </div>
  ),
};

const harbor = world.agents.find(({ id }) => id === "harbor");

function RunExample({ open }: { open?: boolean }) {
  return (
    <Stage label="Customer research › Knowledge › Escalations › History" run>
      <Record>
        <b>v6</b> · Nov 20 · written by Harbor{" "}
        <HarnessLogo harness={harbor?.harness} namedBy="Harbor" />
      </Record>
      <TombstoneRun label="3 versions erased" date={erasureDate} open={open}>
        {["v5", "v4", "v3"].map((version) => (
          <Tombstone
            key={version}
            subject={version}
            actor="Elena"
            date={erasureDate}
            reason="old drafts"
          />
        ))}
      </TombstoneRun>
      <Record>
        <b>v2</b> · Oct 30 · written by Miles
      </Record>
    </Stage>
  );
}

export const RunClosed: Story = { render: () => <RunExample /> };

export const RunOpen: Story = { render: () => <RunExample open /> };

export const LongContent: Story = {
  render: () => (
    <Stage label="In the Timeline">
      <HistoryRecords>
        <Tombstone
          subject="v100"
          actor="Priya Narayanan · Rowanfield Support and Compliance"
          date={erasureDate}
          reason="Superseded by the corrected escalation thresholds for customers with annual service agreements."
        />
      </HistoryRecords>
    </Stage>
  ),
};
