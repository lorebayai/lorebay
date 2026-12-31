import type { Meta, StoryObj } from "@storybook/react-vite";
import { Tag } from "lucide-react";
import { useState } from "react";
import { PageHeader } from "../../../patterns/page-header";
import { StateChip } from "../../../primitives/state-chip";
import { AgentFace } from "../../widgets/at-work-now";
import { FeedEntry } from "./feed-entry";

const meta = { title: "Product/Spaces/FeedEntry" } satisfies Meta;
export default meta;
type Story = StoryObj;

function Example({
  unseen,
  long,
  phone,
  withQuestion,
  failed,
}: {
  unseen?: boolean;
  long?: boolean;
  phone?: boolean;
  withQuestion?: boolean;
  failed?: boolean;
}) {
  const [read, setRead] = useState(false);
  const title = long
    ? "Kundendienstvereinbarungsdokumentationsfreigabe · إرشادات الإطلاق العالمية"
    : "Crew FAQ and answers";
  return (
    <main style={{ maxInlineSize: phone ? "390px" : "640px", margin: "auto" }}>
      <PageHeader title="Feed" />
      <h2>Today</h2>
      <FeedEntry
        title={title}
        summary={
          failed
            ? "Quill: Couldn’t open the export file."
            : "Quill delivered 2 results · Crew launch"
        }
        phoneSummary={failed ? "Failed" : "2 results"}
        failureSummary={failed ? "Couldn’t open the export file." : undefined}
        icon={Tag}
        media={
          <AgentFace
            agent={{ name: "Quill", harness: "Codex", tone: "tint-1" }}
            size={phone ? "feed-phone" : "feed"}
          />
        }
        status={
          failed ? (
            <StateChip tone="off">Failed</StateChip>
          ) : (
            <StateChip tone="risk">To review</StateChip>
          )
        }
        results={[
          { id: "r1", title: "Crew FAQ", href: "#faq", state: "Accepted" },
          { id: "r2", title: "Support answers", href: "#support" },
        ]}
        question={
          withQuestion
            ? { label: "Open question in Inbox", href: "#inbox" }
            : undefined
        }
        targetHref="#task"
        unseen={unseen && !read}
        phone={phone}
        actions={{
          markSeen: () => {
            setRead(true);
          },
        }}
      />
    </main>
  );
}

export const Seen: Story = { render: () => <Example /> };
export const Unseen: Story = { render: () => <Example unseen /> };
export const WithQuestion: Story = {
  render: () => <Example unseen withQuestion />,
};
export const Phone: Story = {
  render: () => <Example unseen phone />,
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const PhoneFailed: Story = {
  render: () => <Example unseen phone failed />,
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const LongLabels: Story = { render: () => <Example long unseen /> };
