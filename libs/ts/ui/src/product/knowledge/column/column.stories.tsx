import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  enlargedFrame,
  items,
  pricing,
  LibraryDemo,
  longTitle,
  narrowFrame,
  narrowOptions,
  narrowViewport,
  sharedFrame,
} from "../library.story-harness";
import { Column, type ColumnProps } from "./column";

const meta = {
  title: "Product/Knowledge/Column",
  component: Column,
  decorators: [sharedFrame],
} satisfies Meta<typeof Column>;
export default meta;

type Story = StoryObj<typeof meta>;
const args: ColumnProps = {
  id: "everything",
  name: "Everything",
  root: true,
  items,
  onOpen: () => undefined,
};

export const FoldersAndEntries: Story = {
  args,
  render: (props) => (
    <LibraryDemo
      render={(chosen, open) => (
        <Column
          {...props}
          chosen={chosen}
          onOpen={({ id }) => {
            open(id);
          }}
        />
      )}
    />
  ),
};

export const Pages: Story = {
  ...FoldersAndEntries,
  args: {
    ...args,
    id: "pricing",
    name: "Pricing",
    root: false,
    items: [
      ...items,
      ...Array.from({ length: 61 }, (_, index) => ({
        kind: "entry" as const,
        id: `rate-${String(index)}`,
        name: `Rate ${String(index + 1).padStart(2, "0")}`,
        counts: { review: 0, fix: 0, new: 0 },
      })),
    ],
  },
};

export const Empty: Story = {
  args: {
    ...args,
    id: "archive",
    name: "Archive",
    root: false,
    items: [],
    afterRows: <p>This folder is empty.</p>,
  },
};

export const WorstCase: Story = {
  ...FoldersAndEntries,
  args: {
    ...args,
    phone: true,
    items: [{ ...pricing, name: longTitle }, ...items.slice(1)],
  },
  parameters: narrowOptions,
  globals: narrowViewport,
  decorators: [narrowFrame, enlargedFrame],
};
