"use client";

import type { Meta, StoryObj } from "@storybook/react-vite";
import { MoreHorizontal } from "lucide-react";
import { fn } from "storybook/test";
import { Button } from "../../../primitives/button";
import { IconButton } from "../../../primitives/icon-button";
import { world } from "../../story-data/world";
import { AccessRecordRow } from "./access-record-row";
import styles from "./access-record-row-stories.module.css";

const meta = {
  title: "Product/Account/AccessRecordRow",
  component: AccessRecordRow,
  args: {
    kind: "token",
    name: "ops-digest",
    meta: "Can read and write",
    lastUsed: "Used today",
    phoneSummary: "Can read and write, used today",
    status: "Ends Mar 2",
    tone: "neutral",
    action: (
      <IconButton
        icon={MoreHorizontal}
        label="Actions for ops-digest"
        onClick={fn()}
      />
    ),
  },
  render: (args) => (
    <ul className={styles.records} role="list">
      <AccessRecordRow {...args} />
    </ul>
  ),
} satisfies Meta<typeof AccessRecordRow>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Token: Story = {};

export const ExpiringSoon: Story = {
  args: {
    name: "notes-sync",
    meta: "Can read",
    lastUsed: "Never used",
    phoneSummary: "Can read, never used",
    status: "Ends in 2 days",
    tone: "risk",
    action: (
      <IconButton
        icon={MoreHorizontal}
        label="Actions for notes-sync"
        onClick={fn()}
      />
    ),
  },
};

export const CommandLineSignIn: Story = {
  args: {
    kind: "terminal",
    name: "work-laptop",
    meta: world.org.name,
    lastUsed: "Used today",
    phoneSummary: `${world.org.name}, used today`,
    status: undefined,
    action: (
      <Button variant="secondary" size="sm" onClick={fn()}>
        Sign out
      </Button>
    ),
  },
};

export const LongName: Story = {
  args: {
    name: "Северный архив современной культуры и городских исследований",
    meta: "Can read and write",
    lastUsed: "Never used",
    phoneSummary: "Can read and write, never used",
    status: "Stopped",
    tone: "neutral",
    reason: "stopped: you left Ops",
    action: (
      <IconButton
        icon={MoreHorizontal}
        label="Actions for long-name token"
        onClick={fn()}
      />
    ),
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};
