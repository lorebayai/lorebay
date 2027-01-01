import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { Button } from "../../../primitives/button";
import { FilePreview } from "../../files/file-preview";
import { AgentQuote } from "../../shared/agent-quote";
import { QuestionSheet } from "../../shared/waiting-card";
import { checkGoal } from "../../story-data/check-examples";
import {
  storyDecision,
  storyDecisionFiles,
} from "../../story-data/decision-examples";
import { EnlargedText } from "../../story-data/enlarged-text";
import { filePreviewCopy } from "../../story-data/file-preview-copy";
import { rightToLeft } from "../../story-data/right-to-left";
import {
  CheckPlainList,
  CheckPlainRow,
  CheckProgress,
  CheckWithOpen,
} from "./check-summary";
import styles from "./check-summary.stories.module.css";

const laptop = { viewport: { value: "laptop" } } as const;
const phone = { viewport: { value: "phone" } } as const;
const wide = { viewport: { value: "desktop" } } as const;

const meta = {
  title: "Product/Goals/CheckSummary",
  tags: ["rtl"],
  parameters: { layout: "fullscreen" },
} satisfies Meta;

export default meta;
type Story = StoryObj;

function GoalChecks({
  fold = false,
  defaultOpen = false,
  working = false,
  refused = false,
}: {
  fold?: boolean;
  defaultOpen?: boolean;
  working?: boolean;
  refused?: boolean;
}) {
  const waiting = checkGoal.checks[3];
  const [active, setActive] = useState<string>(waiting.id);
  const [answering, setAnswering] = useState(false);
  const opened = checkGoal.checks.find(({ id }) => id === active) ?? waiting;

  return (
    <main className={styles.stage}>
      <h1>{checkGoal.name}</h1>
      <CheckWithOpen
        progress={
          <CheckProgress
            done={3}
            total={checkGoal.checks.length}
            noun="checks"
            status={<small>{checkGoal.status}</small>}
            meta={checkGoal.due}
          />
        }
        list={
          <CheckPlainList
            passedFold={
              fold
                ? {
                    count: 3,
                    defaultOpen,
                    children: checkGoal.checks
                      .filter(({ mark }) => mark === "done")
                      .map(({ id, ...row }) => (
                        <CheckPlainRow key={id} {...row} />
                      )),
                  }
                : undefined
            }
          >
            {checkGoal.checks
              .filter(({ mark }) => !fold || mark !== "done")
              .map(({ id, ...row }) => (
                <CheckPlainRow
                  key={id}
                  {...row}
                  active={id === active}
                  onSelect={() => {
                    setActive(id);
                  }}
                />
              ))}
          </CheckPlainList>
        }
        open={
          <div
            className={styles.evidence}
            data-answering={answering || refused || working || undefined}
          >
            <div className={styles.preview}>
              {fold ? (
                <AgentQuote
                  variant="display"
                  text={storyDecision.recorded.quote}
                />
              ) : (
                <FilePreview
                  {...storyDecisionFiles.policy}
                  copy={filePreviewCopy}
                  embedded
                />
              )}
            </div>
            <div className={styles.answerTeaser}>
              <QuestionSheet
                title={opened.label}
                actions={
                  <Button
                    variant="primary"
                    size="answer"
                    onClick={() => {
                      setAnswering(true);
                    }}
                  >
                    Answer {storyDecision.file.asker.name}
                  </Button>
                }
              />
            </div>
            <div className={styles.answer}>
              <QuestionSheet
                title={opened.label}
                asker={storyDecision.file.asker}
                actions={
                  <>
                    <Button
                      variant="secondary"
                      size="answer"
                      disabled={working}
                    >
                      Not yet
                    </Button>
                    <Button variant="primary" size="answer" loading={working}>
                      Yes, ready
                    </Button>
                  </>
                }
              >
                {refused && <p role="status">{checkGoal.refusal}</p>}
              </QuestionSheet>
            </div>
          </div>
        }
      />
    </main>
  );
}

export const WithOpenCheck: Story = {
  globals: laptop,
  render: () => <GoalChecks />,
};
export const Phone: Story = { ...WithOpenCheck, globals: phone };
export const Wide: Story = { ...WithOpenCheck, globals: wide };
export const Dark: Story = {
  ...WithOpenCheck,
  globals: { ...laptop, theme: "dark" },
};
export const PassedFold: Story = {
  globals: laptop,
  render: () => <GoalChecks fold />,
};
export const PassedFoldOpen: Story = {
  globals: laptop,
  render: () => <GoalChecks fold defaultOpen />,
};
export const Working: Story = {
  globals: laptop,
  render: () => <GoalChecks working />,
};
export const Refusal: Story = {
  globals: phone,
  render: () => <GoalChecks refused />,
};

export const Empty: Story = {
  globals: phone,
  render: () => (
    <main className={styles.stage}>
      <CheckProgress done={0} total={0} noun="checks" />
    </main>
  ),
};

export const LargeCount: Story = {
  globals: phone,
  render: () => (
    <main className={styles.stage}>
      <CheckProgress done={1240} total={2500} noun="checks" />
      <CheckPlainList>
        <CheckPlainRow
          mark="failed"
          label={storyDecision.goal.title}
          state="Failed twice"
        />
      </CheckPlainList>
    </main>
  ),
};
export const Enlarged: Story = {
  ...LargeCount,
  decorators: [
    (Story) => (
      <EnlargedText>
        <Story />
      </EnlargedText>
    ),
  ],
};
export const Arabic: Story = {
  globals: { ...phone, direction: "rtl" },
  tags: ["!rtl"],
  render: () => (
    <main className={styles.stage}>
      <CheckProgress done={3} total={6} noun="فحوص" />
      <CheckPlainList>
        <CheckPlainRow
          mark="failed"
          label={rightToLeft.titles.long}
          state="فشل مرتين"
        />
      </CheckPlainList>
    </main>
  ),
};
