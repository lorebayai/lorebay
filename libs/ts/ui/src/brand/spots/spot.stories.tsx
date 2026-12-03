import type { Meta, StoryObj } from "@storybook/react-vite";
import { cx } from "../../styles/cx";
import { Spot, type SpotName, type SpotProps } from "./spot";
import styles from "./spot-stories.module.css";

const meta = {
  title: "Brand/Spot",
  component: Spot,
  tags: ["autodocs"],
  args: { name: "usage-limit" },
} satisfies Meta<typeof Spot>;

export default meta;
type Story = StoryObj<typeof meta>;

function inContext(title: string, body: string, frame: string | undefined) {
  return (args: SpotProps) => (
    <div className={frame}>
      <Spot {...args} />
      <div className={styles.message}>
        <h2 className={styles.title}>{title}</h2>
        <p className={styles.body}>{body}</p>
      </div>
    </div>
  );
}

export const UsageLimitBanner: Story = {
  args: { name: "usage-limit", size: "md" },
  render: inContext(
    "90% of this month's limit used",
    "New work stops at the limit.",
    cx(styles.banner, styles.warning),
  ),
  parameters: {
    docs: {
      description: {
        story:
          "Check that the tide pole, water line and orange limit mark read at 48px on the warning fill.",
      },
    },
  },
};

export const EmptyCard: Story = {
  args: { name: "empty", size: "lg" },
  render: inContext(
    "You're all caught up",
    "New review requests and mentions in Rowanfield appear here.",
    styles.card,
  ),
  parameters: {
    docs: {
      description: {
        story:
          "Check that the buoy and calm water read above the empty-state title in both themes.",
      },
    },
  },
};

export const ErrorCard: Story = {
  args: { name: "error", size: "lg" },
  render: inContext(
    "Usage didn't load",
    "Your files and links are unchanged.",
    styles.card,
  ),
  parameters: {
    docs: {
      description: {
        story: "Check that the bollard and slack rope read in both themes.",
      },
    },
  },
};

const names = [
  "usage-limit",
  "empty",
  "error",
] as const satisfies readonly SpotName[];
const sizes = ["md", "lg"] as const;
const fills = [
  { label: "Page", className: undefined },
  { label: "Danger", className: styles.danger },
  { label: "Warning", className: styles.warning },
];

export const Sizes: Story = {
  render: () => (
    <div className={styles.sizes}>
      {names.map((name) => (
        <section className={styles.spotRow} key={name}>
          <h2 className={styles.label}>{name}</h2>
          <div className={styles.fills}>
            {fills.map(({ label, className }) => (
              <figure className={cx(styles.sample, className)} key={label}>
                {sizes.map((size) => (
                  <div className={styles.sampleSize} key={size}>
                    <Spot name={name} size={size} />
                    <span className={styles.label}>{size}</span>
                  </div>
                ))}
                <figcaption className={styles.label}>{label}</figcaption>
              </figure>
            ))}
          </div>
        </section>
      ))}
    </div>
  ),
  parameters: {
    docs: {
      description: {
        story:
          "Compare each spot at 48px and 80px on the page surface and both notice fills.",
      },
    },
  },
};
