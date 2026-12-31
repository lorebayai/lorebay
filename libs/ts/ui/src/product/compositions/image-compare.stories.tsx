import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect } from "storybook/test";
import { assetUrl } from "../../brand/asset-url";
import beforePicture from "../story-data/task-assets/cover-photo.webp";
import afterPicture from "../story-data/task-assets/walkthrough-poster.webp";
import { ImageCompare } from "../../patterns/diff-view";

const meta = {
  title: "Patterns/ImageCompare",
  component: ImageCompare,
  args: {
    before: { src: assetUrl(beforePicture), alt: "" },
    after: { src: assetUrl(beforePicture), alt: "" },
  },
} satisfies Meta<typeof ImageCompare>;
export default meta;
type Story = StoryObj<typeof meta>;

export const Keyboard: Story = {
  tags: ["rtl"],
  play: async ({ canvas, userEvent }) => {
    const slider = canvas.getByRole("slider", { name: "Compare pictures" });
    await userEvent.tab();
    await expect(slider).toHaveFocus();
    await expect(slider).toHaveAttribute(
      "aria-valuetext",
      "Before 50%, After 50%",
    );
  },
};

export const Phone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const DifferentSizes: Story = {
  args: { after: { src: assetUrl(afterPicture), alt: "" } },
  play: async ({ canvas }) => {
    await expect(
      await canvas.findByText("Before", { exact: true }),
    ).toBeVisible();
    await expect(canvas.getByText("After", { exact: true })).toBeVisible();
    await expect(canvas.queryByRole("slider")).not.toBeInTheDocument();
  },
};
