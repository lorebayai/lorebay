import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  ChevronDown,
  Coins,
  Folder,
  House,
  Inbox,
  Layers,
  Link,
  ListChecks,
  Newspaper,
  Search,
  UserRound,
  Wrench,
} from "lucide-react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { Icon } from "../../../icon";
import { Breadcrumb } from "../../../patterns/breadcrumb";
import { Badge } from "../../../primitives/badge";
import { Button } from "../../../primitives/button";
import { Card } from "../../../primitives/card";
import { Input } from "../../../primitives/input";
import { Kbd } from "../../../primitives/kbd";
import {
  SegmentedControl,
  SegmentedControlItem,
} from "../../../primitives/segmented-control";
import { Tile } from "../../../primitives/tile";
import { Tray, TrayHeader } from "../../../primitives/tray";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { agent, space, world } from "../../story-data/world";
import { SamplePromptAction, SampleRows } from "./sample-rows";
import styles from "./sample-rows-stories.module.css";

const ops = {
  name: space("research")?.name ?? "Customer research",
  tint: space("research")?.tint ?? 1,
};
const harborName = agent("harbor")?.name ?? "Harbor";
const taskPrompt = `List the current tasks in ${ops.name} and summarize what needs my attention.`;
const readers = [
  { value: "none", label: "No agent here" },
  { value: "one", label: "One agent" },
  { value: "several", label: "Several" },
  { value: "viewer", label: "Viewer" },
] as const;
type Reader = (typeof readers)[number]["value"];

const sections = ["Overview", "Goals", "Tasks", "Knowledge", "Files", "Feed"];
const tabs = [
  { label: "Home", icon: House },
  { label: "Inbox", icon: Inbox },
  { label: "Feed", icon: Newspaper },
  { label: "Spaces", icon: Layers },
  { label: "Me", icon: UserRound },
];
const tones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;

function ConnectDemo({ size }: { size: "md" | "touch" }) {
  const [copied, setCopied] = useState(false);
  const timer = useRef<number | undefined>(undefined);
  useEffect(
    () => () => {
      window.clearTimeout(timer.current);
    },
    [],
  );

  return (
    <>
      <Button
        leadingIcon={Link}
        size={size}
        className={styles.connect}
        onClick={() => {
          if (timer.current !== undefined) return;
          setCopied(true);
          timer.current = window.setTimeout(() => {
            timer.current = undefined;
            setCopied(false);
          }, 1600);
        }}
      >
        {copied ? "Copied" : "Connect your tool"}
      </Button>
      <VisuallyHidden role="status">
        {copied ? "Prompt copied" : ""}
      </VisuallyHidden>
    </>
  );
}

function TaskSample({
  reader,
  phone = false,
}: {
  reader: Reader;
  phone?: boolean;
}) {
  const size = phone ? "touch" : "md";
  return (
    <>
      <SampleRows />
      <div className={styles.taskFooter}>
        <p>Agents add tasks as they work.</p>
        {reader === "none" && <ConnectDemo size={size} />}
        {(reader === "one" || reader === "several") && (
          <SamplePromptAction
            key={reader}
            prompt={taskPrompt}
            agentName={reader === "one" ? harborName : undefined}
            size={size}
          />
        )}
      </div>
    </>
  );
}

function PhoneTasks({ reader }: { reader: Reader }) {
  return (
    <div className={styles.phone}>
      <div className={styles.phoneHeader} aria-hidden="true">
        <Tile icon={Wrench} size="phone" tone={tones[ops.tint]} />
        <div className={styles.phoneName}>
          <strong>
            {ops.name} <Icon icon={ChevronDown} />
          </strong>
          <span>{world.org.name}</span>
        </div>
        <Icon icon={Search} />
      </div>
      <div className={styles.sections} aria-hidden="true">
        {sections.map((label) => (
          <span key={label} data-current={label === "Tasks"}>
            {label}
          </span>
        ))}
      </div>
      <div className={styles.phoneBody}>
        <h2>Tasks</h2>
        <TaskSample reader={reader} phone />
      </div>
      <div className={styles.tabs} aria-hidden="true">
        {tabs.map(({ label, icon }) => (
          <span key={label} data-current={label === "Spaces"}>
            <Icon icon={icon} size="md" />
            {label}
            {label === "Inbox" && (
              <Badge count={3} size="sm" placement="phone" />
            )}
          </span>
        ))}
      </div>
    </div>
  );
}

function SampleTray({
  variant,
  children,
}: {
  variant: "files" | "spend" | "tasks";
  children: ReactNode;
}) {
  const { icon, heading } = {
    files: { icon: Folder, heading: "Files" },
    spend: { icon: Coins, heading: "Spend" },
    tasks: { icon: ListChecks, heading: "Tasks" },
  }[variant];
  return (
    <Tray>
      <TrayHeader icon={icon} heading={<h2>{heading}</h2>} />
      <Card size="tight">{children}</Card>
    </Tray>
  );
}

function Labeled({ initialReader = "none" }: { initialReader?: Reader }) {
  const [reader, setReader] = useState(initialReader);
  return (
    <main className={styles.stage}>
      <SegmentedControl
        className={styles.reader}
        aria-label="Reader"
        value={reader}
        onValueChange={(value) => {
          const selected = readers.find((item) => item.value === value);
          if (selected) setReader(selected.value);
        }}
      >
        {readers.map(({ value, label }) => (
          <SegmentedControlItem
            className={styles.readerItem}
            key={value}
            value={value}
          >
            {label}
          </SegmentedControlItem>
        ))}
      </SegmentedControl>
      <div className={styles.drafts}>
        <div className={styles.example}>
          <p className={styles.caption}>
            {ops.name}, before its agents add tasks
          </p>
          <section className={styles.pane} aria-label={`${ops.name} tasks`}>
            <Breadcrumb
              className={styles.crumb}
              ancestors={[{ label: ops.name, href: "/rowanfield/research" }]}
              current="Tasks"
            />
            <div className={styles.body}>
              <div className={styles.heading}>
                <h1>Tasks</h1>
                <div className={styles.search}>
                  <Input
                    type="search"
                    aria-label="Search tasks"
                    placeholder="Search tasks"
                  />
                  <Icon icon={Search} />
                  <Kbd>/</Kbd>
                </div>
              </div>
              <TaskSample reader={reader} />
            </div>
          </section>
        </div>
        <div className={styles.example}>
          <p className={styles.caption}>Files, no results yet</p>
          <SampleTray variant="files">
            <SampleRows variant="files" />
          </SampleTray>
          <p className={styles.caption}>Spend, nothing spent</p>
          <SampleTray variant="spend">
            <SampleRows variant="spend" />
            <p className={styles.spendNote}>Nothing spent yet</p>
          </SampleTray>
        </div>
        <div className={styles.phoneExample}>
          <p className={styles.caption}>Phone</p>
          <PhoneTasks reader={reader} />
        </div>
      </div>
    </main>
  );
}

const meta = {
  title: "Product/Shared/SampleRows",
  parameters: { layout: "fullscreen" },
} satisfies Meta;
export default meta;
type Story = StoryObj<typeof meta>;

export const LabeledDraftRows: Story = { render: () => <Labeled /> };
export const OneAgent: Story = {
  render: () => <Labeled initialReader="one" />,
};
export const SeveralAgents: Story = {
  render: () => <Labeled initialReader="several" />,
};
export const Viewer: Story = {
  render: () => <Labeled initialReader="viewer" />,
};
export const Phone: Story = {
  render: () => (
    <main className={styles.stage}>
      <PhoneTasks reader="none" />
    </main>
  ),
  globals: { viewport: { value: "phone", isRotated: false } },
};
