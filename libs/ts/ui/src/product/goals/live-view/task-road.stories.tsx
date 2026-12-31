import type { Meta, StoryObj } from "@storybook/react-vite";
import { useLayoutEffect, useState } from "react";
import { ChevronRight } from "lucide-react";
import { Button } from "../../../primitives/button";
import {
  taskRoadStoryChapters,
  taskRoadStoryChildren,
  taskRoadStoryData,
} from "../../story-data/task-road";
import { DetailRequestRow, DetailSurface } from "./detail-surface";
import { GoalOutline } from "./goal-outline";
import { LiveHeader } from "./live-header";
import { LoadingLiveStage } from "./live-stage-state";
import { NowChapterCard } from "./now-chapter-card";
import { RecordList, RecordPanel, RecordRow } from "./record-panel";
import type { Chapter } from "./records";
import { LatestFilesShelf, TaskSteps } from "./task-checkpoint";
import { TaskRoadCanvas } from "./task-road-canvas";
import { WaitingRequestBar } from "./waiting-request-bar";
import { useMedia } from "./use-media";
import css from "./task-road.module.css";

type RoadStoryProps = {
  checkpoints?: number;
  zoom?: 0 | 1 | 2;
  filesShown?: number;
  terminal?: "done" | "failed" | "canceled";
  arrivals?: number;
  children?: boolean;
  outline?: boolean;
  beforeFirst?: boolean;
  enlarged?: boolean;
  forceCanvas?: boolean;
  stepTotal?: number;
  reportedLink?: boolean;
  view?: "loading" | "waiting" | "other" | "held" | "standard" | "document";
};

function TaskRoadStory({
  checkpoints = 3,
  zoom = 1,
  filesShown = 3,
  terminal,
  arrivals = 0,
  children,
  outline,
  beforeFirst,
  enlarged,
  forceCanvas,
  stepTotal = 7,
  reportedLink,
  view,
}: RoadStoryProps) {
  const [level, setLevel] = useState(zoom);
  const [chapterId, setChapter] = useState<string>();
  const [mode, setMode] = useState(outline ?? false);
  const [order, setOrder] = useState<"newest" | "oldest">("newest");
  const [open, setOpen] = useState(view === "standard" || view === "document");
  const [unseen, setUnseen] = useState(arrivals);
  const [paused, setPaused] = useState(false);
  const phone = useMedia("(max-width: 640px)");
  const outlined = mode || (phone && !forceCanvas);
  const {
    task,
    actor,
    enlargedActor,
    files,
    supportingFiles,
    proposal,
    request,
    checkpoint,
    record,
  } = taskRoadStoryData;
  const chapters = taskRoadStoryChapters(checkpoints, {
    beforeFirst,
    enlarged,
  });

  useLayoutEffect(() => {
    if (!enlarged) return;
    const old = document.documentElement.style.fontSize;
    document.documentElement.style.fontSize = "200%";
    return () => {
      document.documentElement.style.fontSize = old;
    };
  }, [enlarged]);

  const actorInView = enlarged ? enlargedActor : actor;
  const waiting = view === "waiting" || view === "other" || view === "held";
  const requestBar = waiting && (
    <WaitingRequestBar
      actor={actorInView}
      title={
        view === "held"
          ? `Answered ${request.answer}`
          : view === "other"
            ? actorInView.name
            : request.title
      }
      action={
        view === "held"
          ? "Undo"
          : view === "other"
            ? "View question"
            : "Open question"
      }
      amount={enlarged ? request.enlargedAmount : undefined}
      position={request.position}
      total={request.total}
      phone={phone}
      layout={outlined ? "outline" : "canvas"}
      taskRequest={{
        state: view,
        detail:
          view === "other"
            ? "Answers here or in their own chat"
            : "Waiting on you",
      }}
      onPrevious={() => undefined}
      onNext={() => undefined}
      onOpen={() => {
        setOpen(true);
      }}
    />
  );
  const shelfFiles = reportedLink
    ? [files[0], files[3], files[2]].filter((file) => file !== undefined)
    : files.slice(0, filesShown);
  const shelf = (
    <LatestFilesShelf
      files={shelfFiles}
      supporting={filesShown >= 3 ? supportingFiles : 0}
      empty={`${actor.name}’s files will appear here.`}
      outline={outlined}
      proposal={children ? proposal : undefined}
      onFile={() => {
        setOpen(true);
      }}
      onOpen={() => {
        setOpen(true);
      }}
      onProposal={() => {
        setOpen(true);
      }}
    />
  );
  const detail = (chapter: Chapter) => (
    <DetailSurface
      variant="task-checkpoint"
      heading={{ title: chapter.name, context: chapter.dates }}
    >
      <DetailRequestRow
        actor={actorInView}
        title={checkpoint.event}
        label={checkpoint.event}
        taskRecord={{ date: checkpoint.date }}
        onClick={() => {
          setOpen(true);
        }}
      />
    </DetailSurface>
  );
  const current = (incoming: boolean) => (
    <NowChapterCard
      title={chapters.at(-1)?.name}
      label={terminal ? "Last checkpoint" : "Now"}
      onOpen={() => {
        setLevel(2);
      }}
      taskCheckpoint={{ incoming }}
    >
      {!terminal && <TaskSteps done={task.doneSteps} total={stepTotal} />}
    </NowChapterCard>
  );

  return (
    <main className={css.storySurface}>
      <LiveHeader
        task={{
          title: enlarged ? task.enlargedTitle : task.title,
          status:
            terminal === "done"
              ? "Done"
              : terminal === "failed"
                ? "Failed"
                : terminal === "canceled"
                  ? "Canceled"
                  : waiting
                    ? "Waiting on a person"
                    : "Working",
          elapsed: task.elapsed,
          attempt: task.attempt,
          terminal,
          liveHref: task.liveHref,
          detail: task.detail,
          presence: [{ id: "viewer", name: actorInView.name, initials: "E" }],
        }}
        phone={phone}
        loading={view === "loading"}
        outlined={outlined}
        setOutlined={setMode}
        paused={paused}
        setPaused={setPaused}
        onHistory={() => {
          setOpen(true);
        }}
        onCopyLink={() => undefined}
      />
      {view === "loading" ? (
        <LoadingLiveStage phone={phone} task />
      ) : outlined ? (
        <>
          {requestBar}
          <GoalOutline
            label="Task outline"
            phone={phone}
            order={{ value: order, onChange: setOrder }}
            now={(() => {
              const latest = chapters.at(-1);
              return latest && !terminal
                ? {
                    id: latest.id,
                    title: latest.name,
                    age: latest.dates,
                    body: current(false),
                  }
                : undefined;
            })()}
            done={(order === "oldest"
              ? chapters.slice(0, -1)
              : chapters.slice(0, -1).toReversed()
            ).map((chapter) => ({
              id: chapter.id,
              title: chapter.name,
              age: chapter.dates,
              failed: chapter.hasFailure,
              open: chapterId === chapter.id,
              onOpenChange: (next) => {
                setChapter(next ? chapter.id : undefined);
              },
              body: chapterId === chapter.id ? detail(chapter) : null,
            }))}
            folds={shelf}
          />
        </>
      ) : (
        <TaskRoadCanvas
          chapters={chapters}
          level={level}
          chapterId={chapterId}
          terminal={terminal}
          beforeFirst={beforeFirst}
          hasFiles={filesShown > 0}
          newCheckpoints={unseen}
          shortcuts
          requestBar={requestBar}
          now={current}
          shelf={shelf}
          detail={detail}
          tally={() => checkpoint.tally}
          childTasks={children ? taskRoadStoryChildren(checkpoints) : []}
          onChild={() => {
            setOpen(true);
          }}
          onChildren={() => {
            setOpen(true);
          }}
          onZoom={setLevel}
          onChapter={(id) => {
            setChapter(id);
            if (id) setLevel(2);
          }}
          onOutline={() => {
            setMode(true);
          }}
          onFiles={() => {
            setOpen(true);
          }}
          onMarkSeen={() => {
            setUnseen(0);
          }}
        />
      )}
      {open && (
        <RecordPanel
          title={view === "document" ? record.documentTitle : record.title}
          context={actorInView.name}
          phone={phone}
          taskRecord={view === "document" ? "document" : "standard"}
          addressKey="task-record"
          close={() => {
            setOpen(false);
          }}
          foot={
            <Button
              size="page-action"
              density="compact"
              trailingIcon={ChevronRight}
              onClick={() => {
                setOpen(false);
              }}
            >
              Close record
            </Button>
          }
        >
          <RecordList>
            <RecordRow title={record.row.title} line={record.row.line} />
          </RecordList>
        </RecordPanel>
      )}
    </main>
  );
}

const meta = {
  title: "Product/Live view/Task road",
  component: TaskRoadStory,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof TaskRoadStory>;
export default meta;
type Story = StoryObj<typeof meta>;

export const Chapters: Story = {};
export const Overview: Story = { args: { zoom: 0 } };
export const Detail: Story = { args: { zoom: 2 } };
export const Start: Story = {
  args: { beforeFirst: true, checkpoints: 1, filesShown: 0 },
};
export const OneFile: Story = { args: { filesShown: 1 } };
export const Done: Story = { args: { terminal: "done" } };
export const Failed: Story = { args: { terminal: "failed" } };
export const Canceled: Story = { args: { terminal: "canceled" } };
export const Folded: Story = { args: { checkpoints: 39 } };
export const FoldedOverview: Story = { args: { checkpoints: 39, zoom: 0 } };
export const Arrivals: Story = { args: { checkpoints: 12, arrivals: 3 } };
export const ChildTasks: Story = { args: { children: true } };
export const Outline: Story = { args: { outline: true } };
export const Waiting: Story = { args: { view: "waiting" } };
export const TaskDetailsOpen: Story = {
  args: { view: "waiting" },
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(
      await canvas.findByRole("button", { name: "Task details" }),
    );
  },
};

export const TaskDetailsOpenPhone: Story = {
  args: { view: "waiting" },
  globals: { viewport: { value: "phone", isRotated: false } },
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(
      await canvas.findByRole("button", { name: "Task details" }),
    );
  },
};
export const WaitingOnSomeoneElse: Story = { args: { view: "other" } };
export const AnswerHeld: Story = { args: { view: "held" } };
export const Record: Story = { args: { view: "standard" } };
export const Document: Story = { args: { view: "document" } };
export const Loading: Story = { args: { view: "loading" } };
export const NarrowEnlarged: Story = {
  args: { checkpoints: 39, outline: true, enlarged: true, view: "waiting" },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const NarrowEnlargedCanvas: Story = {
  args: { checkpoints: 39, enlarged: true, forceCanvas: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const HundredSteps: Story = {
  args: { stepTotal: 100 },
};
export const LargeSteps: Story = {
  args: { stepTotal: 101 },
};
export const ReportedLink: Story = {
  args: { reportedLink: true },
};
export const ReportedLinkPhone: Story = {
  args: { reportedLink: true, outline: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};
