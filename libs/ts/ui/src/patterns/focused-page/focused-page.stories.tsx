import type { Meta, StoryObj } from "@storybook/react-vite";
import { useLayoutEffect, useRef, useState } from "react";
import { Logo } from "../../brand/logo";
import { Seal } from "../../brand/seal";
import { Button } from "../../primitives/button";
import { CopyField } from "../copy-field";
import { FocusedPageLoading } from "./focused-page-content";
import { FocusedPage } from "./focused-page";
import styles from "./focused-page-stories.module.css";

const meta = {
  title: "Patterns/FocusedPage",
  component: FocusedPage,
  tags: ["autodocs"],
  parameters: { layout: "fullscreen" },
  args: {
    brand: <Logo />,
    fullScreen: true,
    title: <h1>Continue on this device?</h1>,
    titleSize: "section",
    description: "Check that the device name matches yours.",
    primaryAction: (
      <Button size="lg" variant="primary">
        Continue
      </Button>
    ),
    secondaryAction: <Button size="lg">Cancel</Button>,
  },
} satisfies Meta<typeof FocusedPage>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Default: Story = {};

export const Phone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Decision: Story = {
  args: {
    appearance: "decision",
    brand: <Logo size="lg" />,
    actionLayout: "stack",
  },
};

export const DecisionPhone: Story = {
  ...Decision,
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Record: Story = {
  args: {
    appearance: "record",
    actionLayout: "stack",
    title: <h1>Check launch readiness</h1>,
    description: "Review the launch plan and the assets.",
  },
};
export const RecordPhone: Story = {
  ...Record,
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const LongContent: Story = {
  args: {
    title: <h1>Continue as Fernanda Ionescu-Müller?</h1>,
    description:
      "You are signed in as fernanda.ionescu-mueller@research.example.com.",
    primaryAction: (
      <Button size="lg" variant="primary" disabled>
        Continue
      </Button>
    ),
  },
};

export const Status: Story = {
  render: function StatusStory(args) {
    const [done, setDone] = useState(false);
    const heading = useRef<HTMLHeadingElement>(null);
    useLayoutEffect(() => {
      if (done) heading.current?.focus();
    }, [done]);

    return (
      <FocusedPage
        {...args}
        titleSize={done ? "headline" : "section"}
        title={
          <h1 ref={heading} tabIndex={-1}>
            {done ? "You're ready" : "Continue on this device?"}
          </h1>
        }
        description={done ? "You can close this tab." : args.description}
        status={done ? "Device confirmed" : undefined}
        trust={
          done ? (
            <Seal pose="approved" size="moment" className={styles.seal} />
          ) : undefined
        }
        primaryAction={
          done ? undefined : (
            <Button
              size="lg"
              variant="primary"
              onClick={() => {
                setDone(true);
              }}
            >
              Continue
            </Button>
          )
        }
        secondaryAction={done ? undefined : args.secondaryAction}
      />
    );
  },
};

export const Wide: Story = {
  args: {
    width: "wide",
    titleSize: "headline",
    title: <h1>Add Lorebay to your Claude workspace</h1>,
    description: undefined,
    primaryAction: undefined,
    secondaryAction: undefined,
    children: (
      <dl>
        <CopyField
          variant="well"
          label="Address"
          value="lorebay.example.com/rowanfield/agents"
          primary
          mono
        />
      </dl>
    ),
  },
};

export const Loading: Story = {
  render: () => <FocusedPageLoading label="Loading Consent…" shape="consent" />,
};

export const FormLoading: Story = {
  render: () => (
    <FocusedPageLoading
      label="Loading confirmation…"
      shape="form"
      formRows={3}
    />
  ),
};

export const FormLoadingPhone: Story = {
  ...FormLoading,
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Embedded: Story = {
  args: { fullScreen: false, variant: "leading" },
  render: (args) => (
    <div className={styles.stage}>
      <FocusedPage {...args} />
    </div>
  ),
};

export const AccountOutcome: Story = {
  args: {
    appearance: "outcome",
    fullScreen: true,
    title: <h1>One more step</h1>,
    description: "Enter the six-digit code from your authenticator app.",
    actionLayout: "stack",
    primaryAction: (
      <Button size="page-action" variant="primary">
        Continue
      </Button>
    ),
    secondaryAction: (
      <Button size="page-action" variant="ghost">
        Use a backup code
      </Button>
    ),
  },
};

export const AccountOutcomeOnPhone: Story = {
  ...AccountOutcome,
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Slim: Story = {
  tags: ["rtl"],
  args: { width: "slim" },
};
export const SlimSheet: Story = {
  ...Slim,
  args: {
    ...Slim.args,
    appearance: "sheet",
    back: <Button variant="ghost">Back</Button>,
    description:
      "Review the launch date before you answer. The team will see the date you choose.",
  },
};
export const SlimSheetPhone: Story = {
  ...SlimSheet,
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const SlimBare: Story = {
  ...Slim,
  args: { ...Slim.args, bare: true },
};
