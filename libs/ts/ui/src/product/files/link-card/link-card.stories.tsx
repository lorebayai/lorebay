"use client";

import type { Meta, StoryObj } from "@storybook/react-vite";
import { Link as LinkIcon } from "lucide-react";
import { useState, type ReactNode } from "react";
import { Card } from "../../../primitives/card";
import {
  SegmentedControl,
  SegmentedControlItem,
} from "../../../primitives/segmented-control";
import { createToaster, ToastRegion } from "../../../primitives/toast";
import { Tray, TrayHeader } from "../../../primitives/tray";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { PhoneStoryShell } from "../../story-data/phone-story-shell";
import { world } from "../../story-data/world";
import { LinkCard, LinkLine, type LinkCardProps } from ".";
import {
  liveDocument,
  longDocument,
  longPullRequest,
  pullRequest,
  recordedAsGitHub,
} from "./link-card.fixtures";
import styles from "./link-card.stories.module.css";

const phoneViewport = {
  globals: { viewport: { value: "phone", isRotated: false } },
};

const meta = {
  title: "Product/Files/LinkCard",
  component: LinkCard,
  parameters: { layout: "padded" },
} satisfies Meta<typeof LinkCard>;

export default meta;
type Story = StoryObj;

function InteractiveCard({
  card,
  initiallyReported = false,
  presentation,
}: {
  card: LinkCardProps;
  presentation?: LinkCardProps["presentation"];
  initiallyReported?: boolean;
}) {
  const [toaster] = useState(() => createToaster());
  const [reported, setReported] = useState(initiallyReported);
  const copyAsOf = card.evidence?.copy.asOf;
  const evidence =
    card.evidence && copyAsOf
      ? {
          ...card.evidence,
          copy: {
            asOf: copyAsOf,
            onOpen: () => toaster(`Opens the copy from ${copyAsOf}.`),
          },
        }
      : undefined;

  return (
    <>
      <LinkCard
        {...card}
        presentation={presentation}
        evidence={evidence}
        reportAction={{
          viewer: { id: world.me.personal, name: world.me.name },
          date: "today",
          reported,
          onChange: setReported,
        }}
      />
      <ToastRegion toaster={toaster} />
    </>
  );
}

function RecordedExamples({
  initial = "demo",
  initiallyReported = false,
}: {
  initial?: "demo" | "worst";
  initiallyReported?: boolean;
}) {
  const [state, setState] = useState(initial);
  const examples =
    state === "worst"
      ? [longPullRequest, longDocument]
      : [pullRequest, liveDocument];
  return (
    <div className={styles.recorded}>
      <div className={styles.selector}>
        <span aria-hidden="true">State</span>
        <SegmentedControl
          aria-label="State"
          value={state}
          onValueChange={(value) => {
            setState(value === "worst" ? "worst" : "demo");
          }}
        >
          <SegmentedControlItem value="demo">Demo</SegmentedControlItem>
          <SegmentedControlItem value="worst">Worst case</SegmentedControlItem>
        </SegmentedControl>
      </div>
      <div className={styles.pair}>
        {examples.map((card, index) => (
          <InteractiveCard
            key={card.link.href}
            card={card}
            presentation="inline"
            initiallyReported={index === 0 && initiallyReported}
          />
        ))}
      </div>
    </div>
  );
}

function TaskLinks({
  heading,
  children,
}: {
  heading: string;
  children: ReactNode;
}) {
  return (
    <Tray>
      <TrayHeader icon={LinkIcon} heading={<h3>{heading}</h3>} />
      <Card size="tight">{children}</Card>
    </Tray>
  );
}

export const RecordedCard: Story = { render: () => <RecordedExamples /> };

export const Reported: Story = {
  render: () => <RecordedExamples initiallyReported />,
};

export const WorstCase: Story = {
  render: () => <RecordedExamples initial="worst" />,
};

export const LinkLineOnTask: Story = {
  render: () => (
    <div className={styles.lineExamples}>
      <TaskLinks heading="Links · 3">
        <LinkLine link={pullRequest.link} />
        <LinkLine link={liveDocument.link} />
        <LinkLine link={recordedAsGitHub} />
      </TaskLinks>
      <TaskLinks heading="Worst case">
        <LinkLine link={longPullRequest.link} />
        <LinkLine link={longDocument.link} />
      </TaskLinks>
    </div>
  ),
};

export const OnPhone: Story = {
  ...phoneViewport,
  render: () => (
    <div className={styles.phone}>
      <PhoneStoryShell tab="Home" push={{ back: "Files", title: "Link" }}>
        <div className={styles.phoneInterior}>
          <VisuallyHidden render={<h2 />}>Links</VisuallyHidden>
          <InteractiveCard card={liveDocument} />
        </div>
      </PhoneStoryShell>
    </div>
  ),
};
