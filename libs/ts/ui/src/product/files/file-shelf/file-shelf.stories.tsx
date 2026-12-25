import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { PageHeader } from "../../../patterns/page-header";
import { AgentMark } from "../../shared/agent-mark";
import { FileReviewQueue, FileShelf, type FileShelfItem } from "./file-shelf";

import { rightToLeft } from "../../story-data/right-to-left";

const meta = { title: "Product/Files/FileShelf" } satisfies Meta;
export default meta;
type Story = StoryObj;

function Example({
  long = false,
  empty = false,
  review = false,
  variant,
}: {
  long?: boolean;
  empty?: boolean;
  review?: boolean;
  variant?: Parameters<typeof FileShelf>[0]["variant"];
}) {
  const [record, setRecord] = useState("");
  const title = long
    ? "Kundendienstvereinbarungsdokumentationsfreigabe · ملفات الإطلاق"
    : "Crew FAQ and emails";
  const items: readonly FileShelfItem[] = empty
    ? []
    : [
        {
          id: "faq",
          title,
          preview: {
            kind: "md",
            head: "Crew FAQ",
            lines: ["Crew 25 users", "Fleet 26+ users"],
          },
          author: <AgentMark name="Harbor" harness="Claude" nested />,
          state: review ? undefined : "To review",
          stateTone: review ? undefined : "to-review",
          reviewAge: review ? "8 days" : undefined,
          onOpen: () => {
            setRecord(title);
          },
        },
        {
          id: "deck",
          title: long ? rightToLeft.titles.withQuote : "Launch deck",
          preview: { kind: "cover", file: { kind: "deck" } },
          note: "Version 3 is newer",
          onOpen: variant
            ? () => {
                setRecord("Launch deck");
              }
            : undefined,
        },
        {
          id: "link",
          title: "Press page",
          preview: { kind: "cover", file: { kind: "link", monogram: "R" } },
        },
      ];
  return (
    <main>
      <PageHeader title="Files" />
      {review ? (
        <FileReviewQueue
          summary="2 wait on you · oldest 8 days"
          cards={items}
          rows={items.map((file) => ({
            id: file.id,
            title: file.title,
            description: file.author,
            cover:
              file.preview?.kind === "cover"
                ? file.preview.file
                : { kind: "document" },
            reviewAge: "8 days",
            onOpen: () => {
              setRecord(file.title);
            },
          }))}
          size={long ? "phone" : "M"}
        />
      ) : (
        <FileShelf title="Latest results" items={items} variant={variant} />
      )}
      <p role="status">{record}</p>
    </main>
  );
}

export const Files: Story = { render: () => <Example /> };
export const Empty: Story = { render: () => <Example empty /> };
export const LongLabels: Story = {
  tags: ["rtl"],
  render: () => <Example long />,
};

export const ReviewQueue: Story = { render: () => <Example review /> };
export const LongReviewQueue: Story = { render: () => <Example review long /> };
export const Deliveries: Story = {
  render: () => <Example variant="deliveries" />,
};
export const LongDeliveries: Story = {
  render: () => <Example variant="deliveries" long />,
};
export const Attachments: Story = {
  render: () => <Example variant="attachments" />,
};
export const LongAttachments: Story = {
  render: () => <Example variant="attachments" long />,
};
export const OverviewResults: Story = {
  render: () => <Example variant="compact-results" />,
};
export const LongOverviewResults: Story = {
  render: () => <Example variant="compact-results" long />,
  globals: { viewport: { value: "phone", isRotated: false } },
};
