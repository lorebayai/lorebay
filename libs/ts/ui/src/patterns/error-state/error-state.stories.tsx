import type { Meta, StoryObj } from "@storybook/react-vite";
import { fn } from "storybook/test";
import {
  ChevronDown,
  CircleUser,
  House,
  Inbox,
  Layers3,
  Newspaper,
  Search,
  Wrench,
} from "lucide-react";
import { useState, type ReactNode } from "react";
import { Icon } from "../../icon";
import { Badge } from "../../primitives/badge";
import { Button } from "../../primitives/button";
import { Card } from "../../primitives/card";
import { Link } from "../../primitives/link";
import {
  SegmentedControl,
  SegmentedControlItem,
} from "../../primitives/segmented-control";
import { ErrorState } from "./error-state";
import { WidgetExample } from "./error-state.examples";
import styles from "./error-state-stories.module.css";

const meta = {
  title: "Patterns/ErrorState",
  component: ErrorState,
  tags: ["autodocs"],
} satisfies Meta<typeof ErrorState>;

export default meta;
type Story = StoryObj<typeof meta>;

export const WidgetFailed: Story = {
  args: { title: "Couldn't load Spend." },
  render: () => <WidgetExample />,
};

export const WidgetFailedAgain: Story = {
  args: { title: "Couldn't load Spend." },
  render: () => <WidgetExample initialState="again" />,
};

export const WidgetLoading: Story = {
  args: { title: "Couldn't load Spend." },
  render: () => <WidgetExample initialState="loading" />,
};

export const WidgetLoaded: Story = {
  args: { title: "Couldn't load Spend." },
  render: () => <WidgetExample initialState="loaded" />,
};

const tabs = [
  { label: "Home", icon: House },
  { label: "Inbox", icon: Inbox },
  { label: "Feed", icon: Newspaper },
  { label: "Spaces", icon: Layers3 },
  { label: "Me", icon: CircleUser },
];

function PhoneTabs({ active }: { active: "Home" | "Spaces" }) {
  return (
    <nav className={styles.phoneTabs} aria-label="App navigation">
      {tabs.map(({ label, icon }) => (
        <Link
          key={label}
          href="#"
          aria-current={label === active ? "page" : undefined}
        >
          <Icon icon={icon} size="md" />
          {label}
          {label === "Inbox" && <Badge count={3} placement="phone" />}
        </Link>
      ))}
    </nav>
  );
}

function PrivacyFrame({ children }: { children: ReactNode }) {
  return (
    <div className={styles.privacyFrame} data-story-part="privacy">
      <nav className={styles.breadcrumb} aria-label="Breadcrumb">
        <span aria-current="page">Customer research</span>
      </nav>
      <header className={styles.phoneHeader}>
        <div className={styles.phoneSpace}>
          <span className={styles.spaceMark}>
            <Icon icon={Wrench} />
          </span>
          <div>
            <strong>Customer research</strong>{" "}
            <Icon icon={ChevronDown} className={styles.caret} />
            <br />
            Rowanfield
          </div>
          <Icon icon={Search} size="md" />
        </div>
        <nav className={styles.phoneSections} aria-label="Customer research">
          {["Overview", "Goals", "Tasks", "Knowledge", "Files", "Feed"].map(
            (tab) => (
              <Link
                key={tab}
                href="#"
                aria-current={tab === "Overview" ? "page" : undefined}
              >
                {tab}
              </Link>
            ),
          )}
        </nav>
      </header>
      <div className={styles.privacyBody}>{children}</div>
      <div className={styles.privacyTabs}>
        <PhoneTabs active="Spaces" />
      </div>
    </div>
  );
}

export const GenericPage: Story = {
  args: {
    variant: "generic",
    account: "elena@rowanfield.example",
    switchAccount: (
      <Link
        render={<button type="button" />}
        className={styles.switchAccount}
        onClick={fn()}
      >
        Switch account
      </Link>
    ),
    back: <Button onClick={fn()}>Go back</Button>,
    home: (
      <Button onClick={fn()} variant="primary">
        Go to Ops
      </Button>
    ),
  },
  decorators: [
    (Story) => (
      <PrivacyFrame>
        <Story />
      </PrivacyFrame>
    ),
  ],
};

const fullPage = (Story: () => ReactNode) => (
  <div className={styles.fullFrame} data-story-part="full">
    <Story />
  </div>
);

export const FullLoading: Story = {
  args: { variant: "loading", title: "Opening Rowanfield…" },
  decorators: [fullPage],
};

const retry = <Button onClick={fn()}>Try again</Button>;

export const FullOffline: Story = {
  args: { variant: "offline", action: retry },
  decorators: [fullPage],
};

export const FullError: Story = {
  args: {
    variant: "error",
    action: (
      <>
        {retry}
        <Link href="#status">Status ›</Link>
      </>
    ),
  },
  decorators: [fullPage],
};

export const ShellError: Story = {
  args: {
    variant: "error",
    appearance: "shell",
    action: (
      <Button size="lg" variant="primary" onClick={fn()}>
        Try again
      </Button>
    ),
  },
  decorators: [fullPage],
};

export const PhoneOffline: Story = {
  args: { variant: "offline", size: "compact", action: retry },
  decorators: [
    (Story) => (
      <div className={styles.phoneOffline} data-story-part="phone">
        <header className={styles.phoneSpace}>
          <span className={styles.orgMark}>A</span>
          <div>
            <strong>Rowanfield</strong>{" "}
            <Icon icon={ChevronDown} className={styles.caret} />
          </div>
          <Icon icon={Search} size="md" />
        </header>
        <div className={styles.offlineBody}>
          <Story />
        </div>
        <PhoneTabs active="Home" />
      </div>
    ),
  ],
};

const pageReasons = [
  { value: "loading", label: "First load" },
  { value: "offline", label: "Offline" },
  { value: "error", label: "Our error" },
] as const;

function FullPageExample() {
  const [reason, setReason] =
    useState<(typeof pageReasons)[number]["value"]>("offline");
  return (
    <div className={styles.fullExample}>
      <SegmentedControl
        className={styles.switcher}
        aria-label="Reason"
        value={reason}
        onValueChange={(value) => {
          const next = pageReasons.find((item) => item.value === value);
          if (next) setReason(next.value);
        }}
      >
        {pageReasons.map(({ value, label }) => (
          <SegmentedControlItem key={value} value={value}>
            {label}
          </SegmentedControlItem>
        ))}
      </SegmentedControl>
      <div className={styles.fullFrame} data-story-part="full">
        {reason === "loading" ? (
          <ErrorState variant="loading" title="Opening Rowanfield…" />
        ) : (
          <ErrorState
            variant={reason}
            action={
              <>
                {retry}
                {reason === "error" && <Link href="#status">Status ›</Link>}
              </>
            }
          />
        )}
      </div>
    </div>
  );
}

export const FullPage: Story = {
  args: { variant: "offline" },
  render: () => <FullPageExample />,
};

export const LongContent: Story = {
  args: {
    variant: "generic",
    account: "bartholomew.fitzgerald@northwind-industries-holdings.example.com",
    switchAccount: <Link href="#switch">Switch account</Link>,
    back: <Button onClick={fn()}>Go back</Button>,
    home: (
      <Button variant="primary" onClick={fn()}>
        Go to Dispatch Reliability and Incident Response
      </Button>
    ),
  },
  decorators: [fullPage],
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const KindInline: Story = {
  args: {
    kind: "error",
    placement: "inline",
    title: "Audit log couldn’t load",
    description: "Try loading the Rowanfield audit log again.",
    action: retry,
  },
  decorators: [
    (Story) => (
      <Card>
        <Story />
      </Card>
    ),
  ],
};
