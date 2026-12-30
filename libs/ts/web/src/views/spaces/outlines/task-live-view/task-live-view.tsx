"use client";

import { useTranslations } from "#translator";
import { useFormats } from "@lorebay/ui/format";
import { FrameWebBase } from "../../../../shell/app-frame";
import {
  viewStateKey,
  allowedRouteHref,
  followRouteLink,
  sceneRouteHref,
  sceneScopeKey,
} from "../../../../shell/route-navigation";
import { isReleased } from "../../../../capabilities";
import {
  projectTaskFile,
  type FileRecord,
} from "../../tasks/task-page/files-model";
import { useQuestionAcceptance } from "../../tasks/task-page/use-task";
import {
  canDecideKnowledge,
  canDecideResult,
  knowledgeBindingKey,
  matchedKnowledgeProposal,
} from "../../requests/step-up/model";
import { matchedQuestion, taskResultFor } from "../../tasks/task-page/model";

import { Button } from "@lorebay/ui/button";
import { PhoneSheetAction } from "@lorebay/ui/phone-sheet";
import { CapabilityLine } from "@lorebay/ui/capability-line";
import { DialogClose } from "@lorebay/ui/dialog";
import { FullScreenView } from "@lorebay/ui/full-screen-view";
import {
  LiveHeader,
  LoadingLiveStage,
  TaskRoadCanvas,
  type Chapter,
} from "@lorebay/ui/goal-live-road";
import { Icon } from "@lorebay/ui/icon";
import { IconButton } from "@lorebay/ui/icon-button";
import { Link } from "@lorebay/ui/link";
import { Notice } from "@lorebay/ui/notice";
import { readerPin } from "@lorebay/ui/pin-button";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { ChevronRight, X } from "lucide-react";
import {
  useCallback,
  useLayoutEffect,
  useMemo,
  useRef,
  useContext,
  useState,
  type ReactNode,
} from "react";
import { OverlayPresence } from "../../../../shell/overlay-presence";
import { AddressStateView } from "../../../../shell/not-found/address-state-view";
import { OfflineNotice } from "../../../../shell/state-view";
import { FrameOfflineNotice } from "../../../../shell/frame-offline-notice";
import { Pips } from "../../tasks/task-page/frame";
import { ChapterBody } from "./chapter-body";
import {
  checkpointTally,
  childStatusLabel,
  isolateText,
  isStopped,
  type TaskLiveChild,
  type TaskLiveScene,
  type TaskLiveSelection,
  type TaskLiveViewProps,
  suggestionWithdrawal,
  taskQuestionBinding,
} from "./model";
import { PageLink, useLiveLinkCopy } from "./panel-frame";
import { TaskDetail } from "./task-detail";
import { PersonLine } from "../goal-live-view/request-panel";
import { TaskNow, TaskShelf } from "./task-now";
import { TaskOutline } from "./task-outline";
import { TaskRequestBar } from "./task-request-bar";
import { TaskPanel } from "./task-panel";
import css from "./task-live-view.module.css";

type HeldPresentation = Pick<TaskLiveViewProps, "scene">;
type Announcement =
  | { key: string; kind: "text"; text: string }
  | { key: string; kind: "answer"; actor: string; title: string }
  | (Pick<TaskLiveChild, "status" | "quietWords"> & {
      key: string;
      kind: "child";
      title: string;
    })
  | { key: string; kind: "notes"; chapter: string; count: number };
type LiveTourSelection = {
  chapterId: string;
  target: string;
  pendingFrom?: { key: string; live: boolean };
};

function selectionKey(selection?: TaskLiveSelection) {
  if (!selection) return "";
  const revision =
    selection.kind === "file"
      ? selection.version
      : "revision" in selection
        ? selection.revision
        : undefined;
  const id = "id" in selection ? selection.id : "";
  return `${selection.kind}:${String(revision ?? "")}:${id}`;
}

function heldPresentation({ scene }: HeldPresentation) {
  return { scene };
}

type Arrival = Announcement & {
  /** The chapter a heading or record belongs to. */
  in?: { chapter: string; heading?: boolean };
};

function arrivalItems(scene: TaskLiveScene): Arrival[] {
  const linkedFiles = new Set<string>();
  const chapters: Arrival[] = scene.chapters.flatMap((chapter) => {
    const notes = new Map<string, number>();
    return [
      {
        key: `chapter:${chapter.id}`,
        kind: "text" as const,
        text: chapter.title,
        in: { chapter: chapter.id, heading: true },
      },
      ...chapter.records.map(
        ({ id, revision, title, kind, actor, fileId }): Arrival => {
          if (fileId) linkedFiles.add(fileId);
          return kind === "answer"
            ? {
                key: `record:${id}:${String(revision)}:${kind}`,
                kind: "answer",
                actor,
                title,
                in: { chapter: chapter.id },
              }
            : {
                key: `record:${id}:${String(revision)}:${kind}`,
                kind: "text",
                text: title,
                in: { chapter: chapter.id },
              };
        },
      ),
      ...chapter.notes.map((note): Arrival => {
        const occurrence = (notes.get(note) ?? 0) + 1;
        notes.set(note, occurrence);
        return {
          key: `note:${chapter.id}:${note}:${String(occurrence)}`,
          kind: "notes",
          chapter: chapter.title,
          count: 1,
          in: { chapter: chapter.id },
        };
      }),
    ];
  });
  return [
    ...chapters,
    ...scene.files
      .filter(
        (file) =>
          !linkedFiles.has(file.id) && !linkedFiles.has(file.filename ?? ""),
      )
      .map((file): Arrival => ({
        key: `file:${file.id}:${String(file.versions.at(-1)?.version ?? "")}`,
        kind: "text",
        text: file.title,
      })),
    ...scene.requests.map(({ id, title }): Arrival => ({
      key: `request:${id}`,
      kind: "text",
      text: title,
    })),
    ...scene.children.map(({ id, title, status, quietWords }): Arrival => ({
      key: `child:${id}:${status}`,
      kind: "child",
      title,
      status,
      quietWords,
    })),
  ];
}

function ArrivalLog({
  scene,
  paused,
  readerId,
}: {
  scene: TaskLiveScene;
  paused: boolean;
  readerId?: string;
}) {
  const t = useTranslations();
  const [log, setLog] = useState(() => ({
    scene,
    latest: Number(scene.chapters.at(-1)?.id ?? 0),
    seen: new Set(arrivalItems(scene).map(({ key }) => key)),
    items: [] as Announcement[],
    alertTitle: "",
  }));
  if (!paused && log.scene !== scene) {
    const seen = new Set(log.seen);
    const next: Announcement[] = [];
    const notes = new Map<
      string,
      { key: string; chapter: string; count: number }
    >();
    for (const item of arrivalItems(scene)) {
      if (seen.has(item.key)) continue;
      seen.add(item.key);
      // Older chapters read late are history, not news.
      const chapter = Number(item.in?.chapter);
      if (item.in?.heading ? chapter <= log.latest : chapter < log.latest)
        continue;
      if (item.kind === "notes" && item.in) {
        const group = notes.get(item.in.chapter);
        if (group) group.count += 1;
        else
          notes.set(item.in.chapter, {
            key: item.key,
            chapter: item.chapter,
            count: 1,
          });
      } else if (item.kind === "text") {
        next.push({ key: item.key, kind: "text", text: item.text });
      } else if (item.kind === "answer") {
        next.push({
          key: item.key,
          kind: "answer",
          actor: item.actor,
          title: item.title,
        });
      } else if (item.kind === "child") {
        next.push(item);
      }
    }
    for (const group of notes.values()) {
      next.push({ kind: "notes", ...group });
    }
    const asked = scene.requests.find(
      ({ id, answererId }) =>
        answererId === readerId &&
        next.some(({ key }) => key === `request:${id}`),
    );
    setLog({
      scene,
      latest: Math.max(log.latest, Number(scene.chapters.at(-1)?.id ?? 0)),
      seen,
      items: [...log.items, ...next].slice(-8),
      alertTitle: asked && readerId ? asked.title : log.alertTitle,
    });
  }
  return (
    <>
      <VisuallyHidden
        render={<div />}
        role="log"
        aria-label={t("web.outlines.live.updatesLabel")}
        aria-relevant="additions"
      >
        {log.items.map((item) => {
          const text =
            item.kind === "text"
              ? item.text
              : item.kind === "answer"
                ? t("web.outlines.live.arrivalAnswer", {
                    actor: isolateText(item.actor),
                    title: isolateText(item.title),
                  })
                : item.kind === "child"
                  ? t("web.outlines.live.arrivalChild", {
                      title: isolateText(item.title),
                      status: childStatusLabel(t, item),
                    })
                  : t("web.outlines.live.arrivalNotes", {
                      count: item.count,
                      chapter: isolateText(item.chapter),
                    });
          return <div key={item.key}>{text}</div>;
        })}
      </VisuallyHidden>
      <VisuallyHidden render={<div />} role="alert">
        {paused || !log.alertTitle
          ? ""
          : t("web.outlines.live.waitingAlert", {
              title: isolateText(log.alertTitle),
            })}
      </VisuallyHidden>
    </>
  );
}

export type {
  TaskLiveAddress,
  TaskLiveScene,
  TaskLiveViewProps,
} from "./model";

function SummaryAction({
  children,
  onClick,
}: {
  children: ReactNode;
  onClick: () => void;
}) {
  return (
    <Link
      className={css.summaryAction}
      render={<button type="button" />}
      variant="inline"
      onClick={onClick}
    >
      {children} <Icon icon={ChevronRight} />
    </Link>
  );
}

function SoFar({
  scene,
  questions,
  open,
}: {
  scene: TaskLiveScene;
  questions: number;
  open: (target: TaskLiveSelection) => void;
}) {
  const t = useTranslations();
  const format = useFormats();
  const ran = isStopped(scene);
  if (ran && !scene.tested.length && !questions && !scene.proposal) return null;
  return (
    <div
      className={css.soFar}
      aria-label={t(
        ran ? "web.outlines.live.whatRunChecked" : "web.outlines.live.soFar",
      )}
    >
      {!ran && <strong>{t("web.outlines.live.soFar")}</strong>}
      {scene.tested.length > 0 ? (
        <SummaryAction
          onClick={() => {
            open({ kind: "result" });
          }}
        >
          <span className={css.tested}>
            <span>{t("web.outlines.result.tested")}</span>
            <Pips items={scene.tested} />
            <span>
              {t("web.outlines.live.checkedCount", {
                passed: format.number(
                  scene.tested.filter(({ state }) => state === "passed").length,
                ),
                total: format.number(scene.tested.length),
              })}
            </span>
          </span>
        </SummaryAction>
      ) : (
        !ran && <span>{t("web.outlines.live.noItemsChecked")}</span>
      )}
      {questions > 0 && (
        <SummaryAction
          onClick={() => {
            open({ kind: "outstanding" });
          }}
        >
          {t(
            scene.requests.every(({ options }) => options.length > 0)
              ? "web.outlines.live.questionsWaiting"
              : "web.outlines.live.requestsWaiting",
            { count: questions },
          )}
        </SummaryAction>
      )}
      {scene.proposal && (
        <SummaryAction
          onClick={() => {
            open({ kind: "proposal" });
          }}
        >
          {t("web.outlines.live.proposals", { count: 1 })}
        </SummaryAction>
      )}
    </div>
  );
}

function CatchUp({
  chapters,
  count,
  markSeen,
  visit,
  acceptedChapterId,
  chapterElement,
  finish,
  heldChapter,
}: {
  chapters: TaskLiveScene["chapters"];
  count: number;
  markSeen: (throughChapterId?: string) => void;
  visit: (chapterId: string) => void;
  acceptedChapterId?: string;
  chapterElement: (chapterId: string) => Element | null | undefined;
  finish: (chapterId: string) => void;
  heldChapter?: { id: string; body: ReactNode };
}) {
  const t = useTranslations();
  const format = useFormats();
  const [tour, setTour] = useState<{
    chapters: { id: string; title: string }[];
    index: number;
  }>();
  const next = useRef<HTMLButtonElement>(null);
  const heldBody = useRef<HTMLDivElement>(null);
  const presentedId = useRef<string | undefined>(undefined);
  const current = tour?.chapters[tour.index];
  const currentId = current?.id;
  const hasNext = tour && tour.index + 1 < tour.chapters.length;
  const presented = currentId !== undefined && acceptedChapterId === currentId;
  const showingHeld = presented && heldChapter?.id === currentId;
  useLayoutEffect(() => {
    if (presented) {
      presentedId.current = currentId;
      const target = showingHeld ? heldBody.current : chapterElement(currentId);
      target?.scrollIntoView({ block: "nearest" });
    } else if (currentId !== undefined && presentedId.current === currentId) {
      presentedId.current = undefined;
      setTour(undefined);
    }
  }, [chapterElement, currentId, presented, showingHeld]);
  function step(items: { id: string; title: string }[], index: number) {
    const chapter = items[index];
    if (!chapter) return;
    presentedId.current = undefined;
    setTour({ chapters: items, index });
    visit(chapter.id);
    if (index === 0)
      requestAnimationFrame(() => next.current?.focus({ preventScroll: true }));
  }
  return (
    <>
      <div
        className={css.catchUp}
        data-stepping={Boolean(current) || undefined}
      >
        <div>
          <strong>{t("web.outlines.live.sinceYouLooked")}</strong>{" "}
          <span>{t("web.outlines.live.newCount", { count })}</span>
        </div>
        <div className={css.catchUpActions}>
          {tour && current ? (
            <>
              <Button
                size="page-action"
                density="compact"
                disabled={!presented || tour.index === 0}
                focusableWhenDisabled={tour.index > 0}
                onClick={() => {
                  if (!presented) return;
                  step(tour.chapters, tour.index - 1);
                }}
              >
                {t("web.outlines.live.previous")}
              </Button>
              <span role="status">
                {t("web.outlines.live.stepProgress", {
                  current: format.number(tour.index + 1),
                  total: format.number(tour.chapters.length),
                })}
              </span>
              <Button
                size="page-action"
                density="compact"
                ref={next}
                disabled={!presented}
                focusableWhenDisabled
                onClick={() => {
                  if (!presented) return;
                  if (hasNext) step(tour.chapters, tour.index + 1);
                  else {
                    setTour(undefined);
                    finish(current.id);
                  }
                }}
              >
                {t(
                  hasNext ? "web.outlines.live.next" : "web.outlines.live.done",
                )}
              </Button>
            </>
          ) : (
            <>
              <Button
                size="page-action"
                density="compact"
                onClick={() => {
                  // Loaded chapters can have gaps, so count back by number.
                  const seenThrough = Number(chapters.at(-1)?.id) - count;
                  const recent = chapters
                    .filter(({ id }) => Number(id) > seenThrough)
                    .map(({ id, title }) => ({ id, title }));
                  step(recent, 0);
                }}
              >
                {t("web.outlines.live.stepThrough")}
              </Button>
              <Button
                size="page-action"
                density="compact"
                variant="ghost"
                onClick={() => {
                  markSeen(chapters.at(-1)?.id);
                }}
              >
                {t("web.outlines.live.markAllSeen")}
              </Button>
            </>
          )}
        </div>
        {current && <p dir="auto">{current.title}</p>}
      </div>
      {showingHeld && <div ref={heldBody}>{heldChapter.body}</div>}
    </>
  );
}

export function TaskLiveView(props: TaskLiveViewProps) {
  const frameBase = useContext(FrameWebBase);
  const questionActions = useQuestionAcceptance(props.readerId);
  const base = props.webBase ?? frameBase;
  const { scene, spaceId, taskId, taskKey, navigation, availability } = props;
  const liveHref = sceneRouteHref(base, props, "task_live", taskKey);
  const taskHref = sceneRouteHref(base, props, "task", taskKey);
  const back = sceneRouteHref(base, props, "tasks") ? props.onBack : undefined;
  if (
    !liveHref ||
    !taskId ||
    scene.id !== taskId ||
    scene.key !== taskKey ||
    scene.spaceId !== spaceId
  )
    return (
      <AddressStateView state="no-access" phone={props.phone} onBack={back} />
    );
  const writable =
    !!navigation.permissions?.has("write_content") &&
    !availability &&
    !scene.notice &&
    (props.address.version === undefined ||
      props.address.version === scene.version);
  const result = taskResultFor(props.result, spaceId, taskId, scene.version);
  const reviewRequestId = scene.review?.requestId;
  const verdictAllowed = (
    operation: "accept_task" | "return_task" | "decline_task",
  ) =>
    !!result &&
    writable &&
    !scene.verdict &&
    !!reviewRequestId &&
    !!scene.version &&
    canDecideResult(
      props.resultAuthority,
      reviewRequestId,
      taskId,
      scene.version,
      operation,
      false,
    );
  const canReview = verdictAllowed("accept_task");
  const links = (href?: string) =>
    allowedRouteHref(base, navigation, href, undefined, { spaceId });
  const requests = scene.requests.filter(
    (question) => question.spaceId === spaceId && question.taskId === taskId,
  );
  const candidate = scene.proposal;
  const knowledge = candidate?.knowledge;
  const reviewedProposal = knowledge && matchedKnowledgeProposal(knowledge);
  const knowledgeHref = (href?: string | null) =>
    allowedRouteHref(
      base,
      navigation,
      href ?? undefined,
      ["knowledge", "knowledge_link"],
      {
        spaceId,
      },
    );
  const proposalHref =
    knowledgeHref(candidate?.targetHref) ??
    knowledgeHref(reviewedProposal?.entry.short_link);
  const proposal =
    candidate?.spaceId === spaceId &&
    candidate.taskId === taskId &&
    proposalHref &&
    (!knowledge ||
      (knowledge.binding.spaceId === spaceId &&
        reviewedProposal?.id === candidate.id))
      ? {
          ...candidate,
          handoffHref: allowedRouteHref(
            base,
            navigation,
            candidate.handoffHref,
            ["request", "request_link", "step_up_link"],
            { spaceId },
          ),
        }
      : undefined;
  const proposalOutcome =
    proposal?.knowledge &&
    props.proposalOutcome &&
    knowledgeBindingKey(proposal.knowledge.binding) ===
      knowledgeBindingKey(props.proposalOutcome.binding)
      ? props.proposalOutcome
      : undefined;
  const canDecideProposal =
    writable &&
    !!proposal?.knowledge &&
    !proposalOutcome &&
    props.canDecideProposal;
  const subjectFor = (id: string) => {
    const question = requests.find((record) => record.id === id);
    return question && taskQuestionBinding(props.namespace, question);
  };
  const canAnswer = (id: string) =>
    writable &&
    (!!props.requestCard || (!!taskHref && !!subjectFor(id))) &&
    props.canAnswer(id);
  const answers = Object.fromEntries(
    requests.flatMap(({ id }) => {
      const answer = props.answers[id];
      return answer &&
        (answer.status !== "held" || !!answer.optionId) &&
        matchedQuestion(subjectFor(id), answer.subject, answer.optionId)
        ? [[id, answer] as const]
        : [];
    }),
  );
  const currentAnchors = new Map<string, number>();
  for (const { records } of scene.chapters) {
    for (const { id, revision } of records)
      currentAnchors.set(
        id,
        Math.max(currentAnchors.get(id) ?? revision, revision),
      );
  }
  const suggestion =
    props.suggestion?.taskId === taskId &&
    props.suggestion.spaceId === spaceId &&
    props.suggestion.readerId === props.readerId
      ? props.suggestion
      : undefined;
  const scope = { ...props, webBase: base };
  const currentFiles = new Map(
    scene.files
      .filter(
        (file) => file.id && file.spaceId === spaceId && file.taskId === taskId,
      )
      .map((file) => [file.id, file]),
  );
  const currentChapters = new Map(
    scene.chapters.map((chapter) => [chapter.id, chapter]),
  );
  const currentChildren = new Map(
    scene.children
      .filter((child) => child.id && child.key && child.spaceId === spaceId)
      .map((child) => [child.id, child]),
  );
  const noticeHref = links(scene.notice?.destination?.href);
  const projectScene = (source: TaskLiveScene): TaskLiveScene => ({
    ...source,
    liveHref: liveHref + (props.linkQuery ?? ""),
    href: scene.href ? (taskHref ?? "") : "",
    goalHref:
      allowedRouteHref(base, navigation, scene.goalHref, "goal", { spaceId }) ??
      "",
    canReview,
    canReturn: verdictAllowed("return_task"),
    canDecline: verdictAllowed("decline_task"),
    canReturnOrDecline:
      verdictAllowed("return_task") || verdictAllowed("decline_task"),
    canSuggest:
      writable &&
      scene.canSuggest &&
      isReleased("suggestions", navigation.released),
    requests: requests.filter(({ id }) =>
      source.requests.some((question) => question.id === id),
    ),
    proposal: source.proposal?.id === proposal?.id ? proposal : undefined,
    chapters: source.chapters.flatMap((chapter) => {
      const current = currentChapters.get(chapter.id);
      if (!current) return [];
      const recordIds = new Set(current.records.map(({ id }) => id));
      return [
        {
          ...chapter,
          href: allowedRouteHref(base, navigation, current.href, "task_live", {
            spaceId,
            params: {
              namespace: props.namespace,
              space: props.spaceSlug,
              key: taskKey,
            },
          }),
          records: chapter.records.filter(
            ({ id, fileId }) =>
              recordIds.has(id) && (!fileId || currentFiles.has(fileId)),
          ),
        },
      ];
    }),
    files: source.files.flatMap((file) => {
      const current = currentFiles.get(file.id);
      if (!current) return [];
      const currentVersion =
        current.version === file.version
          ? current
          : current.versions.find(({ version }) => version === file.version)
              ?.record;
      if (!currentVersion) return [];
      const projectFile = (stored: FileRecord, readable: FileRecord) => {
        if (
          readable.id !== stored.id ||
          readable.spaceId !== spaceId ||
          readable.taskId !== taskId
        )
          return;
        return projectTaskFile(
          {
            ...stored,
            url: readable.url,
            newerCopy: readable.newerCopy,
            asset: readable.asset,
            download:
              readable.download && "url" in readable.download
                ? readable.download
                : readable.download &&
                    stored.download &&
                    "text" in stored.download
                  ? stored.download
                  : undefined,
          },
          scope,
        );
      };
      const projected = projectFile(file, currentVersion);
      if (!projected) return [];
      return [
        {
          ...file,
          ...projected,
          versions: file.versions.flatMap((saved) => {
            const latest = current.versions.find(
              ({ version }) => version === saved.version,
            );
            if (!latest || !currentChapters.has(latest.chapter)) return [];
            const record =
              saved.record?.id === file.id && latest.record?.id === file.id
                ? projectFile(saved.record, latest.record)
                : undefined;
            return [{ ...saved, chapter: latest.chapter, record }];
          }),
        },
      ];
    }),
    children: source.children.flatMap((child) => {
      const current = currentChildren.get(child.id);
      if (!current || child.spaceId !== spaceId || child.key !== current.key)
        return [];
      return [
        {
          ...child,
          href: allowedRouteHref(
            base,
            navigation,
            current.href,
            ["task_live", "task"],
            {
              spaceId,
              params: {
                namespace: props.namespace,
                space: props.spaceSlug,
                key: child.key,
              },
            },
          ),
        },
      ];
    }),
    notice: scene.notice && {
      ...scene.notice,
      destination:
        noticeHref && scene.notice.destination
          ? { ...scene.notice.destination, href: noticeHref }
          : undefined,
    },
  });
  return (
    <FrameWebBase.Provider value={base}>
      <ScopedTaskLive
        key={viewStateKey(sceneScopeKey(props, taskId), props.readerId)}
        {...props}
        webBase={base}
        scene={projectScene(scene)}
        rawScene={scene}
        projectScene={projectScene}
        onBack={back}
        pin={
          isReleased("pins", navigation.released)
            ? readerPin(props.pin, writable)
            : undefined
        }
        answers={answers}
        suggestion={suggestion}
        proposalOutcome={proposalOutcome}
        canAnswer={canAnswer}
        onAnswer={(subject, text, optionId) => {
          const id = subject.requestId;
          if (
            !canAnswer(id) ||
            answers[id] ||
            !text.trim() ||
            !matchedQuestion(subjectFor(id), subject, optionId)
          )
            return;
          questionActions.answer(subject, () => {
            props.onAnswer(subject, text, optionId);
          });
        }}
        onUndo={(pick) => {
          const id = pick.subject.requestId;
          if (
            canAnswer(id) &&
            answers[id]?.status === "held" &&
            answers[id].optionId === pick.optionId &&
            matchedQuestion(subjectFor(id), pick.subject, pick.optionId)
          )
            questionActions.undo(pick.subject, () => {
              props.onUndo(pick);
            });
        }}
        canDecideProposal={canDecideProposal}
        onProposal={(decision) => {
          if (
            canDecideProposal &&
            knowledge &&
            knowledgeBindingKey(knowledge.binding) ===
              knowledgeBindingKey(decision.binding) &&
            canDecideKnowledge(knowledge, decision.operation, false)
          )
            props.onProposal(decision);
        }}
        onVerdict={(version, outcome, reason, details) => {
          const operation = {
            accepted: "accept_task",
            returned: "return_task",
            declined: "decline_task",
          } as const;
          if (
            reviewRequestId &&
            version === scene.version &&
            verdictAllowed(operation[outcome])
          )
            props.onVerdict(version, outcome, reason, details, {
              requestId: reviewRequestId,
              taskId,
            });
        }}
        onSuggest={(id, revision, text) => {
          if (
            writable &&
            scene.canSuggest &&
            !scene.terminal &&
            isReleased("suggestions", navigation.released) &&
            currentAnchors.get(id) === revision
          )
            props.onSuggest(id, revision, text);
        }}
        onWithdraw={(candidate) => {
          const current =
            writable &&
            isReleased("suggestions", navigation.released) &&
            suggestion &&
            suggestionWithdrawal(suggestion, props.readerId);
          if (
            current &&
            candidate.id === current.id &&
            candidate.spaceId === current.spaceId &&
            candidate.taskId === current.taskId &&
            candidate.readerId === current.readerId &&
            candidate.authorId === current.authorId &&
            candidate.anchor.id === current.anchor.id &&
            candidate.anchor.revision === current.anchor.revision &&
            currentAnchors.get(current.anchor.id) === current.anchor.revision
          )
            props.onWithdraw(current);
        }}
        onNavigate={(target) => {
          const href = allowedRouteHref(base, navigation, target, undefined, {
            spaceId,
          });
          if (href) (navigation.onNavigate ?? props.onNavigate)(href);
        }}
      />
    </FrameWebBase.Provider>
  );
}

function ScopedTaskLive(
  props: TaskLiveViewProps & {
    rawScene: TaskLiveScene;
    projectScene: (scene: TaskLiveScene) => TaskLiveScene;
  },
) {
  const t = useTranslations();
  const {
    scene,
    address,
    phone,
    navigation,
    availability,
    actors,
    onAddressChange,
    projectScene,
  } = props;
  const copy = useLiveLinkCopy(scene.liveHref, props.onCopyLink);
  const [snapshot, setSnapshot] = useState<HeldPresentation | undefined>(() =>
    props.initiallyPaused
      ? heldPresentation({ ...props, scene: props.rawScene })
      : undefined,
  );
  const write = navigation.permissions?.has("write_content");
  const [authority, setAuthority] = useState({
    write,
    version: address.version,
    availability,
  });
  const inScope =
    authority.write === write &&
    authority.version === address.version &&
    authority.availability === availability;
  if (!inScope) {
    setAuthority({ write, version: address.version, availability });
    setSnapshot(undefined);
  }
  const paused = props.pause?.paused ?? Boolean(snapshot && inScope);
  const seen = isReleased("seen_state", navigation.released);
  const [earlier, setEarlier] = useState(false);
  const [outlineOrder, setOutlineOrder] = useState<"newest" | "oldest">(
    "newest",
  );
  const [resumedCheckpoints, setResumedCheckpoints] = useState(
    props.initiallyResumedCheckpoints ?? 0,
  );
  const origin = useRef<HTMLElement>(null);
  const page = useRef<HTMLDivElement>(null);
  const outlined = phone || address.mode === "outline";
  const [visitedCanvas, setVisitedCanvas] = useState(!outlined);
  const [liveTourSelection, setLiveTourSelection] =
    useState<LiveTourSelection>();
  if (!outlined && !visitedCanvas) setVisitedCanvas(true);
  const loading = availability === "loading";
  const offline = availability === "offline";
  const resumed = props.pause?.arrivals ?? resumedCheckpoints;
  const showResumeReceipt =
    (seen || !!props.pause) && resumed > 0 && !paused && !offline && !loading;
  const displayed = useMemo(
    () => (snapshot && paused ? projectScene(snapshot.scene) : scene),
    [paused, snapshot, projectScene, scene],
  );
  // Each record brings its own agent's tool; the name picks only the tile.
  const actor = (name: string, harness?: string) => ({
    ...(actors[name] ?? { name }),
    harness,
  });
  const chapters = useMemo<readonly Chapter[]>(
    () =>
      displayed.chapters.map((chapter, index) => ({
        id: chapter.id,
        name: chapter.title,
        dates: chapter.time,
        href: chapter.href,
        things: [],
        notes: chapter.notes.length,
        tasksDone: 0,
        hasFailure: chapter.failed,
        live:
          !isStopped(displayed) &&
          displayed.status !== "Quiet" &&
          index === displayed.chapters.length - 1,
      })),
    [displayed],
  );
  const byId = useMemo(
    () => new Map(displayed.chapters.map((chapter) => [chapter.id, chapter])),
    [displayed.chapters],
  );
  const latest = displayed.chapters.at(-1);
  const latestId = latest?.id;
  const outlineChapter = useCallback(
    (chapterId: string) => {
      const outline = page.current?.querySelector("[data-live-outline]");
      return chapterId === latestId
        ? outline?.querySelector("[data-story-now]")?.parentElement
        : outline?.querySelector(
            `[data-outline-chapter="${CSS.escape(chapterId)}"]`,
          );
    },
    [latestId],
  );
  const arrivals = seen ? (displayed.newCheckpoints ?? 0) : 0;
  const catchUpScene = phone ? scene : displayed;
  const catchUpCount = seen ? (catchUpScene.newCheckpoints ?? 0) : 0;
  const heldTourChapter =
    phone && snapshot && address.chapterId && !byId.has(address.chapterId)
      ? scene.chapters.find(({ id }) => id === address.chapterId)
      : undefined;
  const selectedKey = selectionKey(address.selection);
  const tourSelection =
    heldTourChapter?.id === liveTourSelection?.chapterId
      ? liveTourSelection
      : undefined;
  const acceptedTarget = selectedKey === tourSelection?.target;
  const pendingAddress = selectedKey === tourSelection?.pendingFrom?.key;
  const livePanel =
    acceptedTarget || (pendingAddress && tourSelection.pendingFrom?.live);
  if (liveTourSelection) {
    if (acceptedTarget && liveTourSelection.pendingFrom) {
      setLiveTourSelection({ ...liveTourSelection, pendingFrom: undefined });
    } else if (!acceptedTarget && !pendingAddress) {
      setLiveTourSelection(undefined);
    }
  }
  const content = {
    ...displayed,
    canSuggest: scene.canSuggest && !isStopped(scene),
    proposal: props.proposalOutcome ? undefined : displayed.proposal,
  };
  const heldRequests =
    snapshot && new Set(displayed.requests.map(({ id }) => id));
  const railScene = heldRequests
    ? {
        ...scene,
        requests: scene.requests.filter(({ id }) => heldRequests.has(id)),
        review: displayed.review ? scene.review : undefined,
      }
    : scene;
  const questions = displayed.requests.filter(
    ({ id }) => props.answers[id]?.status !== "recorded",
  ).length;

  function canOpen(selection: TaskLiveSelection, fromLiveTour = false) {
    const source = fromLiveTour ? scene : content;
    switch (selection.kind) {
      case "file":
        return source.files.some(
          (file) =>
            file.id === selection.id &&
            (selection.version === undefined ||
              file.version === selection.version ||
              (file.version === undefined &&
                file.kind === "link" &&
                file.url) ||
              file.versions.some(
                ({ version }) => version === selection.version,
              )),
        );
      case "chapter":
      case "notes":
        return source.chapters.some(({ id }) => id === selection.id);
      case "child":
        return source.children.some(({ id }) => id === selection.id);
      case "record":
      case "suggest":
        return (selection.kind === "suggest" ? scene : source).chapters.some(
          ({ records }) =>
            records.some(
              ({ id, revision }) =>
                id === selection.id && revision === selection.revision,
            ),
        );
      case "request":
        // The caller's card stays open to say when its request closes.
        return (
          !!props.requestCard ||
          scene.requests.some(({ id }) => id === selection.id)
        );
      case "proposal":
        return !!scene.proposal;
      default:
        return true;
    }
  }

  function open(
    selection: TaskLiveSelection,
    fromLiveTour = false,
    originEl?: HTMLElement,
  ) {
    if (!canOpen(selection, fromLiveTour)) return;
    const review =
      selection.kind === "request" &&
      scene.requests.find(({ id }) => id === selection.id)?.reviewHref;
    if (review) {
      props.onNavigate(review);
      return;
    }
    if (selection.kind === "request" && props.requestCard) {
      // A sheet already up on a phone gives way to the request's own.
      const covered = phone && !!address.selection;
      props.requestCard.select(selection.id, covered);
      if (covered) close();
      if (phone) return;
    }
    const active = originEl ?? document.activeElement;
    if (!address.selection && active instanceof HTMLElement)
      origin.current = active;
    setLiveTourSelection(
      fromLiveTour && heldTourChapter
        ? {
            chapterId: heldTourChapter.id,
            target: selectionKey(selection),
            pendingFrom: { key: selectedKey, live: Boolean(livePanel) },
          }
        : undefined,
    );
    if (
      snapshot &&
      !fromLiveTour &&
      selection.kind === "file" &&
      selection.version === undefined
    ) {
      const file = displayed.files.find(({ id }) => id === selection.id);
      onAddressChange({
        ...address,
        selection: { ...selection, version: file?.version },
      });
      return;
    }
    if (snapshot && selection.kind === "result") {
      onAddressChange({
        ...address,
        selection,
        version: address.version ?? displayed.version,
      });
      return;
    }
    onAddressChange({ ...address, selection });
  }
  function returnFocus() {
    if (origin.current?.isConnected && !origin.current.closest("[inert]"))
      return origin.current;
    return (
      page.current?.querySelector<HTMLElement>(
        "[data-live-request-action]:not([inert] *)",
      ) ??
      page.current?.querySelector<HTMLElement>("h1") ??
      null
    );
  }
  function close() {
    setLiveTourSelection(undefined);
    onAddressChange({ ...address, selection: undefined });
    if (!phone)
      requestAnimationFrame(() =>
        returnFocus()?.focus({ preventScroll: true }),
      );
  }
  function changeChapter(chapterId?: string, closeSelection = false) {
    if (closeSelection) setLiveTourSelection(undefined);
    onAddressChange({
      ...address,
      chapterId,
      zoom: chapterId ? 2 : address.zoom,
      selection: closeSelection ? undefined : address.selection,
    });
  }
  function finishTour(chapterId: string) {
    markSeen(chapterId);
    requestAnimationFrame(() => {
      const target = outlineChapter(chapterId)?.querySelector<HTMLElement>(
        "button[aria-expanded], [data-story-now]",
      );
      const now = page.current?.querySelector<HTMLElement>(
        "[data-live-outline] [data-story-now]",
      );
      (target ?? now)?.focus();
    });
  }
  function openChapter(chapterId?: string, closeSelection = false) {
    changeChapter(chapterId, closeSelection);
    requestAnimationFrame(() => {
      const selector = chapterId
        ? outlined
          ? `[data-outline-chapter="${CSS.escape(chapterId)}"] button[aria-expanded]`
          : "[data-open-chapter] h2"
        : outlined
          ? "[data-live-outline] [data-story-now]"
          : undefined;
      if (selector)
        page.current
          ?.querySelector<HTMLElement>(selector)
          ?.focus({ preventScroll: true });
    });
  }
  function changeMode(outline: boolean) {
    setEarlier(false);
    const mode = outline ? "outline" : "canvas";
    props.onViewChange?.({ mode });
    onAddressChange({ ...address, mode });
  }
  function togglePause(next: boolean) {
    if (props.pause) {
      props.pause.onChange(next);
      return;
    }
    const previous = new Set(snapshot?.scene.chapters.map(({ id }) => id));
    setSnapshot(
      next ? heldPresentation({ ...props, scene: props.rawScene }) : undefined,
    );
    setResumedCheckpoints(
      next || !snapshot
        ? 0
        : scene.chapters.filter(({ id }) => !previous.has(id)).length,
    );
  }
  function markSeen(throughChapterId = latest?.id) {
    if (!seen || availability) return;
    if (snapshot)
      setSnapshot({
        ...snapshot,
        scene: { ...snapshot.scene, newCheckpoints: 0 },
      });
    props.onMarkSeen?.(throughChapterId);
  }
  function toggleFull() {
    onAddressChange({ ...address, fullScreen: !address.fullScreen });
  }

  if (availability === "unavailable")
    return (
      <AddressStateView
        state="unknown"
        phone={phone}
        backLabel={t("web.outlines.live.backToSpaces")}
        onBack={props.onBack}
      />
    );
  if (offline)
    return (
      <AddressStateView
        state="offline"
        phone={phone}
        detail={t("web.outlines.live.offlineDetail")}
        onRetry={props.onRetry}
      />
    );

  const openRecord = (selection: TaskLiveSelection, originEl?: HTMLElement) => {
    open(selection, false, originEl);
  };
  const summary = <SoFar scene={content} questions={questions} open={open} />;
  const dock = phone ? props.requestCard?.dock : undefined;
  const rail = dock ? null : (
    <TaskRequestBar
      {...props}
      scene={railScene}
      actor={actor}
      outlined={outlined}
      open={openRecord}
    />
  );
  const notice = paused
    ? {
        text: t("web.outlines.live.paused"),
        label: t("web.outlines.live.resume"),
        href: undefined,
      }
    : scene.notice && scene.notice.kind !== "offline"
      ? {
          text: scene.notice.text,
          label:
            scene.notice.destination?.label ??
            t("web.outlines.live.viewHistory"),
          href: scene.notice.destination?.href,
        }
      : undefined;
  const noticeAction = notice && (
    <Link
      variant={phone ? "prose" : "quiet"}
      className={phone ? css.noticeLink : css.noticeAction}
      href={notice.href}
      render={notice.href ? undefined : <button type="button" />}
      onClick={(event) => {
        if (notice.href) followRouteLink(event, notice.href, props.onNavigate);
        else if (paused) togglePause(false);
        else open({ kind: "history" });
      }}
    >
      {notice.label}
    </Link>
  );
  const noticeContent = notice && (
    <>
      {notice.text}
      {phone && <> {noticeAction}</>}
    </>
  );
  const panelProps = {
    ...props,
    actor,
    open: (selection: TaskLiveSelection) => {
      open(selection, livePanel);
    },
    close,
    openChapter: (id: string) => {
      openChapter(id, true);
    },
    returnFocus,
  };
  function panelScene(target: TaskLiveSelection, fromLiveTour = livePanel) {
    return fromLiveTour ||
      target.kind === "request" ||
      target.kind === "result" ||
      target.kind === "proposal" ||
      target.kind === "suggest" ||
      target.kind === "outstanding"
      ? scene
      : content;
  }
  const activeSelection =
    !loading && address.selection && canOpen(address.selection, livePanel)
      ? address.selection
      : undefined;
  const panel = phone ? (
    <OverlayPresence
      key={viewStateKey(write, availability)}
      selection={
        activeSelection && {
          target: activeSelection,
          fromLiveTour: !!livePanel,
        }
      }
      selectionKey={selectionKey(activeSelection)}
      canShow={({ target, fromLiveTour }) =>
        !loading && canOpen(target, fromLiveTour)
      }
    >
      {({ target, fromLiveTour }, lifecycle) => (
        <div>
          <TaskPanel
            {...panelProps}
            target={target}
            scene={panelScene(target, fromLiveTour)}
            lifecycle={lifecycle}
          />
        </div>
      )}
    </OverlayPresence>
  ) : (
    activeSelection && (
      <div className={css.overlay} data-canvas-overlay>
        <TaskPanel
          {...panelProps}
          key={viewStateKey(write, selectedKey)}
          target={activeSelection}
          scene={panelScene(activeSelection)}
        />
      </div>
    )
  );
  const taskAgent = (
    <PersonLine name={scene.agent} actor={actor(scene.agent, scene.harness)} />
  );
  const taskDetail = (
    <>
      <p>
        {scene.personIsAgentSponsor
          ? taskAgent
          : t.rich("web.outlines.live.agentForSponsor", {
              agent: () => taskAgent,
              sponsor: () => (
                <PersonLine name={scene.sponsor} actor={actor(scene.sponsor)} />
              ),
            })}
      </p>
      <p>
        <PageLink href={scene.href} navigate={props.onNavigate}>
          {scene.key}
        </PageLink>{" "}
        <PageLink href={scene.goalHref} navigate={props.onNavigate}>
          {scene.goal}
        </PageLink>{" "}
        <span>{t("web.outlines.live.startedAt", { when: scene.started })}</span>
      </p>
    </>
  );
  const taskHeader = (
    <>
      <LiveHeader
        task={{
          ...displayed,
          detail: taskDetail,
        }}
        outline={{
          backHref: displayed.href,
          backLabel: displayed.title,
          byline: {
            actor: actor(displayed.agent, displayed.harness),
            text:
              displayed.status === "Quiet"
                ? (displayed.quietWords ?? t("web.outlines.live.quietFallback"))
                : t.rich("web.outlines.live.agentWrote", {
                    agent: displayed.agent,
                    age: displayed.liveAge
                      ? t("web.outlines.live.ageAgo", {
                          age: displayed.liveAge,
                        })
                      : displayed.updated,
                    strong: (chunks) => <strong>{chunks}</strong>,
                  }),
          },
          onOpenCanvas: phone
            ? undefined
            : () => {
                changeMode(false);
              },
          mapLabel: phone ? undefined : t("web.outlines.live.mapLabel"),
          extraSheet: (() => {
            const doneChapterCount =
              displayed.terminal || isStopped(displayed)
                ? chapters.length
                : Math.max(0, chapters.length - 1);
            if (displayed.files.length === 0 && doneChapterCount <= 1) {
              return undefined;
            }
            return (
              <>
                {displayed.files.length > 0 && (
                  <PhoneSheetAction
                    onClick={() => {
                      open({ kind: "files" });
                    }}
                  >
                    {t("web.outlines.live.filesLabel")}
                  </PhoneSheetAction>
                )}
                {doneChapterCount > 1 && (
                  <PhoneSheetAction
                    onClick={() => {
                      const current = props.outlineOrder ?? outlineOrder;
                      const next = current === "oldest" ? "newest" : "oldest";
                      setOutlineOrder(next);
                      props.onOutlineOrderChange?.(next);
                    }}
                  >
                    {t(
                      (props.outlineOrder ?? outlineOrder) === "oldest"
                        ? "web.outlines.live.newestFirst"
                        : "web.outlines.live.oldestFirst",
                    )}
                  </PhoneSheetAction>
                )}
              </>
            );
          })(),
        }}
        phone={phone}
        loading={loading}
        pin={props.pin}
        outlined={outlined}
        setOutlined={changeMode}
        paused={paused}
        setPaused={
          (!paused && scene.terminal) || scene.notice?.kind === "kept-version"
            ? undefined
            : togglePause
        }
        onHistory={() => {
          open({ kind: "history" });
        }}
        onCopyLink={copy.copy}
        onFullScreen={toggleFull}
        summary={outlined || loading ? undefined : summary}
        notice={
          scene.notice?.kind === "offline" ? (
            <OfflineNotice onRetry={props.onRetry} />
          ) : notice && !loading ? (
            <div className={css.notice} data-phone={phone || undefined}>
              {!paused && scene.notice?.kind === "read-only" ? (
                <CapabilityLine cause="read-only">
                  {noticeContent}
                </CapabilityLine>
              ) : (
                <Notice>{noticeContent}</Notice>
              )}
              {!phone && noticeAction}
            </div>
          ) : undefined
        }
      />
      {!loading && props.spaceBanner}
      {!loading && scene.notice?.kind !== "offline" && <FrameOfflineNotice />}
      {!loading && copy.manual}
    </>
  );
  const resumeReceipt = showResumeReceipt ? (
    <p className={css.announcement} role="status">
      {t("web.outlines.live.newWhilePaused", { count: resumed })}
    </p>
  ) : undefined;
  const surface = (
    <div
      className={css.surface}
      data-expanded={address.fullScreen || undefined}
    >
      {!loading && (
        <ArrivalLog scene={scene} paused={paused} readerId={props.readerId} />
      )}
      {loading ? (
        <div
          className={css.loading}
          data-phone-header-pending={phone ? "" : undefined}
        >
          <LoadingLiveStage phone={phone} task />
        </div>
      ) : (
        <div
          className={css.body}
          data-outlined={outlined || undefined}
          data-task-canvas-scope=""
        >
          {outlined && (
            <div className={css.reading}>
              <TaskOutline
                scene={content}
                chapters={chapters}
                byId={byId}
                actor={actor}
                open={openRecord}
                phone={phone}
                active={address.chapterId}
                atEarlier={earlier}
                questions={questions}
                lead={
                  rail ||
                  (catchUpCount > 0 && catchUpScene.chapters.length > 0) ? (
                    <>
                      {rail && <div className={css.railSlot}>{rail}</div>}
                      {catchUpCount > 0 && catchUpScene.chapters.length > 0 && (
                        <CatchUp
                          chapters={catchUpScene.chapters}
                          count={catchUpCount}
                          markSeen={markSeen}
                          visit={changeChapter}
                          acceptedChapterId={
                            address.chapterId &&
                            (heldTourChapter || byId.has(address.chapterId))
                              ? address.chapterId
                              : undefined
                          }
                          chapterElement={outlineChapter}
                          finish={finishTour}
                          heldChapter={
                            heldTourChapter && {
                              id: heldTourChapter.id,
                              body: (
                                <ChapterBody
                                  key={heldTourChapter.id}
                                  chapter={heldTourChapter}
                                  childrenAtChapter={scene.children.filter(
                                    ({ chapter }) =>
                                      chapter === heldTourChapter.id,
                                  )}
                                  actor={actor}
                                  open={(selection) => {
                                    open(selection, true);
                                  }}
                                />
                              ),
                            }
                          }
                        />
                      )}
                    </>
                  ) : undefined
                }
                order={{
                  value: props.outlineOrder ?? outlineOrder,
                  onChange: (order: "newest" | "oldest") => {
                    setOutlineOrder(order);
                    props.onOutlineOrderChange?.(order);
                  },
                }}
                more={
                  props.chapterPage?.has
                    ? {
                        label: t(
                          props.chapterPage.loading
                            ? "web.outlines.live.loadingChapters"
                            : "web.outlines.live.moreChaptersButton",
                        ),
                        loading: props.chapterPage.loading,
                        onClick: props.chapterPage.load,
                      }
                    : undefined
                }
                quietPrompt={props.quietPrompt}
                askSponsor={props.askSponsor}
                spaceId={props.spaceId}
                webBase={props.webBase}
                navigation={props.navigation}
                onNavigate={props.onNavigate}
                onCopyLink={props.onCopyLink}
                onChapter={changeChapter}
                onOpenChapter={openChapter}
              />
            </div>
          )}
          {!phone && visitedCanvas && (
            <div className={css.canvas} inert={outlined || undefined}>
              <TaskRoadCanvas
                chapters={chapters}
                level={address.zoom}
                fullScreen={address.fullScreen}
                panelOpen={!outlined && Boolean(activeSelection)}
                chapterId={address.chapterId}
                terminal={content.terminal}
                beforeFirst={content.beforeFirst}
                review={content.status === "To review"}
                childTasks={content.children.map((child) => ({
                  ...child,
                  status: childStatusLabel(t, child),
                }))}
                onChild={(id) => {
                  open({ kind: "child", id });
                }}
                onChildren={(id) => {
                  open({ kind: "chapter", id });
                }}
                hasFiles={content.files.length > 0}
                newCheckpoints={displayed.showNewCheckpoints ? arrivals : 0}
                shortcuts={!outlined && props.shortcuts}
                requestBar={rail}
                updateReceipt={resumeReceipt}
                now={(incoming, chapter) => {
                  const record = byId.get(chapter.id);
                  return (
                    record && (
                      <TaskNow
                        scene={content}
                        chapter={record}
                        incoming={incoming}
                        actor={actor}
                        open={openRecord}
                        suggest
                        onDetail={() => {
                          openChapter(record.id);
                        }}
                      />
                    )
                  );
                }}
                shelf={
                  <TaskShelf
                    scene={content}
                    actor={actor(scene.agent)}
                    open={openRecord}
                  />
                }
                detail={(chapter, compact) => {
                  const record = byId.get(chapter.id);
                  return (
                    record && (
                      <TaskDetail
                        scene={content}
                        chapter={record}
                        compact={compact}
                        actor={actor}
                        open={openRecord}
                        onChapter={openChapter}
                      />
                    )
                  );
                }}
                tally={(id) => {
                  const chapter = byId.get(id);
                  return chapter ? checkpointTally(t, chapter) : "";
                }}
                onZoom={(zoom) => {
                  props.onViewChange?.({ zoom });
                  onAddressChange({ ...address, zoom, chapterId: undefined });
                }}
                onChapter={openChapter}
                onOutline={() => {
                  setEarlier(true);
                  onAddressChange({
                    ...address,
                    mode: "outline",
                    chapterId: undefined,
                  });
                }}
                onFiles={() => {
                  open({ kind: "files" });
                }}
                onMarkSeen={props.onMarkSeen ? markSeen : undefined}
              />
            </div>
          )}
          {panel}
        </div>
      )}
      {outlined && resumeReceipt}
    </div>
  );
  return (
    <div
      className={css.page}
      ref={page}
      data-phone={phone || undefined}
      data-docked={dock ? "" : undefined}
    >
      {dock && <div className={css.dockSlot}>{dock}</div>}
      <div
        className={css.headerRegion}
        hidden={address.fullScreen || undefined}
      >
        {taskHeader}
      </div>
      <FullScreenView
        title={scene.title}
        active={Boolean(address.fullScreen)}
        onDismiss={toggleFull}
        finalFocus={() =>
          page.current?.querySelector<HTMLElement>("[data-live-menu]") ??
          page.current?.querySelector<HTMLElement>("h1")
        }
        closeAction={
          <DialogClose
            render={
              <IconButton
                size="touch"
                icon={X}
                label={t("web.outlines.live.exitFullScreen")}
              />
            }
          >
            <Icon icon={X} />
          </DialogClose>
        }
      >
        {surface}
      </FullScreenView>
    </div>
  );
}
