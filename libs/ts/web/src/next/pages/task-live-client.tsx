"use client";

import { useTranslations } from "#translator";
import { formats } from "@lorebay/ui/format";
import { useRouter, useSearchParams } from "next/navigation";
import {
  useContext,
  useEffect,
  useEffectEvent,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";

import type { TaskDetail } from "../../api/tasks";
import {
  DEFAULT_LIVE_VIEW_CHOICE,
  type LiveViewChoice,
} from "../../api/view-choices";
import type { Outline } from "../../live/live-outline";
import { routePath } from "../../routes";
import type { RecordPinState } from "../../server/record-pin-read";
import { refreshPage } from "../../shell/navigation";
import { useWebSettings } from "../../shell/web-settings";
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
import { saveLiveViewChoiceAction } from "../actions/view-choice";
import { CurrentLiveView } from "../layouts/current-namespace";
import { spaceFileHref } from "./files-data";
import { useRecordPin } from "./use-record-pin";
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
import {
  listUnsentAnswers,
  matchesOwnAnswerResolution,
} from "../../views/spaces/tasks/task-page/unsent-drafts";
import { LiveRequest } from "./task-live-request";
import {
  canActInSpace,
  projectTask,
  requester,
  waitingHoldEntry,
  type TaskClock,
  type TaskSpaceAccess,
} from "./task-projection";
import { taskAgent } from "./tasks-data";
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
  const clockMs = useWebSettings().live.clockMs;
  const [now, setNow] = useState(clock.now);
  useEffect(() => {
    if (!running) return;
    const timer = setInterval(() => {
      setNow(Date.now());
    }, clockMs);
    return () => {
      clearInterval(timer);
    };
  }, [clockMs, running]);
  return useMemo(
    () => ({ ...clock, now: Math.max(now, clock.now) }),
    [clock, now],
  );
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
  pin?: RecordPinState;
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
  const t = useTranslations();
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
  const inFlight = useRef<Partial<Record<keyof LiveViewChoice, number>>>({});
  const syncChoice = useEffectEvent((next: LiveViewChoice) => {
    const previous = lastChoice.current;
    lastChoice.current = next;
    const take = <K extends keyof LiveViewChoice>(key: K) =>
      (inFlight.current[key] ?? 0) === 0 && next[key] !== previous[key]
        ? next[key]
        : undefined;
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
  });
  useEffect(() => {
    syncChoice(choice);
  }, [choice]);
  useEffect(() => {
    session?.setOrder(order);
  }, [session, order]);
  const saveChoice = (patch: Partial<LiveViewChoice>) => {
    const entries = (
      Object.entries(patch) as [
        keyof LiveViewChoice,
        LiveViewChoice[keyof LiveViewChoice] | undefined,
      ][]
    ).filter(
      (
        entry,
      ): entry is [
        keyof LiveViewChoice,
        LiveViewChoice[keyof LiveViewChoice],
      ] => entry[1] !== undefined,
    );
    for (const [key] of entries) {
      inFlight.current[key] = (inFlight.current[key] ?? 0) + 1;
    }
    const settle = (ok: boolean) => {
      for (const [key, value] of entries) {
        if (ok) lastChoice.current = { ...lastChoice.current, [key]: value };
        inFlight.current[key] = Math.max(0, (inFlight.current[key] ?? 1) - 1);
      }
    };
    void saveLiveViewChoiceAction({
      namespace: namespaceId,
      ...patch,
    })
      .then((result) => {
        settle(result.ok);
      })
      .catch(() => {
        settle(false);
      });
  };
  const recordPin = useRecordPin({
    namespaceId,
    spaceId: scene.spaceId,
    space: {
      name: space.name,
      role: space.role,
      archived: Boolean(space.archived),
      held: Boolean(space.held),
    },
    record: { id: detail.task_id, objectName: detail.key, kind: "live-view" },
    pin,
  });
  const pinControls = recordPin.controls;
  const clock = useMinuteClock(
    pageClock,
    !detail.ended_at && !index?.header?.ended_at,
  );
  const source = {
    webBase,
    namespace: namespaceId,
    space: scene.spaceId,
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
  const [answerDrafts, setAnswerDrafts] = useState<
    Readonly<Record<string, string>>
  >({});
  const [draftTitles, setDraftTitles] = useState<
    Readonly<Record<string, string>>
  >({});
  const [draftRequests, setDraftRequests] = useState<
    Readonly<Record<string, (typeof waits)[number]>>
  >({});
  const [sentAnswerIds, setSentAnswerIds] = useState<ReadonlySet<string>>(
    () => new Set(),
  );
  const ownAnswerableIds = canAct
    ? own
        .filter((entry) =>
          entry.decisions.some(
            ({ operation }) => operation === "answer_request",
          ),
        )
        .map(({ id }) => id)
    : [];
  const ownAnswerableSet = new Set(ownAnswerableIds);
  const settledById = new Map<
    string,
    Extract<
      NonNullable<typeof index>["objects"][number],
      { kind: "outcome" }
    >["record"]
  >();
  if (index) {
    for (const row of [...index.objects, ...(body?.objects ?? [])]) {
      if (
        row.kind === "outcome" &&
        row.record.resolution &&
        !settledById.has(row.record.id)
      ) {
        settledById.set(row.record.id, row.record);
      }
    }
  }
  const matchedOwnIds = new Set(
    Object.entries(answerDrafts)
      .filter(([id, text]) =>
        matchesOwnAnswerResolution(
          settledById.get(id)?.resolution,
          reader,
          text,
        ),
      )
      .map(([id]) => id),
  );
  const discardClosedDraft = (id: string) => {
    setAnswerDrafts((prior) =>
      id in prior
        ? Object.fromEntries(
            Object.entries(prior).filter(([entry]) => entry !== id),
          )
        : prior,
    );
    setDraftRequests((prior) =>
      id in prior
        ? Object.fromEntries(
            Object.entries(prior).filter(([entry]) => entry !== id),
          )
        : prior,
    );
    setDraftTitles((prior) =>
      id in prior
        ? Object.fromEntries(
            Object.entries(prior).filter(([entry]) => entry !== id),
          )
        : prior,
    );
  };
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
  const resolvedSentIds = new Set([...sentAnswerIds, ...matchedOwnIds]);
  if (matchedOwnIds.size > 0) {
    setAnswerDrafts((prior) =>
      Object.fromEntries(
        Object.entries(prior).filter(([id]) => !matchedOwnIds.has(id)),
      ),
    );
    setDraftRequests((prior) =>
      Object.fromEntries(
        Object.entries(prior).filter(([id]) => !matchedOwnIds.has(id)),
      ),
    );
    setDraftTitles((prior) =>
      Object.fromEntries(
        Object.entries(prior).filter(([id]) => !matchedOwnIds.has(id)),
      ),
    );
  }
  const closedUnsent = index
    ? listUnsentAnswers({
        drafts: answerDrafts,
        titles: draftTitles,
        activeIds: ownAnswerableSet,
        sentIds: resolvedSentIds,
      })
    : [];
  const fallbackClosedRequest =
    !held && closedUnsent[0] ? draftRequests[closedUnsent[0].id] : undefined;
  const activeHeld = held ?? fallbackClosedRequest;
  const current = activeHeld && waits.find(({ id }) => id === activeHeld.id);
  // An index being read again says nothing about what still waits.
  const closed = activeHeld && index && !current;
  const settled = activeHeld ? settledById.get(activeHeld.id) : undefined;
  const settledBy = settled && decided(settled, t);
  const request =
    current ??
    activeHeld ??
    answerable.find(({ id }) => id === chosen) ??
    own[0] ??
    answerable[0];
  const holds = own.flatMap(
    (entry) => waitingHoldEntry(t, task, entry, clock) ?? [],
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
      t,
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
    t,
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
        notice: { kind: "offline" as const },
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
    state:
      task.state === "working" && request.blocking
        ? ("waiting" as const)
        : task.state,
    waiting_requests: [
      ...task.waiting_requests.filter(({ id }) => id !== request.id),
      waitingItem(request),
    ],
  };
  const projected = projectTask(asking ?? task, {
    t,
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
    if (closed && request) discardClosedDraft(request.id);
    setSheet(undefined);
    setView({ ...view, selection: undefined });
  };
  const closedUnsentWords =
    closed && request
      ? closedUnsent.find(({ id }) => id === request.id)?.words
      : undefined;
  const extraUnsent = closedUnsent.filter(
    ({ id }) => !(closed && id === request?.id),
  );
  const card = (variant: "dock" | "card") =>
    request && (
      <LiveRequest
        key={request.id}
        variant={variant}
        requestHref={links.request(request.key ?? "")}
        extraUnsent={extraUnsent}
        closed={
          closed
            ? {
                id: request.id,
                title: requestWording(request, t),
                asker: requester(
                  t,
                  reader,
                  request,
                  {
                    name: live.agent,
                    bareName: taskAgent(task).name ?? undefined,
                  },
                  t("web.tasks.taskPage.formerMember"),
                ),
                outcome:
                  settledBy &&
                  formats(clock.locale, clock.timeZone).list(
                    [
                      settledBy.mark,
                      settled.resolution?.by?.id === reader
                        ? t("web.tasks.taskPage.you")
                        : settledBy.by
                          ? `\u2068${settledBy.by}\u2069`
                          : undefined,
                      settledBy.answer,
                    ].filter((part): part is string => Boolean(part)),
                    "dot",
                  ),
                unsentWords: closedUnsentWords,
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
        decisionOpen={
          sheet === request.id ||
          Boolean(fallbackClosedRequest && closedUnsentWords)
        }
        onDecisionOpenChange={(next) => {
          setSheet(next ? request.id : undefined);
        }}
        navigate={(href) => {
          router.push(href);
        }}
        onRetry={() => session?.retry()}
        answerRecord={answerRecord}
        openRequestIds={ownAnswerableIds}
        sentAnswerIds={resolvedSentIds}
        answerDrafts={answerDrafts}
        onAnswerDraftChange={(id, text, title) => {
          setAnswerDrafts((prior) =>
            prior[id] === text ? prior : { ...prior, [id]: text },
          );
          if (text.trim()) {
            const target = waits.find((entry) => entry.id === id);
            if (target) {
              setDraftRequests((prior) =>
                prior[id] === target ? prior : { ...prior, [id]: target },
              );
              const label = title ?? requestWording(target, t);
              setDraftTitles((prior) =>
                prior[id] === label ? prior : { ...prior, [id]: label },
              );
            }
          }
        }}
        onAnswerSent={(id) => {
          setSentAnswerIds((prior) => new Set(prior).add(id));
        }}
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
        address={
          !phone && !view.selection && fallbackClosedRequest
            ? {
                ...address,
                selection: { kind: "request", id: fallbackClosedRequest.id },
              }
            : address
        }
        phone={phone}
        pin={pinControls}
        shortcuts
        actors={namedAgents(t, reader, task, index, opened)}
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
            const departing =
              view.selection?.kind === "request"
                ? view.selection.id
                : fallbackClosedRequest?.id;
            if (
              departing &&
              departing !== id &&
              !ownAnswerableSet.has(departing) &&
              answerDrafts[departing]?.trim()
            )
              discardClosedDraft(departing);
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
          const departing =
            view.selection?.kind === "request"
              ? view.selection.id
              : fallbackClosedRequest?.id;
          const nextId =
            next.selection?.kind === "request" ? next.selection.id : undefined;
          if (
            departing &&
            departing !== nextId &&
            !ownAnswerableSet.has(departing) &&
            answerDrafts[departing]?.trim()
          )
            discardClosedDraft(departing);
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
      {recordPin.toaster}
    </>
  );
}
