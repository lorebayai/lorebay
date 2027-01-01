import { IntlProvider } from "#translator";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { expect, within } from "storybook/test";
import { Button } from "../../../primitives/button";
import { FilePreview } from "../../files/file-preview";
import { AgentQuote } from "../../shared/agent-quote";
import { StatusLabel } from "../../shared/status-label";
import { QuestionSheet } from "../../shared/waiting-card";
import { checkGoal, checkHelpDesk } from "../../story-data/check-examples";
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
  const goal = fold ? checkHelpDesk : checkGoal;
  const checks = goal.checks;
  const passed = checks.filter(({ mark }) => mark === "done");
  const waiting =
    checks.find(({ mark }) => mark === "waiting") ?? checkGoal.checks[3];
  const [active, setActive] = useState<string>(waiting.id);
  const [answering, setAnswering] = useState(false);
  const opened = checks.find(({ id }) => id === active) ?? waiting;
  const status = <StatusLabel object="goal" state={fold ? "risk" : "on"} />;
  const question =
    opened.mark === "waiting"
      ? fold
        ? "Does it sound like us?"
        : "Is the refund policy ready?"
      : opened.label;

  return (
    <main className={styles.stage}>
      <header className={styles.goalHeader}>
        <h1>{goal.name}</h1>
        <div className={styles.desktopStatus}>{status}</div>
      </header>
      <CheckWithOpen
        progress={
          <CheckProgress
            done={passed.length}
            total={checks.length}
            noun="checks"
            status={<div className={styles.phoneStatus}>{status}</div>}
            meta={<span className={styles.desktopStatus}>{goal.due}</span>}
          />
        }
        list={
          <CheckPlainList
            passedFold={
              fold
                ? {
                    count: passed.length,
                    defaultOpen,
                    children: passed.map(({ id, ...row }) => (
                      <CheckPlainRow key={id} {...row} />
                    )),
                  }
                : undefined
            }
          >
            {checks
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
            {!fold && (
              <div className={styles.preview}>
                <FilePreview
                  {...storyDecisionFiles.policy}
                  copy={filePreviewCopy}
                  embedded
                />
              </div>
            )}
            <div className={styles.answerTeaser}>
              <QuestionSheet
                title={question}
                lead={
                  fold && (
                    <AgentQuote variant="display" text={checkHelpDesk.quote} />
                  )
                }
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
                title={question}
                asker={storyDecision.file.asker}
                emphasis={fold ? "figure" : undefined}
                lead={
                  fold && (
                    <AgentQuote variant="display" text={checkHelpDesk.quote} />
                  )
                }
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
      <IntlProvider
        locale="ar-EG"
        messages={{
          ui: {
            goalChecks: {
              checkSummary: { count: "<n>{done}</n> من <n>{total}</n>" },
            },
          },
        }}
      >
        <CheckProgress done={3} total={6} noun="فحوص" />
      </IntlProvider>
      <CheckPlainList>
        <CheckPlainRow
          mark="failed"
          label={rightToLeft.titles.long}
          state="فشل مرتين"
        />
      </CheckPlainList>
    </main>
  ),
  play: async ({ canvasElement }) => {
    await expect(
      within(canvasElement).getByRole("meter", { name: "فحوص" }),
    ).toHaveAttribute("aria-valuetext", "٣ من ٦");
  },
};
