import type { Meta, StoryObj } from "@storybook/react-vite";
import { Inbox } from "lucide-react";
import { useState, type ReactNode } from "react";
import { VisuallyHidden } from "../../primitives/visually-hidden";
import { Figure } from "../figure";
import { FigureTray } from "../figure/figure-tray-story";
import {
  CountStrip,
  type CountStripItem,
  type CountStripProps,
} from "./count-strip";
import styles from "./count-strip-stories.module.css";

const inbox = "#inbox";
const verbs: readonly CountStripItem[] = [
  { id: "answer", label: "to answer", count: 2, filter: true },
  { id: "approve", label: "to approve", count: 3, filter: true },
  { id: "review", label: "to review", count: 2, filter: true },
  { id: "decide", label: "to decide", count: 1, filter: true },
];
const blocking = {
  id: "blocking",
  label: "blocking",
  count: 1,
  filter: true,
  loud: true,
  segment: false,
};
const oldest = { id: "oldest", label: "oldest 2 d", href: inbox };
const waiting = [...verbs, blocking, oldest];

const requests = [
  { action: "answer", title: "Refund order #4821 in full?", blocking: true },
  { action: "approve", title: "Pay Tidewater Print for October?" },
  { action: "review", title: "Merge the two discount rules into one" },
  {
    action: "decide",
    title: "Move Customer interview round's deadline to Dec 4?",
  },
  { action: "approve", title: "Pay Northwind Freight for November?" },
  { action: "answer", title: "Keep the student discount at 20%?" },
  { action: "review", title: "Send the new refund macro to support?" },
  {
    action: "approve",
    title: "Post the Support lead role on the careers page?",
  },
];

function WaitingTray({
  title = "Waiting on you",
  phone = false,
  children,
}: {
  title?: string;
  phone?: boolean;
  children: ReactNode;
}) {
  return (
    <div className={styles.stage} data-phone={phone || undefined}>
      <FigureTray title={title} icon={Inbox}>
        <div className={styles.fixture}>{children}</div>
      </FigureTray>
    </div>
  );
}

function WithResults({
  defaultSelectedKey = null,
  variant = "thin",
  ...props
}: CountStripProps) {
  const [key, setKey] = useState(defaultSelectedKey);
  const results = requests.filter((request) =>
    key === "blocking" ? request.blocking : !key || request.action === key,
  );
  const max = variant === "tiles" ? 8 : variant === "words" ? 2 : 3;
  const match = props.items.find((item) => item.id === key);
  const summary = (
    <>
      <CountStrip
        {...props}
        variant={variant}
        selectedKey={key}
        onSelectionChange={setKey}
      />
      <VisuallyHidden role="status">
        {match
          ? `Showing ${String(results.length)} ${match.label.toLowerCase()}`
          : `Showing all ${String(results.length)}`}
      </VisuallyHidden>
      <ul className={styles.results} id="inbox" aria-label="Inbox">
        {results.slice(0, max).map(({ title }) => (
          <li key={title}>{title}</li>
        ))}
      </ul>
      {results.length > max && variant === "thin" && (
        <a className={styles.all} href={inbox}>
          See all {results.length}
        </a>
      )}
    </>
  );
  return variant === "tiles" ? (
    <div className={styles.fixture} data-variant="tiles">
      {summary}
    </div>
  ) : (
    <WaitingTray phone={variant === "words"}>{summary}</WaitingTray>
  );
}

const meta = {
  title: "Patterns/Figures/CountStrip",
  component: CountStrip,
  args: { name: "Waiting on you", items: waiting },
} satisfies Meta<CountStripProps>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Ready: Story = { render: (args) => <WithResults {...args} /> };

export const Selected: Story = {
  args: { defaultSelectedKey: "approve" },
  render: (args) => <WithResults {...args} />,
};

export const BlockingSelected: Story = {
  args: { defaultSelectedKey: "blocking" },
  render: (args) => <WithResults {...args} />,
};

export const ZeroCount: Story = {
  args: {
    name: "Waiting on you in Crew launch",
    items: [
      ...verbs.map((item) => ({
        ...item,
        count: item.id === "answer" || item.id === "review" ? 1 : 0,
      })),
      { ...oldest, label: "oldest 1 d" },
    ],
  },
  render: (args) => (
    <WaitingTray title="Waiting on you · Crew launch">
      <CountStrip {...args} />
    </WaitingTray>
  ),
};

export const CappedAndLong: Story = {
  args: {
    name: "Waiting on you in Rowanfield",
    items: [
      ...verbs.map((item, index) => ({
        ...item,
        count: [3, 140, 12, 0][index],
      })),
      { ...blocking, count: 12 },
      { ...oldest, label: "oldest 9 d" },
    ],
  },
  render: (args) => (
    <WaitingTray title="Waiting on you · Rowanfield">
      <CountStrip {...args} />
    </WaitingTray>
  ),
};

export const HiddenUntilData: Story = {
  args: { items: verbs.map((item) => ({ ...item, count: 0 })) },
  render: (args) => (
    <WaitingTray>
      <CountStrip {...args} />
      <Figure
        name={args.name}
        state={{ kind: "empty", message: "Nothing is waiting on you" }}
      />
    </WaitingTray>
  ),
};

export const PageHeaderTiles: Story = {
  args: {
    variant: "tiles",
    items: [
      ...verbs.map((item) => ({
        ...item,
        label: item.label.replace(/^to/, "To"),
      })),
      { ...blocking, label: "Blocking" },
      { id: oldest.id, label: "Oldest 2 d" },
    ],
  },
  render: (args) => <WithResults {...args} />,
};

export const PhoneWords: Story = {
  args: {
    variant: "words",
    items: [
      { id: "waiting", count: 8, label: "waiting", href: inbox },
      blocking,
      oldest,
    ],
  },
  globals: { viewport: { value: "phone", isRotated: false } },
  render: (args) => <WithResults {...args} />,
};
