import type { Meta, StoryObj } from "@storybook/react-vite";
import { History } from "lucide-react";
import { useState } from "react";
import { Card } from "../../../primitives/card";
import { Tray, TrayHeader } from "../../../primitives/tray";
import { ProvenanceLine } from "../../shared/provenance-line";
import { PhoneStoryShell } from "../../story-data/phone-story-shell";
import {
  completedRefundChapters,
  partnerChapters,
  partnerTask,
  reconciliationChapters,
  reconciliationEarlier,
  reconciliationTask,
  refundChapters,
  refundStarted,
  refundTask,
  welcomeChapters,
  welcomeTask,
} from "../../story-data/task-chapters";
import { agent } from "../../story-data/world";
import { minute } from "../now-line/elapsed-minutes";
import { ChapterSpine } from "./chapter-spine";
import styles from "./chapter-spine-stories.module.css";

const meta = {
  title: "Product/Tasks/ChapterSpine",
  parameters: { layout: "padded" },
} satisfies Meta;
export default meta;
type Story = StoryObj<typeof meta>;

const runs = [
  { label: "Live, waiting on you", task: refundTask, chapters: refundChapters },
  { label: "One chapter", task: welcomeTask, chapters: welcomeChapters },
  { label: "Failed end", task: partnerTask, chapters: partnerChapters },
  { label: "Done end", task: refundTask, chapters: completedRefundChapters },
  {
    label: "30 chapters, worst case",
    task: reconciliationTask,
    chapters: reconciliationChapters,
    earlier: reconciliationEarlier,
  },
];

function DownTray() {
  const [lastChangedAt] = useState(() => Date.now() - 4 * minute);
  const chapters = refundChapters.map((chapter) =>
    chapter.state === "live"
      ? { ...chapter, timing: { started: refundStarted, lastChangedAt } }
      : chapter,
  );

  return (
    <Tray>
      <TrayHeader
        icon={History}
        heading={<h2>Chapters · {chapters.length}</h2>}
      />
      <Card>
        <ChapterSpine chapters={chapters} variant="down" />
      </Card>
    </Tray>
  );
}

export const Across: Story = {
  render: () => (
    <section className={styles.acrossStage} aria-label="Chapters across">
      {runs.map(({ label, task, chapters, earlier }) => (
        <div key={label} className={styles.run}>
          <p className={styles.runLabel}>{label}</p>
          <Tray>
            <TrayHeader
              icon={History}
              heading={
                <h2>
                  <span className={styles.key}>{task.key}</span>
                  {task.title}
                </h2>
              }
            />
            <Card size="tight" className={styles.acrossCard}>
              <ChapterSpine
                chapters={chapters}
                earlier={earlier}
                label={`${task.title} chapters`}
              />
            </Card>
          </Tray>
        </div>
      ))}
    </section>
  ),
};

export const Down: Story = {
  render: () => (
    <div className={styles.narrowStage}>
      <DownTray />
    </div>
  ),
};

const harbor = agent(refundTask.agent);

export const Phone: Story = {
  parameters: { layout: "fullscreen" },
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <PhoneStoryShell
      space={refundTask.space}
      section="Tasks"
      tab="Spaces"
      inbox={3}
      push={{ back: "Tasks", title: refundTask.key }}
    >
      <div className={styles.phoneBody}>
        <div className={styles.phoneHead}>
          <h2 className={styles.title}>{refundTask.title}</h2>
          <ProvenanceLine
            segments={[
              {
                kind: "agent",
                name: refundTask.agent,
                forName: "you",
                harness: harbor ? { harness: harbor.harness } : undefined,
              },
            ]}
          />
        </div>
        <DownTray />
      </div>
    </PhoneStoryShell>
  ),
};

export const SentenceTrail: Story = {
  render: () => (
    <div className={styles.narrowStage}>
      <Card>
        <h2 className={styles.title}>{refundTask.title}</h2>
        <ChapterSpine chapters={refundChapters} variant="sentence" />
        <ChapterSpine
          chapters={partnerChapters}
          variant="sentence"
          className={styles.failedTrail}
        />
      </Card>
    </div>
  ),
};
