import type { Meta, StoryObj } from "@storybook/react-vite";
import { LogIn } from "lucide-react";
import { Icon } from "../../icon";
import { VendorMark, type VendorMarkProps } from "./vendor-mark";
import styles from "./vendor-mark-stories.module.css";

const meta = {
  title: "Brand/VendorMark",
  component: VendorMark,
  tags: ["autodocs"],
  args: { vendor: "google" },
} satisfies Meta<typeof VendorMark>;

export default meta;
type Story = StoryObj<typeof meta>;

const vendors = [
  "google",
  "github",
  "claude-code",
  "claude-app",
  "codex",
  "chatgpt",
  "cursor",
  "gemini-cli",
  "antigravity",
  "copilot-cli",
  "devin",
  "Rowanfield staff",
];

function List({ tone }: Pick<VendorMarkProps, "tone">) {
  return (
    <ul className={styles.list}>
      {vendors.map((vendor) => (
        <li key={vendor}>
          <VendorMark
            vendor={vendor}
            tone={tone}
            fallback={<Icon icon={LogIn} />}
          />
          {vendor}
        </li>
      ))}
    </ul>
  );
}

export const TextColor: Story = { render: () => <List /> };
export const BrandColors: Story = { render: () => <List tone="brand" /> };
