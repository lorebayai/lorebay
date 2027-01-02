import type { Meta, StoryObj } from "@storybook/react-vite";
import { Button } from "../../primitives/button";
import { Card } from "../../primitives/card";
import { Tray } from "../../primitives/tray";
import { StepProgress, Steps } from "./steps";
import styles from "./steps-stories.module.css";

const meta = {
  title: "Patterns/Steps",
  component: Steps,
  parameters: { layout: "fullscreen" },
  args: {
    steps: [
      {
        id: "connect",
        state: "current",
        title: "Connect your tool",
        children: <Button className={styles.action}>Copy the address</Button>,
      },
      {
        id: "join",
        state: "pending",
        title: "Paste the join prompt into a new chat",
        children: (
          <>
            <Button className={styles.action} variant="primary" disabled>
              Copy the join prompt
            </Button>
            <p className={styles.reason}>Connect your tool first.</p>
          </>
        ),
      },
    ],
  },
  render: (args) => (
    <div className={styles.stage}>
      <Tray className={styles.tray}>
        <Card className={styles.sheet}>
          <Steps {...args} />
        </Card>
      </Tray>
    </div>
  ),
} satisfies Meta<typeof Steps>;

export default meta;
type Story = StoryObj<typeof meta>;

export const NumberedSteps: Story = {};

export const LongTitleOnPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  args: {
    steps: [
      {
        id: "connect",
        state: "done",
        title: "Connect your tool",
        status: "Connected",
      },
      {
        id: "join",
        state: "current",
        title:
          "Hold a parcel for international delivery until all documents are ready",
        status: "Not joined",
        children: (
          <Button className={styles.action}>Copy the join prompt</Button>
        ),
      },
    ],
  },
};

export const CurrentStep: Story = {
  tags: ["rtl"],
  render: () => (
    <div className={styles.stage}>
      <Card className={styles.sheet}>
        <StepProgress step={2} total={3} />
      </Card>
    </div>
  ),
};
