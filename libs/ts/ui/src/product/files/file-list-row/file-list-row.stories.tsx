import { AgentMark } from "../../shared/agent-mark";
import { fixture } from "../../shared/shared-parts.story-harness";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { Download } from "lucide-react";
import { useState } from "react";
import { PageHeader } from "../../../patterns/page-header";
import { taskFileMedia, world } from "../../story-data/world";
import type { FileKind } from "../file-thumbnail";
import { FileListRow, type FileStatusTone } from "./file-list-row";

const examples: ReadonlyArray<{
  kind: FileKind;
  title: string;
  words: string;
  mark?: string;
  markTone?: FileStatusTone;
  warning?: boolean;
}> = [
  { kind: "document", title: "Crew FAQ", words: "Plan table, answers 4 and 9" },
  { kind: "email", title: "Launch email", words: "User limit changed to 25" },
  {
    kind: "sheet",
    title: "Plan sheet check",
    words: "Version 1 · Support by plan",
    mark: "Checked",
    markTone: "checked",
  },
  {
    kind: "deck",
    title: "Crew launch deck",
    words: "Introduces Crew and Fleet",
  },
  {
    kind: "pdf",
    title: "Crew rollout checklist",
    words: "Publishing checks",
    mark: "1 hidden text run on page 1",
    warning: true,
  },
  {
    kind: "image",
    title: "Crew help center portrait",
    words: "Portrait for the Help Center",
    mark: "Not scanned for secrets",
    warning: true,
  },
  {
    kind: "video",
    title: "Crew schedule walkthrough",
    words: "How to share a schedule",
    mark: "Not scanned for secrets",
    warning: true,
  },
  {
    kind: "archive",
    title: "Launch artwork bundle",
    words: "No preview · Artwork for the launch emails",
    mark: "Not scanned for secrets",
    warning: true,
  },
  {
    kind: "link",
    title: "Crew plan sheet",
    words: "sheets.rowanfield.example · User limits and support",
  },
];

function FileRows({
  phone = false,
  long = false,
}: {
  phone?: boolean;
  long?: boolean;
}) {
  const [picked, setPicked] = useState("");
  return (
    <>
      <ul aria-label="Files">
        {examples.map(
          ({ kind, title, words, mark, markTone, warning }, index) => (
            <FileListRow
              key={kind}
              id={kind}
              title={
                long && index === 0
                  ? `Handoff · ${world.worstCase.longNonLatinName}`
                  : title
              }
              description={words}
              cover={{
                kind,
                image:
                  kind === "image"
                    ? taskFileMedia.photo
                    : kind === "video"
                      ? taskFileMedia.poster
                      : undefined,
                preview: kind === "archive" ? "none" : undefined,
                monogram: "R",
              }}
              mark={mark}
              markTone={markTone}
              warning={warning}
              phone={phone}
              onOpen={() => {
                setPicked(title);
              }}
              action={
                kind === "link"
                  ? undefined
                  : {
                      label: "Download",
                      icon: Download,
                      onSelect: () => {
                        setPicked(`Downloaded ${title}`);
                      },
                    }
              }
            />
          ),
        )}
        <FileListRow
          id="draft"
          title="Help center article"
          description="Draft · When to choose Crew"
          cover={{ kind: "document", draft: true }}
          phone={phone}
          onOpen={() => {
            setPicked("Help center article");
          }}
        />
        <FileListRow
          id="scanning"
          title="Support call transcript"
          description="Version 1 · Preparing preview"
          cover={{ kind: "document", preview: "scanning" }}
          phone={phone}
          onOpen={() => {
            setPicked("Support call transcript");
          }}
        />
      </ul>
      <p role="status">{picked}</p>
    </>
  );
}

function CopyActions({ phone = false }) {
  const [picked, setPicked] = useState("");
  const file = fixture(
    world.files.find(({ name }) => name === "crew-launch-preview.key"),
  );
  const newerId = `${file.name}-v4`;
  return (
    <main
      style={{
        background: "var(--color-surface)",
        color: "var(--color-on-surface)",
      }}
    >
      <PageHeader title="Requested files" />
      <ul>
        <FileListRow
          id={file.name}
          title={file.name}
          description={`Version 3 · ${file.by} · ${file.size}`}
          cover={{ kind: "deck" }}
          phone={phone}
          onOpen={() => {
            setPicked(`Opened ${file.name} v3`);
          }}
          action={{
            label: "Download",
            icon: Download,
            onSelect: () => {
              setPicked(`Downloaded ${file.name} v3`);
            },
          }}
          secondaryLink={{ label: "v4 is newer", href: `#${newerId}` }}
        />
      </ul>
      <p role="status">{picked}</p>
      <p id={newerId}>{file.name} v4</p>
    </main>
  );
}

function MetadataOnly({ phone = false }) {
  const [picked, setPicked] = useState("");
  return (
    <>
      <ul aria-label="Files">
        <FileListRow
          id="metadata"
          title="Dispatcher handoff notes"
          description="12 KB · Notes from the support rehearsal"
          cover={{ kind: "document" }}
          phone={phone}
          action={{
            label: "Download",
            icon: Download,
            onSelect: () => {
              setPicked("Downloaded Dispatcher handoff notes");
            },
          }}
        />
        <FileListRow
          id="metadata-plain"
          title="Crew rollout checklist"
          description="PDF · 84 KB"
          cover={{ kind: "pdf" }}
          phone={phone}
        />
      </ul>
      <p role="status">{picked}</p>
    </>
  );
}

const meta = {
  title: "Product/Files/FileListRow",
  component: FileRows,
} satisfies Meta<typeof FileRows>;

export default meta;
type Story = StoryObj<typeof meta>;

export const EveryKind: Story = {};
export const Phone: Story = {
  args: { phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const LongNameOnPhone: Story = {
  ...Phone,
  args: { phone: true, long: true },
};

export const NewerCopy: Story = {
  render: ({ phone }) => <CopyActions phone={phone} />,
};
export const NewerCopyOnPhone: Story = { ...Phone, ...NewerCopy };

export const ReviewQueueOnPhone: Story = {
  render: () => (
    <main>
      <h1>To review</h1>
      <ul>
        <FileListRow
          id="review"
          title="International support handover · ملفات الإطلاق"
          description={<AgentMark name="Moss" harness="claude-code" nested />}
          reviewAge="8 days"
          cover={{
            kind: "document",
            excerpt: ["Support handover", "EU checklist"],
          }}
          phone
          onOpen={() => undefined}
        />
      </ul>
    </main>
  ),
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const MetadataOnlyRows: Story = {
  render: ({ phone }) => <MetadataOnly phone={phone} />,
};
export const MetadataOnlyRowsOnPhone: Story = {
  ...Phone,
  ...MetadataOnlyRows,
  args: { phone: true },
};
