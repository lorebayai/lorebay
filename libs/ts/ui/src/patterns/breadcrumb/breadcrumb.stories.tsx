import type { Meta, StoryObj } from "@storybook/react-vite";
import { Breadcrumb, type BreadcrumbProps } from "./breadcrumb";
import styles from "./breadcrumb-stories.module.css";

const path = {
  ancestors: [
    { label: "Customer research", href: "#research" },
    { label: "Knowledge", href: "#knowledge" },
    { label: "Policies", href: "#policies" },
    { label: "Refunds", href: "#refunds" },
  ],
  current: "Refund caps",
  overflowLabel: "Show Knowledge and Policies",
} satisfies BreadcrumbProps;

function Example({
  narrow = false,
  ...props
}: BreadcrumbProps & { narrow?: boolean }) {
  return (
    <main className={styles.stage}>
      <div className={styles.pane} data-narrow={narrow || undefined}>
        <div className={styles.bar}>
          <Breadcrumb {...props} />
        </div>
        <div className={styles.body}>
          <h1 className={styles.title}>{props.current}</h1>
          <p className={styles.description}>
            What agents may refund without asking, by order size.
          </p>
        </div>
      </div>
    </main>
  );
}

const meta = {
  title: "Patterns/Breadcrumb",
  component: Breadcrumb,
  tags: ["autodocs", "rtl"],
  parameters: { layout: "fullscreen" },
  args: path,
  render: (args) => <Example {...args} />,
} satisfies Meta<typeof Breadcrumb>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Wide: Story = {};

export const Collapsed: Story = {
  render: (args) => <Example {...args} narrow />,
};

export const MenuOpen: Story = {
  ...Collapsed,
  play: async ({ canvas, userEvent }) => {
    const trigger = canvas.queryByRole("button", { name: path.overflowLabel });
    if (trigger) await userEvent.click(trigger);
  },
};

export const OnPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const LongLabels: Story = {
  args: {
    ancestors: [
      { label: "Operations and customer support", href: "#research" },
      { label: "Knowledge base for support and sales", href: "#knowledge" },
      { label: "Customer service terms and policies", href: "#policies" },
      {
        label: "RefundsRequestsAndExceptionsForInternationalOrders",
        href: "#refunds",
      },
    ],
    current: "Refund caps for subscriptions and international orders",
    overflowLabel: "Show more folders",
  },
};
