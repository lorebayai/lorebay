import type { Meta, StoryObj } from "@storybook/react-vite";
import { FileDrop, FileUploadRow } from "./file-upload";

const noop = () => {};

const meta = {
  title: "Product/Files/File upload",
  component: FileUploadRow,
  args: {
    name: "launch-venue-floorplan.jpg",
    size: 2_400_000,
    phase: "sending",
    received: 0,
    indeterminate: true,
    progressLabel: "Sending \u2068launch-venue-floorplan.jpg\u2069",
    dismissLabel: "Dismiss",
    onDismiss: noop,
  },
  decorators: [
    (Story) => (
      <ul style={{ listStyle: "none", margin: 0, padding: 0, maxWidth: 640 }}>
        <Story />
      </ul>
    ),
  ],
} satisfies Meta<typeof FileUploadRow>;

export default meta;
type Story = StoryObj<typeof meta>;

export const SendingSinglePart: Story = {
  name: "Sending (one part)",
};

export const SendingMultiPart: Story = {
  name: "Sending (progress)",
  args: {
    name: "signed-catering-quote.pdf",
    size: 14_680_064,
    received: 10_485_760,
    indeterminate: false,
    progressLabel: "Sending \u2068signed-catering-quote.pdf\u2069",
  },
};

export const Refused: Story = {
  name: "Refused",
  args: {
    name: "launch-config-notes.txt",
    size: 4_820,
    phase: "refused",
    indeterminate: false,
    message:
      "This file holds what looks like a secret key. Remove it before uploading.",
  },
};

export const Failed: Story = {
  name: "Failed",
  args: {
    name: "signed-catering-quote.pdf",
    size: 14_680_064,
    received: 5_242_880,
    phase: "failed",
    indeterminate: false,
    message:
      "Couldn’t send \u2068signed-catering-quote.pdf\u2069. Check your connection.",
    onRetry: noop,
  },
};

export const Sent: Story = {
  name: "Sent",
  args: {
    name: "launch-venue-floorplan-2.jpg",
    size: 2_400_000,
    received: 2_400_000,
    phase: "sent",
    indeterminate: false,
    statusLabel: "Added as \u2068launch-venue-floorplan-2.jpg\u2069.",
    refreshLabel: "Refresh",
    onRefresh: noop,
  },
};

export const DropSurface: Story = {
  name: "Drop surface",
  render: () => (
    <FileDrop onDrop={noop}>
      <div style={{ padding: 24 }}>Drop a file here</div>
    </FileDrop>
  ),
};
