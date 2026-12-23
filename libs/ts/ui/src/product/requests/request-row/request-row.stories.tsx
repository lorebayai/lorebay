import type { Meta, StoryObj } from "@storybook/react-vite";
import { RequestExamples, RequestStates } from "./request-row.examples";
import { rightToLeft } from "../../story-data/right-to-left";
import {
  storyRequest,
  worstQuestion,
  type StoryRequest,
} from "./request-row.fixtures";

const meta = {
  title: "Product/Requests/RequestRow",
  component: RequestExamples,
  parameters: { layout: "padded", controls: { disable: true } },
  args: { placement: "home" },
} satisfies Meta<typeof RequestExamples>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Home: Story = { tags: ["rtl"] };

export const Inbox: Story = {
  tags: ["rtl"],
  args: { placement: "inbox" },
};

export const States: Story = { render: () => <RequestStates /> };

export const Phone: Story = {
  tags: ["rtl"],
  args: { placement: "phone" },
  globals: { viewport: { value: "phone", isRotated: false } },
  parameters: { layout: "fullscreen" },
};

export const WorstCase: Story = {
  args: { records: [worstQuestion], compact: true },
};

export const AllClear: Story = { args: { clear: true } };

const refund = storyRequest("r2");
const arabic: StoryRequest = {
  ...refund,
  data: {
    ...refund.data,
    question: rightToLeft.request.question,
    meanwhile: rightToLeft.request.meanwhile,
    figure: "$640",
  },
  options: rightToLeft.request.options,
};

export const RightToLeft: Story = {
  args: { placement: "inbox", records: [arabic] },
  globals: { direction: "rtl" },
};

export const RightToLeftPhone: Story = {
  args: { placement: "phone", records: [arabic] },
  globals: { ...Phone.globals, direction: "rtl" },
  parameters: { layout: "fullscreen" },
};
