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

function Arrows() {
  return (
    <>
      <Icon icon={ArrowLeft} /> <Icon icon={ChevronRight} />
    </>
  );
}

export const Mirrored: Story = {
  tags: ["rtl"],
  render: () => (
    <>
      <p>
        Following the page: <Arrows />
      </p>
      <p>
        Kept as drawn: <Icon icon={ArrowLeft} mirrored={false} />{" "}
        <Icon icon={ChevronRight} mirrored={false} />
      </p>
      <div dir="rtl">
        <p>
          Right to left: <Arrows />
        </p>
        <p dir="ltr">
          Left to right inside it: <Arrows />
        </p>
      </div>
      <div dir="ltr">
        <p>
          Left to right: <Arrows />
        </p>
        <p dir="rtl">
          Right to left inside it: <Arrows />
        </p>
      </div>
    </>
  ),
};
