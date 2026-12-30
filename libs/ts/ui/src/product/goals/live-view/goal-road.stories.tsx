import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  useLayoutEffect,
  useState,
  type CSSProperties,
  type ReactNode,
} from "react";
import { fn } from "storybook/test";
import { world } from "../../story-data/world";
import { GoalRoadCanvas, type GoalRoadCanvasProps } from "./goal-road-canvas";
import { ErrorState } from "../../../patterns/error-state";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { GoalOutline } from "./goal-outline";
import { GoalViewSurface } from "./goal-view-surface";
import { LoadingLiveStage, UnassignedNotice } from "./live-stage-state";
import { RecordList, RecordPanel } from "./record-panel";
import { DetailColumn } from "./detail-column";
import { DetailAction, DetailEvent, DetailSurface } from "./detail-surface";
import { NowChapterCard } from "./now-chapter-card";
import { WaitingRequestBar } from "./waiting-request-bar";
import { ChapterStation, Finish, NextStation, TaskRow } from "./road-parts";
import type { Chapter, GoalRoad, Thing } from "./records";
import { useMedia } from "./use-media";

function fixture<T>(record: T | null | undefined): T {
  if (record === undefined || record === null)
    throw new Error(
      "The goal road needs its actors, task records and chapter steps.",
    );
  return record;
}

const pursuer = fixture(world.agents.find(({ name }) => name === "Harbor"));
const actor = {
  name: pursuer.name,
  harness: pursuer.harness,
  tint: pursuer.tint,
};
const person = fixture(world.people.find(({ id }) => id === "elena"));
const owner = { name: person.name, initials: person.initial };
const schedule = fixture(world.tasks.find(({ key }) => key === "T-22"));
const sendDate = fixture(
  world.requests.find(({ id, task }) => id === "r14" && task === schedule.key),
);
const preview = fixture(world.tasks.find(({ key }) => key === "T-29"));
const task = {
  id: schedule.key,
  title: schedule.title,
  line: schedule.now,
  who: schedule.agent,
  kind: "waiting",
  days: sendDate.options,
} satisfies Thing;
const stoppedTask = {
  id: preview.key,
  title: preview.title,
  line: preview.now,
  who: preview.agent,
  kind: "stopped",
} satisfies Thing;
const earlier = {
  id: "earlier",
  name: "The launch checklist is in place",
  dates: "Nov 3–13",
  things: [],
  tasksDone: 2,
  notes: 0,
} satisfies Chapter;
const live = {
  id: "live",
  name: "Checking launch copy against the plan sheet",
  dates: "Since Nov 24",
  live: true,
  tasksDone: 0,
  notes: 0,
  things: [task],
} satisfies Chapter;
const checks = [
  {
    id: "limits",
    key: "C-1",
    name: "Plan limits match the shipped plan sheet",
    state: "failed",
    words: "Failed",
  },
  {
    id: "assets",
    key: "C-2",
    name: "Eight launch assets checked",
    state: "says",
    words: "Harbor says it passes",
  },
  {
    id: "clarity",
    key: "C-3",
    name: "Clear for non-technical buyers",
    state: "unchecked",
    words: "You decide",
    viewerDecides: true,
  },
] satisfies GoalRoad["checks"];
const scene = {
  chapters: [earlier, live],
  steps: [
    {
      id: "publish",
      title: "Publish the FAQ",
      line: "The plan includes this",
      symbol: "page",
    },
  ],
  checks,
  startLabel: "Started Nov 3",
  lastSeenChapterId: earlier.id,
  due: "Dec 10",
} satisfies GoalRoadCanvasProps["scene"];

function RoadStory(
  props: Omit<GoalRoadCanvasProps, "phone"> & { phone?: boolean },
) {
  const [level, setLevel] = useState(props.level);
  const [chapterId, setChapterId] = useState(props.chapterId);
  const narrow = useMedia("(max-width: 640px)");
  return (
    <div>
      <GoalRoadCanvas
        {...props}
        phone={props.phone ?? narrow}
        level={level}
        chapterId={chapterId}
        onLevel={setLevel}
        onChapter={setChapterId}
      />
    </div>
  );
}

function DetailStory({
  chapter,
  height,
  style,
}: {
  chapter: Chapter;
  height: number;
  style: CSSProperties;
}) {
  const [open, setOpen] = useState(false);
  const event = (
    <DetailEvent
      actor={actor}
      title={`${actor.name} opened the chapter`}
      date={chapter.dates}
      excerpt="The checklist now includes the launch assets."
      open={open}
      onOpenChange={setOpen}
    />
  );
  return (
    <DetailSurface
      data-detail-sheet=""
      style={style}
      compact={height < 300}
      heading={{
        title: chapter.name,
        context: chapter.dates,
        actions: (
          <DetailAction size="sm" onClick={fn()}>
            Records
          </DetailAction>
        ),
      }}
      columns={{ single: true }}
    >
      <DetailColumn
        room={Math.max(100, height - 80)}
        all={fn()}
        expanded={open ? "opened" : undefined}
        lanes={[
          { title: "Key events", rows: [{ id: "opened", content: event }] },
          {
            title: "Tasks",
            rows: chapter.things.map((thing) => ({
              id: thing.id,
              content: <TaskRow thing={thing} detail onClick={fn()} />,
            })),
          },
        ]}
      />
    </DetailSurface>
  );
}

const meta = {
  title: "Product/Goals/Live view",
  component: RoadStory,
  parameters: { layout: "fullscreen" },
  decorators: [
    (Story, { name, parameters }) => (
      <GoalViewSurface
        render={<main />}
        style={{ minBlockSize: "100dvh", background: "var(--color-surface)" }}
      >
        {parameters.hasPageHeading !== true && (
          <VisuallyHidden render={<h1 />}>{name}</VisuallyHidden>
        )}
        <Story />
      </GoalViewSurface>
    ),
  ],
  args: {
    scene,
    actor,
    actors: { [actor.name]: actor, [owner.name]: owner },
    level: 1,
    paused: false,
    open: fn(),
    openEarlier: fn(),
    onLevel: fn(),
    onChapter: fn(),
    renderNow: (chapter, _rows, layout) => (
      <NowChapterCard
        title={chapter.name}
        canvas={layout}
        onOpen={fn()}
        groups={[
          {
            title: "Waiting on you",
            rows: chapter.things.map((thing) => (
              <TaskRow
                key={thing.id}
                thing={thing}
                canvas={layout}
                onClick={fn()}
              />
            )),
          },
        ]}
        more={{ count: 2, open: fn() }}
      />
    ),
    renderDetail: (chapter, height, style) => (
      <DetailStory chapter={chapter} height={height} style={style} />
    ),
  },
} satisfies Meta<typeof RoadStory>;

export default meta;
type Story = StoryObj<typeof meta>;
export const Chapters: Story = {};
export const Overview: Story = { args: { level: 0 } };
export const Detail: Story = { args: { level: 2, chapterId: earlier.id } };
export const FirstChapter: Story = {
  args: { scene: { ...scene, chapters: [live], lastSeenChapterId: undefined } },
};
export const FirstVisit: Story = {
  args: { scene: { ...scene, lastSeenChapterId: undefined } },
};
export const VisitsDisabled: Story = { args: { trackVisits: false } };
export const EmptyRoad: Story = {
  args: { scene: { ...scene, chapters: [], steps: [], checks: [] } },
};
export const Achieved: Story = {
  args: {
    scene: {
      ...scene,
      chapters: [earlier, { ...live, live: false }],
      steps: [],
      ended: "Achieved Nov 25",
      endState: "achieved",
    },
    playback: { event: "achieved", occurrence: 0 },
  },
};
export const Dropped: Story = {
  args: {
    scene: {
      ...scene,
      chapters: [earlier],
      steps: [],
      ended: "Dropped Nov 25",
      endState: "dropped",
    },
  },
};
export const ReducedMotion: Story = {
  args: { playback: { event: "catch-up", occurrence: 0 } },
  globals: { motion: "reduce" },
};
function EnlargedText({ children }: { children: ReactNode }) {
  useLayoutEffect(() => {
    const root = document.documentElement;
    const previous = root.style.fontSize;
    root.style.fontSize = "200%";
    return () => {
      root.style.fontSize = previous;
    };
  }, []);
  return children;
}

export const NarrowAndEnlarged: Story = {
  decorators: [
    (Story) => (
      <EnlargedText>
        <div style={{ width: 320 }}>
          <Story />
        </div>
      </EnlargedText>
    ),
  ],
  globals: { viewport: { value: "phone", isRotated: false } },
  args: {
    phone: true,
    scene: {
      ...scene,
      chapters: [
        earlier,
        {
          ...live,
          name: "承認済みの地域別価格表と年間エンタープライズ契約の更新を確認する",
        },
      ],
      steps: [
        {
          id: "long",
          title: "Jahresabschlussprüfung für alle regionalen Vertriebspartner",
          line: "",
        },
      ],
    },
  },
};

const stationSpecimen = {
  display: "grid",
  minBlockSize: "10rem",
  alignItems: "start",
  justifyItems: "start",
} satisfies CSSProperties;

export const Parts: Story = {
  render: () => (
    <div>
      <div style={{ display: "grid", gap: 32, padding: 24, maxWidth: 320 }}>
        <div style={stationSpecimen}>
          <ChapterStation chapter={earlier} open={fn()} />
        </div>
        <div style={stationSpecimen}>
          <ChapterStation
            chapter={{
              ...earlier,
              things: [
                {
                  id: "failed",
                  title: fixture(checks[0]).name,
                  line: fixture(checks[0]).words,
                  kind: "checked",
                  state: "failed",
                },
              ],
            }}
            open={fn()}
            small
          />
        </div>
        <div style={stationSpecimen}>
          <NextStation
            step={fixture(scene.steps[0])}
            actor={owner}
            offset={0}
            open={fn()}
          />
        </div>
        <NowChapterCard>
          <TaskRow thing={task} approver={owner} onClick={fn()} />
          <TaskRow
            thing={stoppedTask}
            outcome={stoppedTask.line}
            onClick={fn()}
          />
        </NowChapterCard>
        <div style={{ paddingBlockEnd: 34 }}>
          <Finish scene={scene} open={fn()} compact={false} />
        </div>
      </div>
    </div>
  ),
};

export const Outline: Story = {
  render: function Render() {
    const phone = useMedia("(max-width: 640px)");
    const chapters: readonly Chapter[] = scene.chapters;
    const current = chapters.find((chapter) => chapter.live);
    const done = chapters.filter((chapter) => !chapter.live).toReversed();
    return (
      <GoalOutline
        label="Goal outline"
        phone={phone}
        now={
          current
            ? {
                id: current.id,
                title: current.name,
                age: current.dates,
                body: <TaskRow thing={task} outline onClick={fn()} />,
              }
            : undefined
        }
        done={done.map((chapter) => ({
          id: chapter.id,
          title: chapter.name,
          age: chapter.dates,
          failed: chapter.hasFailure || (chapter.tasksFailed ?? 0) > 0,
          body: <p>{chapter.dates}</p>,
        }))}
      />
    );
  },
};

export const WaitingOnYou: Story = {
  render: function Render() {
    const phone = useMedia("(max-width: 640px)");
    return (
      <WaitingRequestBar
        actor={actor}
        title={sendDate.q}
        action="Answer"
        position={1}
        total={2}
        phone={phone}
        layout="outline"
        onPrevious={fn()}
        onNext={fn()}
        onOpen={fn()}
      />
    );
  },
};

export const ChapterPanel: Story = {
  render: function Render() {
    const phone = useMedia("(max-width: 640px)");
    return (
      <div style={{ maxWidth: 420, margin: "var(--space-lg)" }}>
        <RecordPanel
          addressKey={earlier.id}
          title={earlier.name}
          context={earlier.dates}
          phone={phone}
          close={fn()}
        >
          <RecordList>
            <li>{earlier.tasksDone} tasks done</li>
            <li>{earlier.notes} notes</li>
          </RecordList>
        </RecordPanel>
      </div>
    );
  },
};

export const Loading: Story = {
  render: function Render() {
    const phone = useMedia("(max-width: 640px)");
    return <LoadingLiveStage phone={phone} />;
  },
};

export const Handoff: Story = {
  args: { actor: owner },
  render: function Render({ actor }) {
    const phone = useMedia("(max-width: 640px)");
    return (
      <UnassignedNotice
        phone={phone}
        actor={actor}
        onNavigate={fn()}
        prompt={{
          href: "/rowanfield/crew/goals/G-1",
          connected: true,
          words: "Pursue Crew launch.",
        }}
      />
    );
  },
};

export const LongActorName: Story = {
  ...Handoff,
  args: { actor: { ...actor, name: world.worstCase.longNonLatinName } },
};

export const Offline: Story = {
  parameters: { hasPageHeading: true },
  render: () => (
    <ErrorState
      variant="offline"
      title="You’re offline"
      detail="Connect again to see the live view."
      appearance="shell"
      size="full"
    />
  ),
};
