import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect } from "storybook/test";
import {
  fileUploadExamples,
  fileUploadWords,
  longUploadStem,
  uploadCases,
} from "../../story-data/file-upload-examples";
import { FileDrop, FileUploadList, FileUploadRow } from "./file-upload";

const noop = () => {};

const meta = {
  title: "Product/Files/File upload",
  component: FileUploadRow,
  args: {
    ...fileUploadExamples.singlePart,
    ...fileUploadWords,
    onDismiss: noop,
  },
  render: (args) => (
    <FileUploadList phone={args.phone}>
      <FileUploadRow {...args} />
    </FileUploadList>
  ),
} satisfies Meta<typeof FileUploadRow>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Chosen: Story = {
  name: "Chosen",
  args: {
    ...fileUploadExamples.chosen,
  },
};

export const ChosenPhone: Story = {
  name: "Chosen on a phone",
  args: {
    ...fileUploadExamples.chosen,
    phone: true,
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};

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
  play: async ({ canvasElement }) => {
    const tile = canvasElement.querySelector("svg:has(text)");
    const page = tile?.querySelector("path");
    if (!tile || !page) throw new Error("Expected an extension thumbnail");
    await expect(getComputedStyle(page).fill).toBe(
      getComputedStyle(tile).backgroundColor,
    );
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

export const AllStates: Story = {
  name: "All upload states",
  tags: ["rtl"],
  render: ({ phone, ...args }) => (
    <FileUploadList phone={phone}>
      {uploadCases.flatMap((row, index) =>
        [
          row.name,
          longUploadStem + row.name.slice(row.name.lastIndexOf(".")),
        ].map((name) => (
          <FileUploadRow
            key={String(index) + name}
            {...args}
            {...row}
            name={name}
            phone={phone}
            onRetry={row.phase === "failed" ? noop : undefined}
            onRefresh={row === fileUploadExamples.sent ? noop : undefined}
          />
        )),
      )}
    </FileUploadList>
  ),
};

export const AllStatesPhone: Story = {
  ...AllStates,
  name: "All upload states on a phone",
  args: { phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};
