import type { Meta, StoryObj } from "@storybook/react-vite";
import { ArrowLeft, Check, ChevronRight } from "lucide-react";
import { Icon } from "./icon";

const meta = {
  title: "Foundations/Icon",
  component: Icon,
  tags: ["autodocs"],
  args: { icon: Check },
} satisfies Meta<typeof Icon>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Small: Story = {};
export const Medium: Story = { args: { size: "md" } };
export const Labelled: Story = { args: { label: "Deploy checklist approved" } };

export const Mirrored: Story = {
  tags: ["rtl"],
  render: () => (
    <>
      <p>
        Following the page: <Icon icon={ArrowLeft} mirrored />{" "}
        <Icon icon={ChevronRight} mirrored />
      </p>
      <p dir="ltr">
        Left to right: <Icon icon={ArrowLeft} mirrored />{" "}
        <Icon icon={ChevronRight} mirrored />
      </p>
      <p dir="rtl">
        Right to left: <Icon icon={ArrowLeft} mirrored />{" "}
        <Icon icon={ChevronRight} mirrored />
      </p>
    </>
  ),
};
