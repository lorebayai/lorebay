import type { Meta, StoryObj } from "@storybook/react-vite";
import { Card } from "../card";
import { VisuallyHidden } from "../visually-hidden";
import { Pagination, type PaginationLabels } from "./pagination";

const labels: PaginationLabels = {
  previous: "Previous",
  previousPage: "Previous page",
  next: "Next",
  nextPage: "Next page",
  page: (page) => `Page ${page}`,
  range: (range, total) => (
    <>
      {range} of {total}
    </>
  ),
};

const meta = {
  title: "Primitives/Pagination",
  component: Pagination,
  tags: ["autodocs"],
  parameters: { layout: "padded" },
  decorators: [
    (Story) => (
      <main style={{ inlineSize: "100%", maxInlineSize: "390px" }}>
        <Card>
          <Story />
        </Card>
      </main>
    ),
  ],
  args: {
    "aria-label": "Pages",
    labels,
    total: 86,
    pageSize: 20,
    defaultPage: 2,
  },
} satisfies Meta<typeof Pagination>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Range: Story = {};
export const RangeFirst: Story = { args: { defaultPage: 1 } };
export const RangeLast: Story = { args: { defaultPage: 5 } };
export const OnePage: Story = { args: { defaultPage: 1, total: 14 } };
export const Empty: Story = { args: { defaultPage: 1, total: 0 } };
export const WideRange: Story = {
  args: { total: 12840, defaultPage: 321 },
};

export const Numbered: Story = {
  args: { variant: "numbered", defaultPage: 3, itemLabel: "events" },
};
export const NumberedFirst: Story = {
  args: { ...Numbered.args, defaultPage: 1 },
};
export const NumberedLast: Story = {
  args: { ...Numbered.args, defaultPage: 5 },
};
export const NumberedEmpty: Story = {
  args: { ...Numbered.args, total: 0, defaultPage: 1 },
};
export const WideNumbered: Story = {
  args: { ...Numbered.args, total: 12840, defaultPage: 321 },
};
export const OnPhone: Story = {
  args: { size: "compact" },
  globals: { viewport: { value: "phone", isRotated: false } },
};

const membersLabels: PaginationLabels = {
  ...labels,
  range: (range, total) => (
    <>
      {range} of {total} members
    </>
  ),
};

export const BodyRange: Story = {
  args: {
    labels: membersLabels,
    total: 1284,
    defaultPage: 145,
    pageSize: 8,
    rangeTypography: "body",
  },
  render: (args) => (
    <>
      <VisuallyHidden render={<h1 />}>Member pages</VisuallyHidden>
      <Pagination {...args} />
    </>
  ),
};

export const BodyRangeOnPhone: Story = {
  ...BodyRange,
  args: { ...BodyRange.args, size: "compact" },
  globals: { viewport: { value: "phone", isRotated: false } },
};
