import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState, type ReactNode } from "react";
import { AmountFigure, ChangedValue } from "../../../patterns/stat-figure";
import { Button } from "../../../primitives/button";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "../../../primitives/disclosure";
import { Link } from "../../../primitives/link";
import { isolateValues } from "../../../primitives/ltr-value";
import { FilePreview } from "../../files/file-preview";
import {
  storyDecision,
  storyDecisionFiles,
} from "../../story-data/decision-examples";
import { EnlargedText } from "../../story-data/enlarged-text";
import { filePreviewCopy } from "../../story-data/file-preview-copy";
import { rightToLeft } from "../../story-data/right-to-left";
import { AgentMark } from "../agent-mark";
import { AgentQuote } from "../agent-quote";
import { QuestionSheet } from "./question-sheet";
import { QuestionWithFile } from "./question-with-file";
import styles from "./question-sheet.stories.module.css";

const meta = {
  title: "Product/Shared/QuestionSheet",
  tags: ["rtl"],
  parameters: { layout: "fullscreen" },
} satisfies Meta;

export default meta;
type Story = StoryObj;

const phone = { viewport: { value: "phone", isRotated: false } } as const;
const laptop = { viewport: { value: "laptop", isRotated: false } } as const;
const desktop = { viewport: { value: "desktop", isRotated: false } } as const;

function Stage({ children }: { children: ReactNode }) {
  return <main className={styles.stage}>{children}</main>;
}

function choices(onApprove?: () => void) {
  return (
    <>
      <Button size="answer" variant="secondary">
        Decline
      </Button>
      <Button size="answer" variant="primary" onClick={onApprove}>
        Approve
      </Button>
    </>
  );
}

function Details({ children, open }: { children: ReactNode; open?: boolean }) {
  return (
    <Disclosure defaultOpen={open}>
      <DisclosureTrigger variant="detail">See details</DisclosureTrigger>
      <DisclosurePanel>{children}</DisclosurePanel>
    </Disclosure>
  );
}

function GoalDecision({ open }: { open?: boolean }) {
  const [next, setNext] = useState(false);
  const { goal, payment } = storyDecision;
  return (
    <Stage>
      <QuestionSheet
        id={next ? "payment" : goal.id}
        animate={next}
        asker={next ? payment.asker : goal.asker}
        emphasis="figure"
        title={next ? payment.title : goal.title}
        actions={choices(() => {
          setNext(true);
        })}
      >
        {next ? (
          <AmountFigure value={payment.sum} purpose={payment.purpose} />
        ) : (
          <>
            <ChangedValue {...goal} />
            <Details open={open}>{goal.reason}</Details>
          </>
        )}
      </QuestionSheet>
    </Stage>
  );
}

export const GoalChange: Story = {
  globals: laptop,
  render: () => <GoalDecision />,
};
export const GoalChangePhone: Story = { ...GoalChange, globals: phone };
export const GoalChangeWide: Story = { ...GoalChange, globals: desktop };
export const GoalChangeOpened: Story = { render: () => <GoalDecision open /> };

export const Minimal: Story = {
  render: () => (
    <Stage>
      <QuestionSheet
        slim
        title={storyDecision.recorded.title}
        actions={choices()}
        thirdAnswer={
          <Link variant="place" render={<button type="button" />}>
            Ask later
          </Link>
        }
      />
    </Stage>
  ),
};

export const AgentQuestion: Story = {
  render: () => (
    <Stage>
      <QuestionSheet
        title={storyDecision.agentQuestion.title}
        face={
          <AgentMark
            name={storyDecision.agentQuestion.asker}
            size="lg"
            hideName
          />
        }
        actions={choices()}
      />
    </Stage>
  ),
};

export const WithFile: Story = {
  render: () => {
    const { file: decision } = storyDecision;
    return (
      <Stage>
        <QuestionWithFile
          file={
            <FilePreview
              {...storyDecisionFiles.policy}
              copy={filePreviewCopy}
              embedded
            />
          }
          question={{
            asker: decision.asker,
            title: decision.title,
            children: <p>{decision.detail}</p>,
            actions: choices(),
          }}
        />
      </Stage>
    );
  },
};
export const WithFilePhone: Story = { ...WithFile, globals: phone };

export const PaymentWithFile: Story = {
  render: () => {
    const { payment } = storyDecision;
    return (
      <Stage>
        <QuestionWithFile
          file={
            <FilePreview
              {...storyDecisionFiles.invoice}
              copy={filePreviewCopy}
              embedded
            />
          }
          question={{
            asker: payment.asker,
            emphasis: "figure",
            title: payment.title,
            children: (
              <>
                <AmountFigure value={payment.sum} purpose={payment.purpose} />
                <p className={styles.paymentEffect}>{payment.effect}</p>
              </>
            ),
            actions: choices(),
          }}
        />
      </Stage>
    );
  },
};
export const PaymentWithFilePhone: Story = {
  ...PaymentWithFile,
  globals: phone,
};

export const Payment: Story = {
  render: () => {
    const { payment } = storyDecision;
    return (
      <Stage>
        <QuestionSheet
          asker={payment.asker}
          emphasis="figure"
          title={payment.title}
          actions={choices()}
        >
          <AmountFigure value={payment.sum} purpose={payment.purpose} />
          <p className={styles.paymentEffect}>{payment.effect}</p>
        </QuestionSheet>
      </Stage>
    );
  },
};

export const RecordedWords: Story = {
  render: () => {
    const { recorded } = storyDecision;
    return (
      <Stage>
        <QuestionSheet
          title={recorded.title}
          emphasis="figure"
          actions={
            <>
              <Button size="answer" variant="secondary">
                Not me
              </Button>
              <Button size="answer" variant="primary">
                That’s right
              </Button>
            </>
          }
        >
          <AgentQuote
            variant="display"
            text={recorded.quote}
            attribution={recorded.attribution}
          />
        </QuestionSheet>
      </Stage>
    );
  },
};

export const EnlargedPhone: Story = {
  globals: phone,
  render: () => (
    <EnlargedText>
      <GoalDecision open />
    </EnlargedText>
  ),
};

export const ArabicPhone: Story = {
  tags: ["!rtl"],
  globals: { ...phone, direction: "rtl" },
  render: () => (
    <Stage>
      <QuestionSheet
        title={isolateValues(rightToLeft.request.refundQuestion)}
        emphasis="figure"
        actions={
          <>
            <Button size="answer" variant="secondary">
              {isolateValues(rightToLeft.request.options[2] ?? "")}
            </Button>
            <Button size="answer" variant="primary">
              {isolateValues(rightToLeft.request.options[0] ?? "")}
            </Button>
          </>
        }
      >
        <AmountFigure
          value="$640"
          purpose={isolateValues(rightToLeft.request.why)}
        />
        <AgentQuote
          variant="display"
          lang="ar"
          text={rightToLeft.quotes[0] ?? ""}
        />
      </QuestionSheet>
    </Stage>
  ),
};
