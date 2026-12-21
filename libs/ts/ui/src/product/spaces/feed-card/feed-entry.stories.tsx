import type { Meta, StoryObj } from "@storybook/react-vite";
import { Tag } from "lucide-react";
import { useState } from "react";
import { PageHeader } from "../../../patterns/page-header";
import { AgentMark } from "../../shared/agent-mark";
import { StateChip } from "../../../primitives/state-chip";
import {
  FeedEntry,
  FeedEntryDetails,
  type FeedEntryContent,
} from "./feed-entry";

const meta = { title: "Product/Spaces/FeedEntry" } satisfies Meta;
export default meta;
type Story = StoryObj;

const change = {
  id: "result",
  byline: <AgentMark name="Quill" harness="Codex" nested />,
  sentence: "Delivered Crew FAQ and emails",
  figure: <StateChip tone="risk">To review</StateChip>,
};

function Example({
  unseen,
  long,
  details,
}: {
  unseen?: boolean;
  long?: boolean;
  details?: boolean;
}) {
  const [open, setOpen] = useState(details);
  const [read, setRead] = useState(false);
  const title = long
    ? "Kundendienstvereinbarungsdokumentationsfreigabe · إرشادات الإطلاق العالمية"
    : "Crew launch";
  const content: FeedEntryContent = {
    quote: long
      ? title
      : "The FAQ matches the new user limit. The plan sheet check is next.",
    byline: change.byline,
    status: <StateChip tone="off">Off track</StateChip>,
    checks: "0 of 3 checked",
    changes: [change],
    folds: [{ id: "changes", label: "1 result", changes: [change] }],
  };
  return (
    <main>
      <PageHeader title="Feed" />
      <h2>Today</h2>
      {open ? (
        <FeedEntryDetails {...content} decision={<p>Waiting on Elena</p>} />
      ) : (
        <FeedEntry
          {...content}
          title={title}
          space="Crew launch"
          time="25 min ago"
          icon={Tag}
          unseen={unseen && !read}
          actions={{
            markSeen: () => {
              setRead(true);
            },
          }}
          onOpen={() => {
            setOpen(true);
          }}
        />
      )}
    </main>
  );
}

export const Seen: Story = { render: () => <Example /> };
export const Unseen: Story = { render: () => <Example unseen /> };
export const Details: Story = { render: () => <Example details /> };
export const LongLabels: Story = { render: () => <Example long unseen /> };
