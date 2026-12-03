import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { Button } from "../../../primitives/button";
import { taskFileMedia, world } from "../../story-data/world";
import { FilePreview } from "./file-preview";
import type { TaskFilePreviewProps } from "./task-file-preview";

type ExampleProps = Omit<
  TaskFilePreviewProps,
  "onClose" | "onPrevious" | "onNext" | "onDownload"
>;
function FileReaderExample(props: ExampleProps) {
  const [open, setOpen] = useState(true);
  const [downloaded, setDownloaded] = useState(false);
  return (
    <>
      {open ? (
        <FilePreview
          {...props}
          onClose={() => {
            setOpen(false);
          }}
          onDownload={() => {
            setDownloaded(true);
          }}
        />
      ) : (
        <Button
          onClick={() => {
            setOpen(true);
          }}
        >
          Open file
        </Button>
      )}
      {downloaded && <p role="status">Download started</p>}
    </>
  );
}

const meta = {
  title: "Product/Files/FilePreview/Task reader",
  component: FileReaderExample,
  args: {
    presentation: "task",
    id: "faq",
    title: "Crew FAQ",
    metadata: "Document · Version 2 · crew-faq.md",
    summary: "Plan table, answers 4 and 9",
    document: {
      id: "faq",
      name: "crew-faq.md",
      title: "Crew FAQ",
      pages: [
        [
          {
            id: "answer-4",
            kind: "answer",
            n: 4,
            ask: "How many people can use Crew?",
            text: "Up to 25 people.",
          },
        ],
      ],
    },
  },
} satisfies Meta<typeof FileReaderExample>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Document: Story = {};
export const Preparing: Story = {
  args: {
    title: "Support call transcript",
    metadata: "Document · Version 1",
    summary: "Notes from the support rehearsal",
    unavailable: "Preparing preview",
  },
};
export const Archive: Story = {
  args: {
    title: "Launch artwork bundle",
    metadata: "Archive · Version 1 · launch-artwork.zip",
    summary: "Artwork for the launch emails",
    notice: "Not scanned for secrets",
    unavailable: "No preview for this archive.",
  },
};
export const Source: Story = {
  args: {
    title: "Crew plan sheet",
    metadata: "Link · Live link · sheets.rowanfield.example",
    summary: "Source for user limits and support",
    sourceHref: "https://sheets.rowanfield.example/crew/plan",
    document: undefined,
  },
};
export const LongNameOnPhone: Story = {
  args: {
    phone: true,
    title: `Crew handoff for ${world.worstCase.longNonLatinName}`,
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Image: Story = {
  args: {
    id: "portrait",
    title: "Crew help center portrait",
    summary: "Portrait for the Help Center.",
    metadata: "Image · Version 1",
    media: {
      kind: "image",
      url: taskFileMedia.photo,
      alt: "Crew help center illustration",
    },
    notice: "Not scanned for secrets",
  },
};

export const Video: Story = {
  args: {
    id: "walkthrough",
    title: "Crew schedule walkthrough",
    summary: "How dispatchers share a crew schedule.",
    metadata: "Video · Version 1",
    media: {
      kind: "video",
      url: taskFileMedia.video,
      thumbnail: taskFileMedia.poster,
    },
    notice: "Not scanned for secrets",
  },
};

export const HiddenText: Story = {
  args: {
    notice: (
      <details>
        <summary>1 HTML comment</summary>
        <p>Check launch timing with Support before sending.</p>
      </details>
    ),
  },
};
