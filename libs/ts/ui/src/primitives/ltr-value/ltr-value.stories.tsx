import type { Meta, StoryObj } from "@storybook/react-vite";
import { LtrValue } from "./ltr-value";

const meta = {
  title: "Primitives/LtrValue",
  component: LtrValue,
  tags: ["autodocs"],
} satisfies Meta<typeof LtrValue>;
export default meta;
type Story = StoryObj<typeof meta>;

export const Default: Story = {
  tags: ["rtl"],
  render: () => (
    <>
      <p>
        Without isolation: #4821 links T-41 to refund-policy.md for $640, after
        12 min.
      </p>
      <p>
        With isolation: <LtrValue>#4821</LtrValue> links{" "}
        <LtrValue>T-41</LtrValue> to <LtrValue>refund-policy.md</LtrValue> for{" "}
        <LtrValue>$640</LtrValue>, after <LtrValue>12 min</LtrValue>.
      </p>
    </>
  ),
};
