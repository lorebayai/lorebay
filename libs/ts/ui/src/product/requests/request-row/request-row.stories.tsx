import type { Meta, StoryObj } from "@storybook/react-vite";
import { RequestExamples, RequestStates } from "./request-row.examples";
import { worstQuestion } from "./request-row.fixtures";

const meta = {
  title: "Product/Requests/RequestRow",
  component: RequestExamples,
  parameters: { layout: "padded", controls: { disable: true } },
  args: { placement: "home" },
} satisfies Meta<typeof RequestExamples>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Home: Story = {};

export const Inbox: Story = { args: { placement: "inbox" } };

export const States: Story = { render: () => <RequestStates /> };

export const Phone: Story = {
  args: { placement: "phone" },
  globals: { viewport: { value: "phone", isRotated: false } },
  parameters: { layout: "fullscreen" },
};

export const WorstCase: Story = {
  args: { records: [worstQuestion], compact: true },
};

export const AllClear: Story = { args: { clear: true } };
