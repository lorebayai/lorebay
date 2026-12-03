import type { Meta, StoryObj } from "@storybook/react-vite";
import { DetailPageExample } from "./detail-page.examples";

const meta = {
  title: "Patterns/DetailPage",
  parameters: { layout: "fullscreen" },
} satisfies Meta;

export default meta;
type Story = StoryObj<typeof meta>;

export const SideFacts: Story = { render: () => <DetailPageExample /> };
export const SideFactsWorstCase: Story = {
  render: () => <DetailPageExample state="worst" />,
};
export const SideFactsLoading: Story = {
  render: () => <DetailPageExample state="loading" />,
};
export const FactsStrip: Story = {
  render: () => <DetailPageExample variant="facts-strip" />,
};
export const FactsStripWorstCase: Story = {
  render: () => <DetailPageExample variant="facts-strip" state="worst" />,
};
export const FactsStripLoading: Story = {
  render: () => <DetailPageExample variant="facts-strip" state="loading" />,
};
export const Phone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <DetailPageExample variant="facts-strip" phone />,
};
export const PhoneWorstCase: Story = {
  globals: Phone.globals,
  render: () => <DetailPageExample variant="facts-strip" state="worst" phone />,
};
export const PhoneLoading: Story = {
  globals: Phone.globals,
  render: () => (
    <DetailPageExample variant="facts-strip" state="loading" phone />
  ),
};
