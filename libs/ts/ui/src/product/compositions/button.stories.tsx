import type { Meta, StoryObj } from "@storybook/react-vite";
import { Target } from "lucide-react";
import { useId } from "react";
import { Button } from "../../primitives/button";
import { PhoneRequestStory } from "../../primitives/button/phone-request-story";
import styles from "../../primitives/button/button-stories.module.css";
import { Card } from "../../primitives/card";
import { Tray, TrayHeader } from "../../primitives/tray";
import { CheckPip } from "../goals/check-pips";
import { RequestRow } from "../requests/request-row";
import { storyRequest } from "../requests/request-row/request-row.fixtures";
import { PhoneStoryShell } from "../story-data/phone-story-shell";
import { world } from "../story-data/world";

const meta = {
  title: "Product/Compositions/Button",
} satisfies Meta;

export default meta;
type Story = StoryObj<typeof meta>;

function PaymentApproval() {
  const reasonId = useId();
  const paymentCheck = world.goals
    .find(({ name }) => name === "Vendor payments")
    ?.checks.find(({ key }) => key === "C-4");
  if (!paymentCheck)
    throw new Error("The button example requires a sample goal check.");

  return (
    <Tray className={styles.compositionTray}>
      <TrayHeader icon={Target} heading={<h2>Vendor payments</h2>} />
      <Card size="tight">
        <p className={styles.check}>
          <CheckPip state={paymentCheck.state} />
          <span>{paymentCheck.text}</span>
          <small>{paymentCheck.key}</small>
        </p>
        <div className={styles.reason}>
          <Button variant="primary" disabled aria-describedby={reasonId}>
            Approve
          </Button>
          <p id={reasonId}>Dana approves payments over $1,000.</p>
        </div>
      </Card>
    </Tray>
  );
}

export const ReasonInALine: Story = { render: () => <PaymentApproval /> };

const refund = storyRequest("r2");

export const OnAPhone: Story = {
  globals: { viewport: { value: "phone" } },
  render: () => (
    <PhoneStoryShell>
      <PhoneRequestStory request={<RequestRow request={refund.data} />} />
    </PhoneStoryShell>
  ),
};
