import type { Meta, StoryObj } from "@storybook/react-vite";
import { fileUploadExamples } from "../../story-data/file-upload-examples";
import { FileDrop, FileUploadRow } from "./file-upload";

const noop = () => {};

const meta = {
  title: "Product/Files/File upload",
  component: FileUploadRow,
  args: {
    ...fileUploadExamples.singlePart,
    onDismiss: noop,
  },
  render: (args) => (
    <ul style={{ listStyle: "none", margin: 0, padding: 0, maxWidth: 640 }}>
      <FileUploadRow {...args} />
    </ul>
  ),
} satisfies Meta<typeof FileUploadRow>;

export default meta;
type Story = StoryObj<typeof meta>;

export const SendingSinglePart: Story = {
  name: "Sending (one part)",
  tags: ["rtl"],
};

export const SendingMultiPart: Story = {
  name: "Sending (progress)",
  args: {
    ...fileUploadExamples.multiPart,
  },
};

export const Queued: Story = {
  name: "Queued",
  args: {
    ...fileUploadExamples.queued,
  },
};

export const Refused: Story = {
  name: "Refused",
  args: {
    ...fileUploadExamples.refused,
  },
};

export const Failed: Story = {
  name: "Failed",
  args: {
    ...fileUploadExamples.failed,
    onRetry: noop,
  },
};

export const FailedPhone: Story = {
  name: "Failed on a phone",
  args: {
    ...fileUploadExamples.failed,
    phone: true,
    onRetry: noop,
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Sent: Story = {
  name: "Sent",
  args: {
    ...fileUploadExamples.sent,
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

export const DropDisabled: Story = {
  name: "Drop disabled",
  render: () => (
    <FileDrop disabled onDrop={noop}>
      <div style={{ padding: 24 }}>Drop disabled</div>
    </FileDrop>
  ),
};
