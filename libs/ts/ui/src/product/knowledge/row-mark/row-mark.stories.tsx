import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  enlargedFrame,
  LibraryDemo,
  longName,
  longTitle,
  narrowFrame,
  narrowOptions,
  narrowViewport,
  sharedFrame,
  pricing,
} from "../library.story-harness";
import { TrailRow } from "../column";
import { RowMark } from "./row-mark";

const meta = {
  title: "Product/Knowledge/RowMark",
  component: RowMark,
  decorators: [sharedFrame],
} satisfies Meta<typeof RowMark>;
export default meta;

type Story = StoryObj<typeof meta>;

export const Review: Story = {
  args: { counts: { review: 3, fix: 2, new: 1 } },
};
export const Fix: Story = { args: { counts: { review: 0, fix: 2, new: 1 } } };
export const New: Story = { args: { counts: { review: 0, fix: 0, new: 1 } } };
export const None: Story = { args: { counts: { review: 0, fix: 0, new: 0 } } };

export const WorstCase: Story = {
  args: Review.args,
  parameters: narrowOptions,
  globals: narrowViewport,
  decorators: [narrowFrame, enlargedFrame],
  render: ({ counts }) => (
    <LibraryDemo
      render={(chosen, open) => (
        <TrailRow
          phone
          item={{ ...pricing, name: longTitle, counts }}
          chosen={Boolean(chosen)}
          onOpen={() => {
            open(longName);
          }}
        />
      )}
    />
  ),
};
