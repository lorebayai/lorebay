import type { Meta, StoryObj } from "@storybook/react-vite";
import { Skeleton } from "./skeleton";
import styles from "./skeleton.module.css";
const meta = {
  title: "Primitives/Skeleton",
  component: Skeleton,
  tags: ["autodocs"],
} satisfies Meta<typeof Skeleton>;
export default meta;
type Story = StoryObj<typeof meta>;
export const Text: Story = { args: { shape: "text" } };
export const Circle: Story = { args: { shape: "circle" } };
export const Block: Story = { args: { shape: "block" } };
export const Composed: Story = {
  parameters: {
    docs: {
      description: {
        story:
          "A still placeholder for a teammate row, with an avatar and two lines of text.",
      },
    },
  },
  render: () => (
    <div className={styles.example}>
      <Skeleton shape="circle" />
      <div className={styles["example-lines"]}>
        <Skeleton />
        <Skeleton className={styles["example-short"]} />
      </div>
    </div>
  ),
};
export const OnPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  args: { shape: "block" },
};

export const Sheet: Story = { args: { shape: "sheet" } };
export const SheetOnPhone: Story = {
  ...Sheet,
  globals: { viewport: { value: "phone", isRotated: false } },
};
