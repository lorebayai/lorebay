import {
  diffReviewTask,
  refundEntries,
  refundEntryLinks,
  refundKnowledgeRoot,
} from "../story-data/work-examples";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState, type KeyboardEvent, type ReactNode } from "react";
import { DiffView, type DiffViewProps } from "../../patterns/diff-view";
import styles from "../../patterns/diff-view/diff-view-stories.module.css";
import {
  capsEdits,
  discountsEdit,
  policyEdit,
  worstEdit,
} from "../../patterns/diff-view/diff-view.examples";
import { Avatar, AvatarFallback } from "../../primitives/avatar";
import { Button } from "../../primitives/button";
import { Tag } from "../../primitives/tag";
import { AgentMark } from "../shared/agent-mark";
import { StatusLabel } from "../shared/status-label";
import { world } from "../story-data/world";
import { BackOnlyPhoneStoryShell } from "./markdown-view-phone-shell";

const meta = {
  title: "Product/Compositions/DiffView",
  component: DiffView,
  parameters: { layout: "fullscreen" },
} satisfies Meta;

export default meta;
type Story = StoryObj;

function person(id: "dana" | "elena", date: string) {
  const author = world.people.find((person) => person.id === id);
  return (
    <>
      <Avatar size="xs" aria-hidden="true">
        <AvatarFallback>{author?.initial}</AvatarFallback>
      </Avatar>
      <strong>{author?.name}</strong>
      <span>{date}</span>
    </>
  );
}

const agentTones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;

function agent(id: "harbor" | "quill", date: string) {
  const author = world.agents.find((agent) => agent.id === id);
  if (!author) return null;

  return (
    <>
      <AgentMark
        name={author.name}
        harness={author.harness}
        tone={agentTones[author.tint]}
      />
      <span>
        for {author.sponsor.split(/\s+/u)[0]} · {date}
      </span>
    </>
  );
}

const rule = <Tag>Rule</Tag>;
const waiting = <StatusLabel object="flag" state="change" />;
const ruleNotice =
  "A Rule's change opens whole. Every agent in the space reads it at the start of a session.";

const specimens = {
  rule: {
    path: "Policies › Refunds",
    title: refundEntries.rule.title,
    context: "full",
    labels: rule,
    notice: ruleNotice,
    changes: [
      { ...capsEdits[0], byline: person("dana", "Oct 12") },
      { ...capsEdits[1], byline: person("elena", "Nov 20") },
    ],
  },
  entry: {
    path: "Policies",
    title: world.knowledge[0]?.title ?? "Refund policy",
    labels: waiting,
    entries: refundEntryLinks,
    changes: [{ body: policyEdit, byline: agent("harbor", "T-41 · 2 h") }],
  },
  summary: {
    path: "Crew launch › Plans",
    title: "Discounts",
    labels: (
      <>
        {rule}
        {waiting}
      </>
    ),
    notice: ruleNotice,
    changes: [{ summary: discountsEdit, byline: agent("quill", "1 d") }],
  },
  worst: {
    path: "Policies › Refunds",
    title: refundEntries.worst.title,
    labels: waiting,
    changes: [
      {
        body: worstEdit,
        byline: (
          <>
            <AgentMark
              name={world.worstCase.agent.name}
              harness="codex"
              tone="tint-1"
            />
            <span>
              for {world.worstCase.long.name} · {diffReviewTask.key} · 41 d
            </span>
          </>
        ),
      },
    ],
  },
} as const satisfies Record<string, DiffViewProps>;

function Preview({ children }: { children: ReactNode }) {
  return <div className={styles.stage}>{children}</div>;
}

export const InlineRule = {
  render: () => (
    <Preview>
      <DiffView {...specimens.rule} />
    </Preview>
  ),
} satisfies Story;
export const SideBySide = {
  render: () => (
    <Preview>
      <DiffView {...specimens.rule} layout="side-by-side" />
    </Preview>
  ),
} satisfies Story;
export const FoldedEntry = {
  render: () => (
    <Preview>
      <DiffView {...specimens.entry} />
    </Preview>
  ),
} satisfies Story;
export const SummaryOnly = {
  render: () => (
    <Preview>
      <DiffView {...specimens.summary} />
    </Preview>
  ),
} satisfies Story;
export const WorstCase = {
  render: () => (
    <Preview>
      <DiffView {...specimens.worst} />
    </Preview>
  ),
} satisfies Story;

const options = [
  { key: "rule", label: "A Rule, whole" },
  { key: "entry", label: "An entry, folded" },
  { key: "summary", label: "Summary only" },
  { key: "worst", label: "Worst case" },
] as const;

function changeKey(event: KeyboardEvent<HTMLButtonElement>, index: number) {
  const movement = { ArrowLeft: -1, ArrowRight: 1 } as const;
  if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
  const group = event.currentTarget.parentElement;
  const next = (index + movement[event.key] + options.length) % options.length;
  const button = group?.querySelectorAll("button")[next];
  event.preventDefault();
  button?.focus();
  button?.click();
}

function ChangeStatesStory() {
  const [selected, setSelected] = useState<keyof typeof specimens>("rule");
  return (
    <>
      <div className={styles.switcher} role="group" aria-label="Change">
        <span aria-hidden="true">Change</span>
        {options.map(({ key, label }, index) => (
          <Button
            key={key}
            className={styles.selection}
            variant="secondary"
            aria-pressed={selected === key}
            onClick={() => {
              setSelected(key);
            }}
            onKeyDown={(event) => {
              changeKey(event, index);
            }}
          >
            {label}
          </Button>
        ))}
      </div>
      <Preview>
        <div hidden={selected !== "rule"}>
          <DiffView {...specimens.rule} />
        </div>
        {selected !== "rule" && (
          <DiffView {...specimens[selected]} key={selected} />
        )}
      </Preview>
    </>
  );
}

export const ChangeStates = { render: ChangeStatesStory } satisfies Story;

export const Phone = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <div className={styles.phone}>
      <BackOnlyPhoneStoryShell
        back="Review"
        href={`${refundKnowledgeRoot}?view=review`}
      >
        <DiffView {...specimens.entry} surface="embedded" />
      </BackOnlyPhoneStoryShell>
    </div>
  ),
} satisfies Story;
