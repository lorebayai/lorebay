import type { Meta, StoryObj } from "@storybook/react-vite";
import { Toolbar, ToolbarButton } from "@ui-sdk/react/toolbar";
import {
  House,
  Inbox,
  Layers,
  Newspaper,
  Target,
  User,
  Users,
} from "lucide-react";
import { useRef, useState, type KeyboardEvent } from "react";
import { Icon } from "../../icon";
import { Button } from "../button";
import { IconButton } from "../icon-button";
import { Badge } from "./badge";
import styles from "./badge.stories.module.css";

const meta = {
  title: "Primitives/Badge",
  component: Badge,
  tags: ["autodocs"],
} satisfies Meta<typeof Badge>;
export default meta;
type Story = StoryObj<typeof meta>;

const counts = [0, 3, 12, 98];
const otherRequests = 5;
const inboxLabel = (count: number) =>
  count ? `Inbox, ${String(count)} waiting on you` : "Inbox";

const examples = [
  { count: 3, name: "Waiting on you", detail: "a count in accent" },
  { count: 12, name: "Two digits", detail: "the pill grows" },
  { count: 100, name: "From 100", detail: "it stops at 99+" },
  { count: 0, name: "Nothing waits", detail: "no badge, never a 0" },
  { name: "A space changed", detail: "a teal dot, nothing to count" },
];

function CountControls({
  count,
  onChange,
}: {
  count: number;
  onChange: (next: number) => void;
}) {
  return (
    <div className={styles.controls} role="group" aria-label="Inbox count">
      {counts.map((value) => (
        <Button
          key={value}
          size="sm"
          variant={value === count ? "secondary" : "ghost"}
          aria-pressed={value === count}
          onClick={() => {
            onChange(value);
          }}
        >
          {value}
        </Button>
      ))}
      <Button
        className={styles.increment}
        size="sm"
        variant="secondary"
        aria-label="+1, one more waits on you"
        onClick={() => {
          onChange(count + 1);
        }}
      >
        +1
      </Button>
    </div>
  );
}

function RailExample({ initialCount = 3 }: { initialCount?: number }) {
  const [count, setCount] = useState(initialCount);

  return (
    <div className={styles.specimen}>
      <CountControls count={count} onChange={setCount} />
      <div className={styles.railExample}>
        <nav className={styles.rail} aria-label="Areas">
          <div className={styles.railHost}>
            <IconButton
              className={styles.railEntry}
              icon={Inbox}
              label={inboxLabel(count)}
            >
              <span className={styles.well}>
                <Icon icon={Inbox} size="md" />
              </span>
              Inbox
            </IconButton>
            <span className={styles.railBadgeAnchor} aria-hidden="true">
              <Badge count={count} placement="rail" />
            </span>
          </div>
          <IconButton
            className={styles.railEntry}
            icon={Layers}
            label="Spaces, a space changed"
          >
            <span className={styles.well}>
              <Icon icon={Layers} size="md" />
              <Badge variant="dot" placement="rail" />
            </span>
            Spaces
          </IconButton>
        </nav>
        <ul className={styles.legend}>
          {examples.map(({ count: sample, name, detail }) => (
            <li key={name}>
              <span className={styles.well} aria-hidden="true">
                <Icon icon={sample === undefined ? Layers : Inbox} size="md" />
                {sample === undefined ? (
                  <Badge variant="dot" placement="rail" />
                ) : (
                  <Badge count={sample} placement="rail" />
                )}
              </span>
              <span className={styles.detail}>
                <strong>{name}</strong>
                {detail}
              </span>
            </li>
          ))}
        </ul>
      </div>
      <p className={styles.heard} aria-live="polite">
        Screen readers hear <q>{inboxLabel(count)}</q>
      </p>
    </div>
  );
}

function WaitingLabels({ count }: { count: number }) {
  return (
    <div className={styles.labels}>
      <span aria-current="page">
        Waiting on you <Badge count={count} size="sm" />
      </span>
      <span>
        Waiting on people <Badge count={otherRequests} variant="total" />
      </span>
    </div>
  );
}

const phoneAreas = [
  { name: "Home", icon: House },
  { name: "Inbox", icon: Inbox },
  { name: "Feed", icon: Newspaper },
  { name: "Spaces", icon: Layers },
  { name: "Me", icon: User },
];

function PhoneExample({ initialCount = 3 }: { initialCount?: number }) {
  const [count, setCount] = useState(initialCount);
  return (
    <div className={styles.specimen}>
      <CountControls count={count} onChange={setCount} />
      <div className={styles.phone}>
        <WaitingLabels count={count} />
        <nav className={styles.phoneNav} aria-label="Areas">
          {phoneAreas.map(({ name, icon }) => (
            <div className={styles.phoneHost} key={name}>
              <IconButton
                className={styles.phoneEntry}
                aria-current={name === "Inbox" ? "page" : undefined}
                icon={icon}
                label={name === "Inbox" ? inboxLabel(count) : name}
              >
                <Icon icon={icon} size="md" />
                <span>{name}</span>
              </IconButton>
              {name === "Inbox" && <Badge count={count} placement="phone" />}
            </div>
          ))}
        </nav>
      </div>
    </div>
  );
}

const menuRows = [
  { name: "Waiting on you", icon: Inbox },
  { name: "Waiting on people", icon: Users, total: otherRequests },
  { name: "Goals", icon: Target, total: 6 },
];

function LabelExample() {
  const [count, setCount] = useState(3);
  const typeahead = useRef({ text: "", time: 0 });

  function findRow(event: KeyboardEvent<HTMLDivElement>) {
    if (
      event.key.length !== 1 ||
      event.altKey ||
      event.ctrlKey ||
      event.metaKey
    ) {
      return;
    }
    const previous = typeahead.current;
    const prefix = event.timeStamp - previous.time < 500 ? previous.text : "";
    if (event.key === " ") {
      if (!prefix) return;
      event.preventDefault();
    }
    const text = prefix + event.key.toLowerCase();
    typeahead.current = { text, time: event.timeStamp };
    const rows = Array.from(
      event.currentTarget.querySelectorAll<HTMLButtonElement>("button"),
    );
    const index = rows.findIndex((row) => row === event.target);
    const start = text.length === 1 ? index + 1 : Math.max(0, index);
    const ordered = [...rows.slice(start), ...rows.slice(0, start)];
    ordered
      .find((row) => row.textContent.toLowerCase().startsWith(text))
      ?.focus();
  }

  return (
    <div className={styles.specimen}>
      <div className={styles.group}>
        <p>In tabs</p>
        <WaitingLabels count={count} />
      </div>
      <div className={styles.group}>
        <p>In menu rows</p>
        <Toolbar
          className={styles.menu}
          aria-label="Your pages"
          orientation="vertical"
          render={<div role="menu" />}
          onKeyDown={findRow}
        >
          {menuRows.map(({ name, icon, total }) => (
            <ToolbarButton
              key={name}
              className={styles.menuRow}
              render={<button role="menuitem" />}
              aria-label={
                total !== undefined
                  ? `${name}, ${String(total)} in all`
                  : count
                    ? `${name}, ${String(count)} waiting`
                    : name
              }
            >
              <Icon icon={icon} />
              {name + " "}
              <Badge
                count={total ?? count}
                size="sm"
                variant={total === undefined ? "count" : "total"}
                aria-hidden="true"
              />
            </ToolbarButton>
          ))}
        </Toolbar>
      </div>
      <div className={styles.answerControls}>
        <Button
          size="sm"
          variant="secondary"
          onClick={() => {
            setCount(count ? count - 1 : 3);
          }}
        >
          {count ? "Answer one" : "Bring them back"}
        </Button>
        <p>Zero hides the badge; it never shows "0".</p>
      </div>
    </div>
  );
}

export const OnAnIcon: Story = { render: () => <RailExample /> };

export const OnAPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <PhoneExample />,
};

export const AfterALabel: Story = { render: () => <LabelExample /> };

export const CountLimit: Story = {
  args: { count: 100 },
  render: ({ count }) => <RailExample key={count} initialCount={count} />,
};

export const Count: Story = { args: { count: 3 } };
