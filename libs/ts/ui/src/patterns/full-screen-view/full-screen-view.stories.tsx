import type { Meta, StoryObj } from "@storybook/react-vite";
import { Tile } from "../../primitives/tile";
import { FullScreenViewPreview } from "./full-screen-view-preview";

const meta = {
  component: FullScreenViewPreview,
  title: "Patterns/FullScreenView",
  args: { mark: <Tile letter="L" size="sm" tone="tint-2" /> },
} satisfies Meta<typeof FullScreenViewPreview>;

export default meta;
type Story = StoryObj<typeof meta>;

export const PairedApproval: Story = {};
export const Disconnect: Story = { args: { context: "disconnect" } };
export const Approved: Story = { args: { initialDone: true } };
export const Disconnected: Story = {
  args: { context: "disconnect", initialDone: true },
};
