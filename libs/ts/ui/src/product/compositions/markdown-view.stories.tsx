import type { Meta, StoryObj } from "@storybook/react-vite";
import { BookOpen, Ellipsis } from "lucide-react";
import { useState } from "react";
import { Icon } from "../../icon";
import { MarkdownView } from "../../patterns/markdown-view";
import styles from "../../patterns/markdown-view/markdown-view-stories.module.css";
import {
  partnerRefunds,
  partnerRefundsTitle,
  refundCaps,
  refundEntries,
  refundPolicy,
} from "../../patterns/markdown-view/markdown-view.examples";
import { Button } from "../../primitives/button";
import { Card } from "../../primitives/card";
import { IconButton } from "../../primitives/icon-button";
import { Tray, TrayHeader } from "../../primitives/tray";
import { world } from "../story-data/world";
import { BackOnlyPhoneStoryShell } from "./markdown-view-phone-shell";

const meta = {
  title: "Product/Compositions/MarkdownView",
  component: MarkdownView,
  parameters: { layout: "fullscreen" },
} satisfies Meta;

export default meta;
type Story = StoryObj;

const refundPolicyTitle = world.knowledge[0]?.title ?? "Refund policy";
const opsName =
  world.spaces.find(({ id }) => id === "research")?.name ?? "Customer research";

const documents = {
  policy: {
    path: "Policies",
    title: refundPolicyTitle,
    summary: "When we refund in full, in part, or not at all.",
    body: refundPolicy,
  },
  rule: {
    path: "Policies › Refunds",
    title: "Refund caps",
    summary: "The most we refund without a lead.",
    body: refundCaps,
    rule: true,
  },
  empty: {
    path: "Policies",
    title: "Vendor holds",
    summary: "When we pause a vendor's orders, and who lifts the hold.",
    body: "",
  },
  worst: {
    path: "Policies › Refunds",
    title: partnerRefundsTitle,
    summary:
      "Which partner orders we refund when they ship outside the EU before the holiday cutoff, and who signs each refund off.",
    body: partnerRefunds,
  },
};

interface EntryStory {
  path: string;
  title: string;
  summary: string;
  body: string;
  rule?: boolean;
}

function EntryHead({ document }: { document: EntryStory }) {
  return (
    <header className={styles.heading}>
      <p className={styles.path}>{document.path}</p>
      <h1>{document.title}</h1>
      <p className={styles.summary}>{document.summary}</p>
    </header>
  );
}

function ReadingPage({ document }: { document: EntryStory }) {
  return (
    <div className={styles.stage}>
      <Card className={styles.readingPage}>
        <article className={styles.column}>
          <EntryHead document={document} />
          {document.rule && (
            <p className={styles.rule}>
              <Icon icon={BookOpen} />
              <span>
                <strong>Rule</strong> · Agents read this in full at the start of
                every session in {opsName}.
              </span>
            </p>
          )}
          {document.body ? (
            <MarkdownView
              markdown={document.body}
              entries={refundEntries}
              headingLevel={1}
            />
          ) : (
            <div className={styles.empty}>
              <h2>Nothing written yet</h2>
              <p>Agents read the summary until someone writes the body.</p>
              <Button>Write the body</Button>
            </div>
          )}
        </article>
      </Card>
    </div>
  );
}

function CardReading() {
  return (
    <Tray className={styles.panel} aria-label={refundPolicyTitle}>
      <TrayHeader
        icon={BookOpen}
        heading={<h1>{refundPolicyTitle}</h1>}
        actions={<IconButton icon={Ellipsis} label="More" size="sm" />}
      />
      <Card>
        <MarkdownView
          markdown={refundPolicy}
          entries={refundEntries}
          variant="card"
          headingLevel={1}
        />
      </Card>
    </Tray>
  );
}

export const ReadingColumn = {
  render: () => <ReadingPage document={documents.policy} />,
} satisfies Story;

export const Rule = {
  render: () => <ReadingPage document={documents.rule} />,
} satisfies Story;

export const EmptyBody = {
  render: () => <ReadingPage document={documents.empty} />,
} satisfies Story;

export const WorstCase = {
  render: () => <ReadingPage document={documents.worst} />,
} satisfies Story;

export const SidePanelCard = { render: CardReading } satisfies Story;

export const SidePanelCardExpanded = {
  render: CardReading,
  play: ({ canvas }) => {
    canvas.getByRole("button", { name: "Show all" }).click();
  },
} satisfies Story;

export const Phone = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <div className={styles.phone}>
      <BackOnlyPhoneStoryShell
        back="Policies"
        href="/rowanfield/research/knowledge/policies"
      >
        <div
          className={styles.phoneBody}
          role="region"
          aria-label={documents.policy.title}
          tabIndex={0}
        >
          <EntryHead document={documents.policy} />
          <MarkdownView
            markdown={refundPolicy}
            entries={refundEntries}
            headingLevel={1}
          />
        </div>
      </BackOnlyPhoneStoryShell>
    </div>
  ),
} satisfies Story;

const documentOptions = [
  { key: "policy", label: "Refund policy" },
  { key: "rule", label: "A Rule" },
  { key: "empty", label: "Empty body" },
  { key: "worst", label: "Worst case" },
] as const;

function CompareBodies() {
  const [selected, setSelected] = useState<keyof typeof documents>("policy");
  return (
    <>
      <div className={styles.switcher} role="group" aria-label="Entry">
        {documentOptions.map(({ key, label }) => (
          <Button
            key={key}
            size="sm"
            variant={selected === key ? "primary" : "ghost"}
            aria-pressed={selected === key}
            onClick={() => {
              setSelected(key);
            }}
          >
            {label}
          </Button>
        ))}
      </div>
      <ReadingPage document={documents[selected]} />
    </>
  );
}

export const EntryStates = { render: CompareBodies } satisfies Story;
