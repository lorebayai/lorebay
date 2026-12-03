"use client";

import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { fn } from "storybook/test";
import { world } from "../../story-data/world";
import { AccessRecordRow } from "./access-record-row";
import styles from "./access-record-row-stories.module.css";

const meta = {
  title: "Product/Account/AccessRecordRow",
  component: AccessRecordRow,
  args: {
    kind: "token",
    name: "weekly-report",
    description: `${world.org.name} · Ops, read and write`,
    status: "Stops Dec 25",
    onClick: fn(),
  },
} satisfies Meta<typeof AccessRecordRow>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Token: Story = {
  render: function Record(args) {
    const [expanded, setExpanded] = useState(false);
    return (
      <ul className={styles.records} role="list">
        <AccessRecordRow
          {...args}
          expanded={expanded}
          onClick={(event) => {
            args.onClick(event);
            setExpanded((previous) => !previous);
          }}
        />
      </ul>
    );
  },
};

export const CommandLineSignIn: Story = {
  ...Token,
  args: {
    kind: "terminal",
    name: "work-laptop",
    description: world.org.name,
    status: "Just now",
  },
};

export const LongName: Story = {
  ...Token,
  args: {
    name: "Северный архив современной культуры и городских исследований",
    description: `${world.org.name} · Ops, read and write · stopped: you left Ops`,
    status: "Stopped",
    tone: "risk",
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};
