import {
  policyVersions,
  policyHistoryContext,
  invoiceHistory,
} from "../story-data/history-examples";
import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  ChevronDown,
  History,
  House,
  Inbox,
  Layers,
  Newspaper,
  Search,
  User,
  Wrench,
} from "lucide-react";
import { Icon } from "../../icon";
import { Banner } from "../../patterns/banner";
import { Badge } from "../../primitives/badge";
import { Tile } from "../../primitives/tile";
import { Timeline } from "../../primitives/timeline";
import {
  FileVersionsExample,
  HistoryExample,
} from "../../primitives/timeline/timeline.examples";
import styles from "../../primitives/timeline/timeline-stories.module.css";
import { HarnessLogo } from "../agents/harness-logo";
import { AgentMark } from "../shared/agent-mark";
import { Tombstone } from "../shared/tombstone";
import { world } from "../story-data/world";

const meta = {
  title: "Product/Compositions/Timeline",
  component: Timeline,
  args: { entries: [] },
  parameters: { layout: "fullscreen", controls: { disable: true } },
} satisfies Meta<typeof Timeline>;

export default meta;
type Story = StoryObj<typeof meta>;

const harbor = world.agents.find(({ id }) => id === "harbor");
const scout = world.agents.find(({ id }) => id === "scout");
const entry = world.knowledge.find(({ title }) => title === "Refund policy");
const file = world.files.find(
  ({ name }) => name === "tidewater-invoice-oct.pdf",
);

function restored(version: number) {
  return (
    <Banner
      className={styles.banner}
      tone="neutral"
      icon={History}
      titleElement="span"
      title={`Restoring v${String(version)} proposed a change.`}
    >
      It waits for review like any change.
    </Banner>
  );
}

const renderErased: NonNullable<
  Parameters<typeof HistoryExample>[0]["renderErased"]
> = ({ id, actor, date, reason }) => (
  <Tombstone
    subject={id}
    actor={actor}
    date={date}
    reason={reason}
    showIcon={false}
  />
);

const harness = (
  <HarnessLogo harness={harbor?.harness} namedBy={null} presentation="icon" />
);

const tabs = [
  { name: "Home", icon: House },
  { name: "Inbox", icon: Inbox },
  { name: "Feed", icon: Newspaper },
  { name: "Spaces", icon: Layers },
  { name: "Me", icon: User },
];

function PhoneChrome() {
  return (
    <>
      <div className={styles.phoneIdentity}>
        <Tile icon={Wrench} size="phone" tone="tint-1" />
        <div className={styles.phoneName}>
          <strong>
            Ops <Icon icon={ChevronDown} />
          </strong>
          <small>Rowanfield</small>
        </div>
        <Icon icon={Search} size="md" />
      </div>
      <div
        className={styles.phoneSections}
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
      <div className={styles.phoneTabs}>
        {tabs.map(({ name, icon }) => (
          <span
            key={name}
            aria-current={name === "Spaces" ? "page" : undefined}
          >
            <Icon icon={icon} size="md" />
            {name}
            {name === "Inbox" && (
              <Badge size="sm" count={3} className={styles.phoneBadge} />
            )}
          </span>
        ))}
      </div>
    </>
  );
}

export const KnowledgeHistory: Story = {
  render: () => (
    <HistoryExample
      title={entry?.title}
      records={policyVersions}
      currentContext={policyHistoryContext}
      harness={harness}
      renderRestored={restored}
      renderErased={renderErased}
    />
  ),
};

export const KnowledgeHistoryOnPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <HistoryExample
      title={entry?.title}
      records={policyVersions}
      currentContext={policyHistoryContext}
      harness={harness}
      phone={<PhoneChrome />}
      renderRestored={restored}
      renderErased={renderErased}
    />
  ),
};

export const FileVersions: Story = {
  render: () => (
    <FileVersionsExample
      file={file?.name}
      size={file?.size}
      fileHistory={invoiceHistory}
      erased={
        <Tombstone
          variant="file-version"
          subject="v1"
          actor={invoiceHistory.erased.author}
          date={invoiceHistory.erased.date}
          reason={invoiceHistory.erased.reason}
        />
      }
      mark={<AgentMark name={scout?.name ?? "Scout"} tone="tint-2" />}
    />
  ),
};
