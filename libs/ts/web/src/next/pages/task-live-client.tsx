"use client";

import { useTranslations } from "#translator";
import type { RecordPinControls } from "@lorebay/ui/pin-button";
import { createToaster, ToastRegion } from "@lorebay/ui/toast";
import { useRouter, useSearchParams } from "next/navigation";
import {
  useContext,
  useEffect,
  useEffectEvent,
  useLayoutEffect,
  useMemo,
  useOptimistic,
  useRef,
  useState,
  useTransition,
} from "react";

import type { TaskDetail } from "../../api/tasks";
import {
  DEFAULT_LIVE_VIEW_CHOICE,
  type LiveViewChoice,
} from "../../api/view-choices";
import type { Outline } from "../../live/live-outline";
import { routePath } from "../../routes";
import { newIdempotencyKey, refusalText } from "../../shell/action-result";
import { refreshPage } from "../../shell/navigation";
import { usePinUndoFeedback } from "../../shell/pin-undo";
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
import { taskPinAction } from "../actions/task-pin";
import { saveLiveViewChoiceAction } from "../actions/view-choice";
import { CurrentLiveView } from "../layouts/current-namespace";
import { spaceFileHref } from "./files-data";
import { networkResult } from "./network-result";
import {
  CHAPTER,
  decided,
  isReview,
  liveTask,
  namedAgents,
  projectLiveScene,
  requestWording,
  waitingItem,
} from "./task-live-projection";
import { LiveRequest } from "./task-live-request";
import {
  canActInSpace,
  projectTask,
  requester,
  waitingHoldEntry,
  type TaskClock,
  type TaskSpaceAccess,
} from "./task-projection";
import { useTaskDecision } from "./task-session";
import { taskFileContentUrl } from "./task-texts";
import { useDevice } from "./use-phone";

const noop = () => {};

function zoomLevel(zoom: LiveViewChoice["zoom"]): TaskLiveAddress["zoom"] {
  if (zoom === "overview") return 0;
  if (zoom === "detail") return 2;
  return 1;
}

function zoomName(zoom: TaskLiveAddress["zoom"]): LiveViewChoice["zoom"] {
  if (zoom === 0) return "overview";
  if (zoom === 2) return "detail";
  return "chapters";
}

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
    () => ({ ...clock, now: Math.max(now, clock.now) }),
    [clock, now],
  );
}

export interface TaskLivePinState {
  pinned: boolean;
  place?: number;
  pinnedBy?: string;
}

export interface TaskLiveClientProps {
  scene: SceneNavigation;
  webBase: string;
  namespaceId: string;
  reader: string;
  space: TaskSpaceAccess & {
    name?: string;
    archived?: boolean;
    held?: boolean;
  };
  pin?: TaskLivePinState;
  choice?: LiveViewChoice;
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
  pin,
  choice = DEFAULT_LIVE_VIEW_CHOICE,
  detail,
  index: firstIndex,
  chapter: firstChapter,
  clock: pageClock,
}: TaskLiveClientProps) {
  const router = useRouter();
  const t = useTranslations();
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
            order: choice.twin_order,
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
      choice.twin_order,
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
    if (number !== undefined) session?.select(number, at === undefined);
  }, [session, number, at]);

  const checked = index?.header?.ended_at
    ? index.objects
        .flatMap((row) => (row.kind === "verification_outcome" ? [row.at] : []))
        .sort()
        .at(-1)
    : undefined;
  const [firstChecked] = useState(checked);
  // The header holds no result, verdict or reason: read the task again when they can change.
  const summary = index?.header?.summary;
  const moved =
    summary &&
    [
      summary.state_changed_at,
      summary.attempt,
      summary.review,
      summary.review_revision,
      checked,
    ].join();
  const read = [
    detail.state_changed_at,
    detail.attempt,
    detail.review,
    detail.review_revision,
    firstChecked,
  ].join();
  const readNow = useEffectEvent(() => {
    if (moved !== read)
      refreshPage(() => {
        router.refresh();
      });
  });
  useEffect(() => {
    if (moved) readNow();
  }, [moved]);

  const [view, setView] = useState<Omit<TaskLiveAddress, "chapterId">>(() => ({
    mode: choice.view,
    zoom: at === undefined ? zoomLevel(choice.zoom) : 2,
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

  const [order, setOrder] = useState<"newest" | "oldest">(choice.twin_order);
  const lastChoice = useRef(choice);
  type PendingChoice = {
    value: LiveViewChoice[keyof LiveViewChoice];
    state: "in-flight" | "confirmed" | "failed-wait" | "skip-once";
  };
  const pendingChoice = useRef<
    Partial<Record<keyof LiveViewChoice, PendingChoice>>
  >({});
  const saveSeq = useRef<Partial<Record<keyof LiveViewChoice, number>>>({});
  const inFlight = useRef<Partial<Record<keyof LiveViewChoice, number>>>({});
  const confirmedEcho = useRef<Partial<LiveViewChoice>>({});
  useEffect(() => {
    const previous = lastChoice.current;
    lastChoice.current = choice;
    const take = <K extends keyof LiveViewChoice>(key: K) => {
      const incoming = choice[key];
      if (confirmedEcho.current[key] === incoming)
        confirmedEcho.current[key] = undefined;
      const pending = pendingChoice.current[key];
      if (pending) {
        if (pending.state === "skip-once") {
          pendingChoice.current[key] = undefined;
          if (incoming === pending.value) return undefined;
          return incoming === previous[key] ? undefined : incoming;
        }
        if (pending.state === "confirmed") {
          pendingChoice.current[key] = undefined;
          return incoming === previous[key] ? undefined : incoming;
        }
        if (pending.state === "in-flight" && incoming === pending.value) {
          pendingChoice.current[key] = undefined;
        }
        return undefined;
      }
      return incoming === previous[key] ? undefined : incoming;
    };
    const nextMode = take("view");
    const nextZoom = take("zoom");
    const nextOrder = take("twin_order");
    if (nextMode !== undefined || nextZoom !== undefined) {
      setView((current) => ({
        ...current,
        ...(nextMode !== undefined && { mode: nextMode }),
        ...(nextZoom !== undefined && {
          zoom: at === undefined ? zoomLevel(nextZoom) : 2,
        }),
      }));
    }
    if (nextOrder !== undefined) setOrder(nextOrder);
  }, [choice, at]);
  useEffect(() => {
    session?.setOrder(order);
  }, [session, order]);
  const saveChoice = (patch: Partial<LiveViewChoice>) => {
    const entries = (
      Object.entries(patch) as [
        keyof LiveViewChoice,
        LiveViewChoice[keyof LiveViewChoice] | undefined,
      ][]
    ).filter(([, value]) => value !== undefined);
    const seqs: Partial<Record<keyof LiveViewChoice, number>> = {};
    for (const [key, value] of entries) {
      const next = (saveSeq.current[key] ?? 0) + 1;
      saveSeq.current[key] = next;
      seqs[key] = next;
      inFlight.current[key] = (inFlight.current[key] ?? 0) + 1;
      if (value !== undefined)
        pendingChoice.current[key] = { value, state: "in-flight" };
    }
    const settle = (ok: boolean) => {
      for (const [key, value] of entries) {
        const remaining = Math.max(0, (inFlight.current[key] ?? 1) - 1);
        inFlight.current[key] = remaining;
        const current = pendingChoice.current[key];
        const latest = saveSeq.current[key] === seqs[key];
        if (ok) {
          if (value !== undefined)
            Object.assign(confirmedEcho.current, { [key]: value });
          if (current?.state === "failed-wait" && value !== undefined) {
            pendingChoice.current[key] = { value, state: "skip-once" };
          } else if (latest && current?.state === "in-flight") {
            pendingChoice.current[key] = { ...current, state: "confirmed" };
          }
        } else if (latest) {
          const echo = confirmedEcho.current[key];
          if (remaining > 0 && current) {
            pendingChoice.current[key] = { ...current, state: "failed-wait" };
          } else if (echo !== undefined && echo !== lastChoice.current[key]) {
            pendingChoice.current[key] = { value: echo, state: "skip-once" };
          } else {
            pendingChoice.current[key] = undefined;
          }
        } else if (remaining === 0 && current?.state === "failed-wait") {
          pendingChoice.current[key] = undefined;
        }
      }
    };
    void saveLiveViewChoiceAction({
      namespace: scene.namespace,
      ...patch,
    })
      .then((result) => {
        settle(result.ok);
      })
      .catch(() => {
        settle(false);
      });
  };
  const [optimisticPin, setOptimisticPin] = useOptimistic(pin);
  const [, startPin] = useTransition();
  const pinFeedback = usePinUndoFeedback();
  const [pinErrorToaster] = useState(() => createToaster({ duration: 10_000 }));
  const canPin =
    (space.role === "owner" || space.role === "admin") &&
    !space.archived &&
    !space.held;
  const changePin = (next: boolean, intent?: "undo", restorePlace?: number) => {
    const place = next ? restorePlace : optimisticPin?.place;
    const key = `live-view:${detail.task_id}`;
    const spaceName = space.name ?? "";
    const pinnedText = t("web.spaces.liveViewPin.pinned", {
      key: detail.key,
      space: spaceName,
    });
    const unpinnedText = t("web.spaces.liveViewPin.unpinned", {
      key: detail.key,
      space: spaceName,
    });
    startPin(async () => {
      setOptimisticPin(
        next ? { pinned: true, place, pinnedBy: undefined } : { pinned: false },
      );
      const result = await networkResult(() =>
        taskPinAction({
          namespace: namespaceId,
          space: scene.spaceId,
          taskId: detail.task_id,
          pinned: next,
          place: next && intent === "undo" ? place : undefined,
          idempotencyKey: newIdempotencyKey(),
          moveKey:
            next && intent === "undo" && place !== undefined
              ? newIdempotencyKey()
              : undefined,
        }),
      );
      if (!result.ok) {
        pinErrorToaster(
          refusalText(t, result) ?? t("web.spaces.liveViewPin.updateFailed"),
        );
        return;
      }
      if (next) {
        pinFeedback?.pinned(key, pinnedText);
      } else {
        pinFeedback?.unpinned({
          key,
          message: unpinnedText,
          restoredMessage: pinnedText,
          restore: () => {
            changePin(true, "undo", place);
            return false;
          },
        });
      }
      router.refresh();
    });
  };
  const pinControls: RecordPinControls | undefined =
    optimisticPin && (canPin || optimisticPin.pinned)
      ? {
          objectName: detail.key,
          targets: [
            {
              id: scene.spaceId,
              label: space.name ?? "",
              pinned: optimisticPin.pinned,
              disabled: !canPin,
              pinnedBy: optimisticPin.pinned
                ? optimisticPin.pinnedBy
                : undefined,
            },
          ],
          onTargetChange: canPin
            ? (_id, next, intent) => {
                changePin(next, intent);
              }
            : undefined,
        }
      : undefined;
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
  const answerable = waits.filter((entry) => !isReview(entry));
  const own = answerable.filter(({ waits_on }) => waits_on?.id === reader);
  const [chosen, setChosen] = useState<string>();
  const [sheet, setSheet] = useState<string>();
  const selectedId =
    view.selection?.kind === "request" ? view.selection.id : undefined;
  // A screen narrowed to a phone keeps the request its panel had open.
  const openId = phone ? (sheet ?? selectedId) : selectedId;
  // The request a person has open stays that one, whatever happens to it.
  const [held, setHeld] = useState<(typeof waits)[number]>();
  if (held?.id !== openId) {
    const next = waits.find(({ id }) => id === openId);
    if (next || held) setHeld(next);
  }
  const current = held && waits.find(({ id }) => id === held.id);
  // An index being read again says nothing about what still waits.
  const closed = held && index && !current;
  // Read oldest first, the newest rows may be in the open chapter only. A
  // withdrawn request has an outcome nobody answered.
  const settled = closed
    ? [...index.objects, ...(body?.objects ?? [])].flatMap((row) =>
        row.kind === "outcome" &&
        row.record.id === held.id &&
        row.record.resolution
          ? [row.record]
          : [],
      )[0]
    : undefined;
  const settledBy = settled && decided(settled);
  const request =
    current ??
    held ??
    answerable.find(({ id }) => id === chosen) ??
    own[0] ??
    answerable[0];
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

  const links = useMemo(() => {
    const route = (name: "task" | "task_live" | "request", key: string) =>
      sceneRouteHref(webBase, scene, name, key);
    const task = route("task", detail.key) ?? "";
    return {
      route,
      task,
      live: route("task_live", detail.key) ?? "",
      request: (key: string) => {
        const target = URL.parse(task, webBase);
        target?.searchParams.set("request", key);
        return target?.href;
      },
      file: (name: string, version?: number) =>
        spaceFileHref(webBase, scene, name, version),
    };
  }, [webBase, scene, detail.key]);
  const chapterQuery = at === undefined ? "" : `?at=${at}`;

  const onLatest = number !== undefined && selected === number;
  const opened = onLatest && body?.chapters[0]?.number === number ? body : null;
  const chapterState =
    opened || number === undefined
      ? undefined
      : onLatest && snapshot?.chapterUnavailable
        ? "unavailable"
        : snapshot?.status === "offline"
          ? "offline"
          : "loading";
  const people = snapshot?.people;
  const live = useMemo(() => {
    return projectLiveScene({
      detail,
      index,
      open: {
        number,
        body: opened,
        state:
          chapterState === "offline"
            ? { retry: () => session?.retry() }
            : chapterState,
      },
      people: people ?? [],
      reader,
      clock,
      liveHref: links.live,
      taskHref: links.task,
      chapterHref: (chapter) => `${links.live}?at=${String(chapter)}`,
      childHref: (key) => links.route("task_live", key),
      knowledgeHref: routePath("knowledge", {
        namespace: scene.namespace,
        space: scene.spaceSlug,
      }),
      requestHref: (key) => links.route("request", key),
      download: (file, version) =>
        taskFileContentUrl(
          {
            webBase,
            namespace: scene.namespace,
            space: scene.spaceSlug,
            task: detail.task_id,
          },
          file,
          version,
        ).href,
      fileHref: links.file,
    });
  }, [
    webBase,
    scene,
    detail,
    index,
    number,
    opened,
    chapterState,
    session,
    people,
    reader,
    clock,
    links,
  ]);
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

  const position = own.findIndex(({ id }) => id === request?.id);
  const step = (by: number) => {
    const next = own[(position + own.length + by) % own.length]?.id;
    setChosen(next);
    if (phone) setSheet(next);
    else if (next)
      setView({ ...view, selection: { kind: "request", id: next } });
  };
  // A question asked without blocking waits on its reader just the same, and one
  // this reader just settled has left the waits but still owes them its receipt.
  const asking = request && {
    ...task,
    state: task.state === "working" ? ("waiting" as const) : task.state,
    waiting_requests: [
      ...task.waiting_requests.filter(({ id }) => id !== request.id),
      waitingItem(request),
    ],
  };
  const projected = projectTask(asking ?? task, {
    reader,
    space,
    writable: canAct,
    clock,
    checkpoints: [],
    result: task.result,
    files: [],
    waitingRequest: request,
    taskHref: links.task,
    requestHref: links.request,
    fileHref: links.file,
  });
  const close = () => {
    setSheet(undefined);
    setView({ ...view, selection: undefined });
  };
  const card = (variant: "dock" | "card") =>
    request && (
      <LiveRequest
        key={request.id}
        variant={variant}
        requestHref={links.request(request.key ?? "")}
        closed={
          closed
            ? {
                id: request.id,
                title: requestWording(request),
                asker: requester(request, { name: live.agent }).name,
                outcome:
                  settledBy &&
                  [
                    settledBy.mark,
                    settled.resolution?.by?.id === reader
                      ? "you"
                      : settledBy.by,
                    settledBy.answer,
                  ]
                    .filter(Boolean)
                    .join(" · "),
                close,
              }
            : undefined
        }
        {...scene}
        {...projected}
        canAct={canAct}
        webBase={webBase}
        taskId={detail.task_id}
        taskKey={detail.key}
        taskHref={links.task}
        device={phone ? "phone" : "desktop"}
        availability={offline ? "read-only" : "ready"}
        decisionOpen={sheet === request.id}
        onDecisionOpenChange={(next) => {
          setSheet(next ? request.id : undefined);
        }}
        navigate={(href) => {
          router.push(href);
        }}
        onRetry={() => session?.retry()}
        answerRecord={answerRecord}
        requestPager={
          position >= 0 && own.length > 1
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
    <>
      <TaskLiveView
        {...scene}
        webBase={webBase}
        taskId={detail.task_id}
        taskKey={detail.key}
        readerId={reader}
        scene={shown}
        address={address}
        phone={phone}
        pin={pinControls}
        shortcuts
        actors={Object.fromEntries(
          namedAgents(task, index, opened).map((name) => [
            name,
            { name, tint: 1 },
          ]),
        )}
        availability={
          at !== undefined &&
          (number === undefined ||
            (snapshot
              ? onLatest && snapshot.chapterUnavailable
              : !first.chapter))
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
          select: (id, show) => {
            setChosen(id);
            if (show) setSheet(id);
          },
          card: () => card("card"),
          dock: phone && request ? card("dock") : undefined,
        }}
        outlineOrder={order}
        onOutlineOrderChange={(next) => {
          setOrder(next);
          saveChoice({ twin_order: next });
        }}
        onViewChange={({ mode, zoom }) => {
          if (mode !== undefined && device === "desktop") {
            saveChoice({ view: mode });
          }
          if (zoom !== undefined) {
            saveChoice({ zoom: zoomName(zoom) });
          }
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
      <ToastRegion toaster={pinErrorToaster} maxVisible={1} />
    </>
  );
}
