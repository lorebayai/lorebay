import type { Meta, StoryObj } from "@storybook/react-vite";
import { Timeline } from "./timeline";
import { FileVersionsExample, HistoryExample } from "./timeline.examples";

const meta = {
  title: "Primitives/Timeline",
  component: Timeline,
  args: { entries: [] },
  parameters: { layout: "fullscreen", controls: { disable: true } },
} satisfies Meta<typeof Timeline>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Recent: Story = { render: () => <HistoryExample /> };
export const WorstCase: Story = {
  render: () => <HistoryExample state="worst" />,
};
export const SingleVersion: Story = {
  render: () => <HistoryExample state="single" />,
};
export const Loading: Story = {
  render: () => <HistoryExample state="loading" />,
};
export const FileVersions: Story = { render: () => <FileVersionsExample /> };
