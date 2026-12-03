import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  approvedBy,
  enlargedFrame,
  entry,
  longTitle,
  narrowFrame,
  narrowOptions,
  narrowViewport,
  reference,
  sharedFrame,
} from "../library.story-harness";
import { EntryRow, EntryRowList } from "./entry-row";

const meta = {
  title: "Product/Knowledge/EntryRow",
  component: EntryRow,
  decorators: [sharedFrame],
  render: (args) => (
    <EntryRowList>
      <EntryRow {...args} />
    </EntryRowList>
  ),
} satisfies Meta<typeof EntryRow>;
export default meta;

type Story = StoryObj<typeof meta>;

export const Folder: Story = {
  args: {
    href: "#crew-plan-limits",
    name: entry.title,
    summary: "Crew includes up to 20 users.",
    updated: approvedBy.date,
    actor: {
      kind: "person",
      name: approvedBy.name,
      initials: approvedBy.initials,
    },
  },
};

export const Selected: Story = {
  args: { ...Folder.args, "aria-current": "page" },
};

export const Compact: Story = {
  args: { href: "#vendor-list", name: reference.title, variant: "compact" },
};

export const WorstCase: Story = {
  args: { ...Folder.args, name: longTitle },
  parameters: narrowOptions,
  globals: narrowViewport,
  decorators: [narrowFrame, enlargedFrame],
};
