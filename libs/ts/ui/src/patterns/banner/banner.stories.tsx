import type { Meta, StoryObj } from "@storybook/react-vite";
import { CircleX, FilePen, FolderInput, History, Unlink } from "lucide-react";
import { useRef } from "react";
import { fn } from "storybook/test";
import { Button } from "../../primitives/button";
import { Card } from "../../primitives/card";
import { Tray } from "../../primitives/tray";
import { Banner, type BannerProps } from "./banner";
import styles from "./banner-stories.module.css";

function Document({ brief = false }: { brief?: boolean }) {
  return (
    <>
      <h2>Refund policy</h2>
      <p>Refunds up to $500 go through without a second look.</p>
      {!brief && <p>Anything larger waits for a person to approve it.</p>}
    </>
  );
}

function Column({
  dismissible,
  ...args
}: BannerProps & { dismissible?: boolean }) {
  const document = useRef<HTMLDivElement>(null);
  return (
    <section className={styles.columnExample} aria-label="Refund policy">
      <p className={styles.label}>Ops & support › Knowledge › Refund policy</p>
      <Tray className={styles.tray}>
        <div className={styles.bannerSlot}>
          <Banner
            {...args}
            surface="sunken"
            dismissFocusTarget={
              dismissible ? () => document.current : undefined
            }
          />
        </div>
        <Card ref={document} tabIndex={-1} className={styles.columnDocument}>
          <Document />
        </Card>
      </Tray>
    </section>
  );
}

const change = {
  tone: "neutral",
  icon: FilePen,
  title: "1 change waiting",
  children: "· from T-41 · Harbor for Miles · 2 h",
  detail: "A change is waiting for review. Agents read this version.",
  actions: <Button size="sm">Review</Button>,
} satisfies BannerProps;

const unsaved = {
  tone: "danger",
  icon: CircleX,
  title: "Couldn't save your edit.",
  children: "Your text is kept here.",
  actions: <Button size="sm">Try again</Button>,
} satisfies BannerProps;

const meta = {
  title: "Patterns/Banner",
  component: Banner,
  tags: ["autodocs"],
  parameters: { layout: "fullscreen" },
  args: { ...change, onDismiss: fn() },
  render: (args) => <Column {...args} />,
} satisfies Meta<typeof Banner>;

export default meta;
type Story = StoryObj<typeof meta>;

export const ChangeWaiting: Story = {};

export const Moved: Story = {
  args: {
    tone: "neutral",
    icon: FolderInput,
    title: "Moved.",
    children:
      "Refund policy is now in Policies › Refunds. Old links still open it.",
    detail: undefined,
    actions: undefined,
  },
  render: (args) => <Column {...args} dismissible />,
};

export const NotKept: Story = {
  args: {
    tone: "neutral",
    icon: History,
    title: "v2 isn't kept.",
    children:
      "It was erased by Elena · Nov 19. You're reading v4, the current version.",
    detail: undefined,
    actions: undefined,
  },
};

export const OutOfDate: Story = {
  args: {
    tone: "stale",
    icon: undefined,
    title: "Review date passed · Nov 3.",
    children: "Agents still read it, and parts may be out of date.",
    detail: undefined,
    actions: <Button size="sm">Mark up to date</Button>,
  },
};

export const LinkBroken: Story = {
  args: {
    tone: "warning",
    icon: Unlink,
    title: "1 link broken.",
    children: "Chargebacks moved to Policies › Refunds.",
    detail: undefined,
    actions: <Button size="sm">Fix the link</Button>,
  },
};

export const Joined: Story = {
  args: {
    tone: "success",
    icon: undefined,
    title: "Harbor joined Ops.",
    children: "It starts on T-49 Refunds batch 4.",
    detail: undefined,
    actions: undefined,
  },
  render: (args) => <Column {...args} dismissible />,
};

export const NotSaved: Story = {
  args: { ...unsaved, detail: undefined },
};

export const WorstCase: Story = {
  args: {
    tone: "warning",
    icon: Unlink,
    title: "3 links broken.",
    children:
      "Maria-Fernanda-Oliveira-Castellanos-Wolfeschlegelsteinhausenbergerdorff's quarterly-vendor-reconciliation-and-chargeback-escalation-policy moved to Policies › Refunds › Chargebacks › 2026.",
    detail: undefined,
    actions: <Button size="sm">Fix the links</Button>,
  },
  render: (args) => <Column {...args} dismissible />,
};

export const PageEdge: Story = {
  args: {
    placement: "page-edge",
    tone: "warning",
    icon: undefined,
    title: "Rowanfield's spaces turn read-only on Dec 1.",
    children:
      "Past the server's limits its spaces turn read-only. Nothing is deleted.",
    detail: undefined,
    actions: <Button size="sm">Review limits</Button>,
  },
  render: (args) => (
    <section className={styles.page} aria-label="Home">
      <p className={styles.label}>
        Rowanfield, before its spaces turn read-only
      </p>
      <Card className={styles.pageCard}>
        <Banner {...args} />
        <nav className={styles.breadcrumb} aria-label="Breadcrumb">
          <span aria-current="page">Home</span>
        </nav>
        <header className={styles.pageHeader}>
          <h1>Good morning, Elena</h1>
          <p>Saturday, November 21</p>
        </header>
      </Card>
    </section>
  ),
};

export const Phone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <section className={styles.phone} aria-label="Refund policy on a phone">
      <Banner {...change} />
      <Card className={styles.document}>
        <Document brief />
      </Card>
      <Banner {...unsaved} />
    </section>
  ),
};

export const Info: Story = {
  args: {
    tone: "info",
    icon: undefined,
    title: "Ops & support is at 80% of its storage limit",
    children:
      "At the limit, agents can't store new files. Links still work, and everything stays viewable.",
    detail: undefined,
    actions: undefined,
  },
  render: (args) => (
    <section className={styles.column} aria-label="Storage">
      <Banner {...args} />
    </section>
  ),
};
