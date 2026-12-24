import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  approvedBy,
  daily,
  enlargedFrame,
  LibraryDemo,
  longName,
  narrowFrame,
  narrowOptions,
  narrowViewport,
  quill,
  sharedFrame,
  writtenBy,
} from "../library.story-harness";
import { Byline, type BylineProps } from "./byline";

const meta = {
  title: "Product/Knowledge/Byline",
  component: Byline,
  decorators: [sharedFrame],
} satisfies Meta<typeof Byline>;
export default meta;

type Story = StoryObj<typeof meta>;

const provenance: BylineProps["provenance"] = [
  { ...writtenBy, label: "Written by" },
  { ...approvedBy, note: "On the web", label: "Approved by" },
  { ...approvedBy, date: "Nov 23", label: "Marked up to date by" },
];

export const Approved: Story = {
  args: {
    approver: approvedBy,
    provenance,
    activity: { counts: daily, readsInTasks: 8, onOpen: () => undefined },
  },
  render: (args) => (
    <LibraryDemo
      render={(_, open) => (
        <Byline
          {...args}
          activity={
            args.activity && {
              ...args.activity,
              onOpen: () => {
                open("Agent reads");
              },
            }
          }
        />
      )}
    />
  ),
};

export const Proposed: Story = {
  args: {
    proposer: { actor: quill.name, harness: quill.vendor, age: "3 h" },
    provenance: provenance.slice(0, 1),
  },
};

export const Release0: Story = {
  args: { approver: approvedBy, provenance },
};

export const Checkpoint: Story = {
  args: { author: writtenBy, provenance: [] },
};

export const WorstCase: Story = {
  ...Approved,
  args: {
    ...Approved.args,
    phone: true,
    approver: { ...approvedBy, name: longName },
  },
  parameters: narrowOptions,
  globals: narrowViewport,
  decorators: [narrowFrame, enlargedFrame],
};
