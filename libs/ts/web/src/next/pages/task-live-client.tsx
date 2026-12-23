"use client";

import { useRouter, useSearchParams } from "next/navigation";
import {
  useContext,
  useEffect,
  useLayoutEffect,
  useMemo,
  useState,
} from "react";

import type { TaskDetail } from "../../api/tasks";
import type { Outline } from "../../live/live-outline";
import { routePath } from "../../routes";
import {
  sceneRouteHref,
  type SceneNavigation,
} from "../../shell/route-navigation";
import {
  TaskLiveView,
  type TaskLiveAddress,
  type TaskLiveViewProps,
} from "../../views/spaces/outlines/task-live-view/task-live-view";
import { taskQuestionBinding } from "../../views/spaces/outlines/task-live-view/model";
import { CurrentLiveView } from "../layouts/current-namespace";
import { spaceFileHref } from "./files-data";
import { liveTask, projectLiveScene } from "./task-live-projection";
import { LiveRequest } from "./task-live-request";
import {
  canActInSpace,
  projectTask,
  waitingHoldEntry,
  type TaskClock,
  type TaskSpaceAccess,
} from "./task-projection";
import { useTaskDecision } from "./task-session";
import { useTaskReview } from "./use-task-review";
import { taskFileContentUrl } from "./task-texts";
import { useDevice } from "./use-phone";

const CHAPTER = /^[1-9]\d{0,8}$/u;
const noop = () => {};

function useMinuteClock(clock: TaskClock, running: boolean): TaskClock {
  const [now, setNow] = useState(clock.now);
  useEffect(() => {
    if (!running) return;
    const timer = setInterval(() => {
      setNow(Date.now());
    }, 60_000);
    return () => {
      clearInterval(timer);
    };
  }, [running]);
  return useMemo(
    () => ({ timeZone: clock.timeZone, now: Math.max(now, clock.now) }),
    [clock, now],
  );
}

export interface TaskLiveClientProps {
  scene: SceneNavigation;
  webBase: string;
  namespaceId: string;
  reader: string;
  space: TaskSpaceAccess;
  detail: TaskDetail;
  index: Outline;
  chapter: Outline | null;
  clock: TaskClock;
}

export function TaskLiveClient({
  scene,
  webBase,
  namespaceId,
  reader,
  space,
  detail,
  index: firstIndex,
  chapter: firstChapter,
  clock: pageClock,
}: TaskLiveClientProps) {
  const router = useRouter();
  const context = useContext(CurrentLiveView);
  const device = useDevice();
  const phone = device === "phone";
  const at = useSearchParams().get("at") ?? undefined;
  const [first] = useState(() => ({
    index: firstIndex,
    chapter: firstChapter ?? undefined,
    selected: firstChapter?.chapters[0]?.number,
  }));
  const account = context?.reader;
  const { draw } = context ?? {};
  useLayoutEffect(
    () =>
      account
        ? draw?.({
            reader: account,
            namespaceId,
            namespace: scene.namespace,
            spaceId: scene.spaceId,
            space: scene.spaceSlug,
            task: detail.task_id,
            key: detail.key,
            ...first,
          })
        : undefined,
    [
      account,
      draw,
      namespaceId,
      scene.namespace,
      scene.spaceId,
      scene.spaceSlug,
      detail.task_id,
      detail.key,
      first,
    ],
  );
  const registered = context?.page?.task === detail.task_id;
  const session = registered ? context.outline.session : undefined;
  const snapshot = session ? context?.outline.snapshot : undefined;
  const index = snapshot ? snapshot.index : first.index;
  const latest = index?.header?.latest_chapter ?? undefined;
  const number =
    at === undefined ? latest : CHAPTER.test(at) ? Number(at) : undefined;
  const selected = snapshot ? snapshot.selected : first.selected;
  const body = (snapshot ? snapshot.body : first.chapter) ?? null;

  useEffect(() => {
    if (number !== undefined) session?.select(number);
  }, [session, number]);

  const [view, setView] = useState<Omit<TaskLiveAddress, "chapterId">>(() => ({
    mode: "canvas",
    zoom: at === undefined ? 1 : 2,
  }));
  const address: TaskLiveAddress = {
    ...view,
    mode: device === "desktop" ? view.mode : "outline",
    chapterId: at,
  };
  const canvas = device === "desktop" && view.mode === "canvas";
  const more = index?.next_cursor != null;
  const status = snapshot?.status;
  useEffect(() => {
    // The canvas draws the whole road; the outline pages as it is read.
    if (canvas && more && status === "ready") session?.loadMore();
  }, [canvas, more, status, session, index?.next_cursor]);

  const [order, setOrder] = useState<"newest" | "oldest">("newest");
  const clock = useMinuteClock(
    pageClock,
    !detail.ended_at && !index?.header?.ended_at,
  );
  const source = {
    webBase,
    namespace: scene.namespace,
    space: scene.spaceSlug,
    task: detail.task_id,
  };
  const permissions = scene.navigation.permissions;
  const canAct =
    (permissions?.has("write_content") ?? false) && canActInSpace(space);
  const task = liveTask(detail, index);
  const waits = index?.header?.waits ?? [];
  const own = waits.filter(({ waits_on }) => waits_on?.id === reader);
  const [chosen, setChosen] = useState<string>();
  const [decisionOpen, setDecisionOpen] = useState(false);
  const request =
    waits.find(({ id }) => id === chosen) ?? own[0] ?? waits[0] ?? undefined;
  const holds = own.flatMap(
    (entry) => waitingHoldEntry(task, entry, clock) ?? [],
  );
  const decision = useTaskDecision(
    source,
    canAct,
    request?.id,
    holds,
    () => {
      session?.refresh();
    },
    clock.timeZone,
    reader,
  );

  const liveHref =
    sceneRouteHref(webBase, scene, "task_live", detail.key) ?? "";
  const taskHref = sceneRouteHref(webBase, scene, "task", detail.key) ?? "";
  const requestHref = (key: string) => {
    const target = URL.parse(taskHref, webBase);
    target?.searchParams.set("request", key);
    return target?.href;
  };
  const chapterQuery = at === undefined ? "" : `?at=${at}`;
  const download = (file: string, version: number) =>
    taskFileContentUrl(source, file, version).href;
  const fileHref = (name: string, version?: number) =>
    spaceFileHref(webBase, scene, name, version);

  const current = number !== undefined && selected === number;
  const opened = current && body?.chapters[0]?.number === number ? body : null;
  const live = projectLiveScene({
    detail,
    index,
    open: {
      number,
      body: opened,
      state:
        opened || number === undefined
          ? undefined
          : current && snapshot?.chapterUnavailable
            ? "unavailable"
            : snapshot?.status === "offline"
              ? { retry: () => session?.retry() }
              : "loading",
    },
    people: snapshot?.people ?? [],
    reader,
    clock,
    liveHref,
    taskHref,
    chapterHref: (chapter) => `${liveHref}?at=${String(chapter)}`,
    childHref: (key) => sceneRouteHref(webBase, scene, "task_live", key),
    knowledgeHref: routePath("knowledge", {
      namespace: scene.namespace,
      space: scene.spaceSlug,
    }),
    requestHref,
    download,
    fileHref,
  });
  const offline = snapshot?.status === "offline";
  const shown = offline
    ? {
        ...live,
        notice: { kind: "offline" as const, text: "Can’t update this page." },
      }
    : live;

  const answerRecord = decision.answerRecord;
  const answered = live.requests.find(({ id }) => id === request?.id);
  const subject = answered && taskQuestionBinding(scene.namespace, answered);
  const answers: TaskLiveViewProps["answers"] =
    answerRecord && subject
      ? {
          [subject.requestId]: {
            subject,
            optionId: answerRecord.optionId,
            text: answerRecord.words,
            status: answerRecord.due === undefined ? "recorded" : "held",
            when: answerRecord.date,
            channel: answerRecord.channel,
          },
        }
      : {};

  const position = Math.max(
    0,
    own.findIndex(({ id }) => id === request?.id),
  );
  const step = (by: number) => {
    setChosen(own[(position + own.length + by) % own.length]?.id);
  };
  // A question asked without blocking waits on its reader just the same.
  const asking =
    request && task.state === "working"
      ? { ...task, state: "waiting" as const }
      : task;
  const projected = projectTask(asking, {
    reader,
    space,
    writable: canAct,
    clock,
    checkpoints: [],
    result: task.result,
    files: [],
    waitingRequest: request,
    taskHref,
    requestHref,
    fileHref,
  });
  const review = useTaskReview(
    source,
    false,
    task.result_version,
    task.result_version,
    {
      liveResult: projected.liveResult,
      onVerified: noop,
      onVerdictApplied: () => {
        session?.refresh();
      },
      onVersionChanged: noop,
      onRefresh: () => {
        session?.refresh();
      },
    },
  );
  const card = (variant: "dock" | "card") =>
    request && (
      <LiveRequest
        key={request.id}
        variant={variant}
        requestHref={requestHref(request.key ?? "")}
        {...scene}
        {...projected}
        canAct={canAct}
        webBase={webBase}
        taskId={detail.task_id}
        taskKey={detail.key}
        taskHref={taskHref}
        layout="page"
        device={phone ? "phone" : "desktop"}
        availability={offline ? "read-only" : "ready"}
        version={0}
        stale={false}
        tab="result"
        onTabChange={noop}
        documents={[]}
        reviewers={[]}
        planSheet=""
        onPreviewFileChange={noop}
        onResultFileChange={noop}
        onVersionChange={noop}
        onChapterChange={noop}
        onDecisionOpenChange={setDecisionOpen}
        decisionOpen={decisionOpen}
        onDialogChange={noop}
        onStepUpChange={noop}
        navigate={(href) => {
          router.push(href);
        }}
        onRetry={() => session?.retry()}
        onLatest={noop}
        onVerdict={review.onVerdict}
        pendingVerdict={review.pendingVerdict}
        decisionError={review.decisionError}
        onClearDecisionError={review.clearError}
        verdictConflict={review.conflict}
        decidedNow={review.decidedNow}
        onReview={noop}
        onCancel={noop}
        answerRecord={answerRecord}
        requestPager={
          own.length > 1
            ? {
                position: position + 1,
                total: own.length,
                onPrevious: () => {
                  step(-1);
                },
                onNext: () => {
                  step(1);
                },
              }
            : undefined
        }
        onAnswer={decision.onAnswer}
        onApproval={decision.onApproval}
        onUndoAnswer={decision.onUndoAnswer}
      />
    );

  if (
    context &&
    (context.endingSession || (registered && status === "refused"))
  )
    return null;

  return (
    <TaskLiveView
      {...scene}
      webBase={webBase}
      taskId={detail.task_id}
      taskKey={detail.key}
      readerId={reader}
      scene={shown}
      address={address}
      phone={phone}
      shortcuts
      actors={Object.fromEntries(
        [live.agent, ...live.children.map(({ actor }) => actor)].map((name) => [
          name,
          { name },
        ]),
      )}
      availability={
        at !== undefined &&
        (number === undefined ||
          (snapshot ? current && snapshot.chapterUnavailable : !first.chapter))
          ? "unavailable"
          : undefined
      }
      answers={answers}
      linkQuery={chapterQuery}
      pause={
        session && {
          paused: snapshot?.paused ?? false,
          arrivals: snapshot?.arrivals ?? 0,
          onChange: (next) => {
            session.setPaused(next);
          },
        }
      }
      chapterPage={
        more
          ? {
              has: true,
              loading: status === "reading",
              load: () => session?.loadMore(),
            }
          : undefined
      }
      requestCard={{
        select: (id) => {
          setChosen(id);
        },
        card: () => card("card"),
        dock: phone ? card("dock") : undefined,
      }}
      outlineOrder={order}
      onOutlineOrderChange={(next) => {
        setOrder(next);
        session?.setOrder(next);
      }}
      onAddressChange={({ chapterId, mode, ...next }) => {
        setView({
          ...next,
          mode: device === "desktop" ? mode : view.mode,
        });
        if (chapterId === at) return;
        const url = new URL(window.location.href);
        if (chapterId) url.searchParams.set("at", chapterId);
        else url.searchParams.delete("at");
        window.history.pushState(null, "", url);
      }}
      onBack={() => {
        router.push(
          routePath("tasks", {
            namespace: scene.namespace,
            space: scene.spaceSlug,
          }),
        );
      }}
      onRetry={() => session?.retry()}
      onNavigate={(href) => {
        router.push(href);
      }}
      onCopyLink={noop}
      canAnswer={(id) => canAct && own.some((entry) => entry.id === id)}
      canDecideProposal={false}
      onAnswer={noop}
      onUndo={(pick) => {
        const ask = projected.scene.ask;
        if (ask?.id === pick.subject.requestId && answerRecord)
          void decision.onUndoAnswer(ask, answerRecord);
      }}
      onProposal={noop}
      onVerdict={noop}
      onSuggest={noop}
      onWithdraw={noop}
    />
  );
}
