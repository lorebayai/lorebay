"use client";

import { goalAvailability } from "./availability";
import { useFormats } from "@lorebay/ui/format";
import { receiptText } from "./receipt-text";
import { isolateText } from "../task-live-view/model";
import { outlineWords } from "../outline-words";
import { useTranslations } from "#translator";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { Button } from "@lorebay/ui/button";
import { Icon } from "@lorebay/ui/icon";
import { MenuItem } from "@lorebay/ui/menu";
import { PhoneSheetAction } from "@lorebay/ui/phone-sheet";
import {
  GoalAvailability,
  GoalOutline,
  GoalViewSurface,
  GoalRoadCanvas,
  LiveHeader,
  RecordList,
  LoadingLiveStage,
  UnassignedNotice,
} from "@lorebay/ui/goal-live-road";
import { CircleCheck, CircleDashed, CircleX } from "lucide-react";
import { useContext, useEffect, useMemo, useRef, useState } from "react";
import { FrameWebBase } from "../../../../shell/app-frame";
import {
  viewStateKey,
  allowedRouteHref,
  allowedSourceHref,
  sceneRouteHref,
  sceneScopeKey,
} from "../../../../shell/route-navigation";
import { isReleased } from "../../../../capabilities";
import { routePath } from "../../../../routes";
import { CopyButton } from "@lorebay/ui/copy-button";
import { ManualCopy } from "@lorebay/ui/manual-copy";
import { PageHeader } from "@lorebay/ui/page-header";
import { readerPin } from "@lorebay/ui/pin-button";
import { OverlayPresence } from "../../../../shell/overlay-presence";
import { AddressStateView } from "../../../../shell/not-found/address-state-view";
import { OfflineNotice } from "../../../../shell/state-view";
import { useGoalDecisionSubmission } from "../../goals/confirm-achieved/confirm-achieved-view";
import { needsStepUp } from "../../requests/request";
import { requestTargetHref } from "../../requests/request-target";
import {
  canDecideResult,
  goalConfirmationKey,
  goalChangeKey,
} from "../../requests/step-up/model";
import {
  matchedQuestion,
  questionBinding,
  taskResultFor,
} from "../../tasks/task-page/model";
import { useQuestionAcceptance } from "../../tasks/task-page/use-task";
import {
  CapturedStepUpView,
  useDecisionCapture,
  type DecisionCapture,
} from "../../requests/step-up/step-up-view";
import { useLiveLinkCopy } from "../task-live-view/panel-frame";
import { ChecksFold } from "../../tasks/task-page/checks-fold";
import { TaskFold } from "../../tasks/tasks-list/task-fold";
import { LiveViewActors } from "./actors";
import { CatchUp } from "./catch-up";
import { DetailSheet } from "./detail";
import { FocusedConfirmation } from "./focused-confirmation";
import { NowCard } from "./now-card";
import { ChapterRecords, openThing } from "./chapter-panel";
import { Opened } from "./panels";
import {
  StandingPeriodGrid,
  type ProjectedStandingGrid,
} from "./period-grid-view";
import {
  allThings,
  findThing,
  linkedTo,
  liveChapter,
  pastChapters,
  plannedSteps,
  type Ask,
  type Scene,
  type ScopedChapter,
} from "./records";
import { RequestBar } from "./request-bar";
import { WaitingRequestRow } from "./work-panel";
import {
  type Answer,
  useMedia,
  type GoalLiveViewProps,
  type LiveView,
  type Open,
  type StandingGrid,
  type StandingLive,
} from "./view-model";
import local from "./layout.module.css";

export type { GoalLiveViewProps, StandingLive } from "./view-model";
export type { LiveViewAddress } from "./address";

type ProjectedStandingLive = StandingLive & { grid?: ProjectedStandingGrid };

export function GoalLiveView(props: GoalLiveViewProps) {
  const frameBase = useContext(FrameWebBase);
  const focusedCapture = useDecisionCapture();
  const questionActions = useQuestionAcceptance(props.scene.readerId);
  const base = props.webBase ?? frameBase;
  const {
    scene: source,
    spaceId,
    goalId,
    goalKey,
    navigation,
    namespace,
    spaceSlug,
  } = props;
  const words = useTranslations();
  const unavailable = source.unavailableRequests;
  const unavailableLine = (record: { id: string; line: string }) => {
    const kind = unavailable?.records[record.id];
    return unavailable && kind
      ? words("web.goalOutlines.now.unavailableOutcome", {
          state: unavailable.state,
          kind,
          brand: words("brand"),
          destination: isolateText(
            source.availabilityDetails?.destination ?? "",
          ),
          agent: isolateText(unavailable.asker ?? ""),
          work: isolateText(unavailable.latestWork ?? ""),
        })
      : record.line;
  };
  const scene = unavailable
    ? {
        ...source,
        chapters: source.chapters.map((chapter) => ({
          ...chapter,
          things: chapter.things.map((thing) => ({
            ...thing,
            line: unavailableLine(thing),
          })),
        })),
        planTasks: source.planTasks?.map((task) => ({
          ...task,
          line:
            unavailableLine({ id: task.id, line: task.line ?? "" }) ||
            task.line,
        })),
      }
    : source;
  const focusedDecision = props.focusedDecision;
  const focus = focusedDecision?.view;
  const focusedSubject =
    focus && "request" in focus ? focus.request.subject : undefined;
  const focusedBinding =
    focus && "request" in focus ? focus.request.goalBinding : undefined;
  const focusedSubmission = useGoalDecisionSubmission(
    viewStateKey(
      sceneScopeKey(props, goalId),
      focusedDecision?.requestId,
      "goal-confirmation",
      focusedBinding?.spaceId,
      focusedBinding?.goalId,
      focusedBinding?.requestId,
      focusedSubject?.kind === "goal" ? focusedSubject.revision : undefined,
    ),
  );
  const liveHref = sceneRouteHref(base, props, "goal_live", goalKey);
  const goalHref = sceneRouteHref(base, props, "goal", goalKey);
  const spaceHref = sceneRouteHref(base, props, "space");
  const back = spaceHref ? props.onBack : undefined;
  if (
    !liveHref ||
    !goalId ||
    scene.id !== goalId ||
    scene.spaceId !== spaceId ||
    scene.key !== goalKey
  )
    return (
      <AddressStateView state="no-access" phone={props.phone} onBack={back} />
    );
  const mayWrite =
    !!navigation.permissions?.has("write_content") && !scene.surface;
  const online = !scene.offlineWithData;
  const writable = mayWrite && online;
  const link = (href?: string) =>
    allowedRouteHref(base, navigation, href, undefined, { spaceId });
  const evidenceLink = (href?: string) =>
    allowedSourceHref(base, navigation, href, undefined, { spaceId });
  const projectAsks = (asks: readonly Ask[]) =>
    asks.flatMap((ask) => {
      const { request } = ask;
      const { target } = request;
      const targetHref = requestTargetHref(base, navigation, target);
      if (
        !targetHref ||
        ask.goalId !== goalId ||
        target.spaceId !== spaceId ||
        (target.section === "goals" && target.objectKey !== goalKey)
      )
        return [];
      return [
        {
          ...ask,
          requestHref: allowedRouteHref(
            base,
            navigation,
            ask.requestHref,
            "request",
            { spaceId },
          ),
          request: {
            ...request,
            target: { ...target, href: targetHref },
            requiresStepUp: needsStepUp(request),
            stepUpHref:
              !request.stepUpScope || request.stepUpScope.spaceId === spaceId
                ? allowedRouteHref(
                    base,
                    navigation,
                    request.stepUpHref,
                    ["request_link", "goal_link", "step_up_link"],
                    { spaceId },
                  )
                : undefined,
          },
        },
      ];
    });
  const currentChapters = new Map(
    [...(props.standing?.earlierPeriods ?? []), ...scene.chapters].map(
      (item) => [item.id, item],
    ),
  );
  const chapters = (items: readonly ScopedChapter[]) =>
    items.flatMap((chapter) => {
      const current = currentChapters.get(chapter.id);
      if (!current) return [];
      return [
        {
          ...chapter,
          href: allowedRouteHref(base, navigation, current.href, "goal_live", {
            spaceId,
            params: { namespace, space: spaceSlug, key: goalKey },
          }),
          things: chapter.things.flatMap((thing) => {
            const readable = current.things.find(
              ({ id, spaceId: recordSpace }) =>
                id && id === thing.id && recordSpace === spaceId,
            );
            if (
              !readable ||
              thing.spaceId !== spaceId ||
              thing.key !== readable.key
            )
              return [];
            if (thing.kind === "checked" && readable.kind === "checked") {
              const href =
                thing.href === readable.href
                  ? evidenceLink(readable.href)
                  : undefined;
              return [{ ...thing, href }];
            }
            const href =
              thing.key &&
              ["working", "waiting", "stopped", "made", "dead-end"].includes(
                thing.kind,
              )
                ? (allowedRouteHref(
                    base,
                    navigation,
                    readable.href,
                    ["task", "task_live"],
                    {
                      spaceId,
                      params: { namespace, space: spaceSlug, key: thing.key },
                    },
                  ) ??
                  allowedRouteHref(
                    base,
                    navigation,
                    readable.href,
                    "task_link",
                    { spaceId },
                  ))
                : link(readable.href);
            return [{ ...thing, href }];
          }),
        },
      ];
    });
  const projectGrid = (
    grid?: StandingGrid,
  ): ProjectedStandingGrid | undefined => {
    const latest = props.standing?.grid;
    if (!grid || !latest) return undefined;
    if (grid === latest) return grid;

    const latestCheckIds = new Set(latest.checks.map(({ id }) => id));
    const checks = grid.checks.filter(({ id }) => latestCheckIds.has(id));
    const checkIds = new Set(checks.map(({ id }) => id));
    const latestPeriods = new Map(
      latest.periods.map((period) => [period.id, period]),
    );
    const current = grid.current;
    const currentChecks = Object.fromEntries(
      Object.entries(current?.checks ?? {}).filter(([id]) => checkIds.has(id)),
    );
    const latestCurrent = latest.current;
    const samePeriod = current?.id === latestCurrent?.id;
    const closedCurrent =
      current && !samePeriod ? latestPeriods.get(current.id) : undefined;
    let projectedCurrent: StandingGrid["current"];
    if (current && latestCurrent && samePeriod) {
      const workKeys = new Set(latestCurrent.work.map(({ key }) => key));
      const requestIds = new Set(latestCurrent.requests.map(({ id }) => id));
      projectedCurrent = {
        ...current,
        checks: currentChecks,
        work: current.work.filter(({ key }) => workKeys.has(key)),
        requests: current.requests.filter(({ id }) => requestIds.has(id)),
      };
    }

    return {
      ...grid,
      checks,
      periods: grid.periods
        .filter(({ id }) => latestPeriods.has(id))
        .map((period) => ({
          ...period,
          checks: Object.fromEntries(
            Object.entries(period.checks).filter(([id]) => checkIds.has(id)),
          ),
        })),
      current: projectedCurrent,
      // Closed periods establish period visibility but supply no work or request IDs.
      rolledOver: current &&
        closedCurrent && {
          id: current.id,
          number: current.number,
          state: closedCurrent.state,
          headline: current.headline,
          spend: current.spend,
          checks: currentChecks,
        },
      summary: samePeriod ? grid.summary : undefined,
    };
  };
  const projectStanding = (
    standing?: StandingLive,
  ): ProjectedStandingLive | undefined =>
    standing && {
      ...standing,
      earlierPeriods: chapters(standing.earlierPeriods),
      grid: projectGrid(standing.grid),
    };
  const asks = projectAsks(scene.asks);
  const otherAsks = projectAsks(scene.otherAsks ?? []);
  const confirmationAsk =
    scene.confirmation?.request && projectAsks([scene.confirmation.request])[0];
  const confirmation =
    scene.confirmation &&
    confirmationAsk &&
    isReleased("achievement_requests", navigation.released)
      ? {
          ...scene.confirmation,
          request: confirmationAsk,
          href: link(scene.confirmation.href) ?? "",
        }
      : undefined;
  const currentRequests = new Map(
    [...asks, ...otherAsks, ...(confirmationAsk ? [confirmationAsk] : [])].map(
      (ask) => [ask.id, ask],
    ),
  );
  const subjectFor = (ask: Ask) =>
    ask.request.kind === "Question"
      ? questionBinding(
          scene.decisionScope.organizationId,
          scene.decisionScope.spaceId,
          scene.decisionScope.goalId,
          {
            id: ask.request.recordId ?? ask.request.id,
            version: ask.request.submittedVersion,
            wording: ask.request.question,
            options: ask.request.options,
          },
        )
      : undefined;
  const scopedAnswer = (answer: Answer) => {
    const current = currentRequests.get(answer.ask);
    return (
      !!current &&
      answer.scope.goalId === scene.decisionScope.goalId &&
      answer.scope.spaceId === scene.decisionScope.spaceId &&
      answer.scope.organizationId === scene.decisionScope.organizationId &&
      answer.requestId === (current.request.recordId ?? current.request.id) &&
      (current.request.kind !== "Question" ||
        matchedQuestion(subjectFor(current), answer.question, answer.optionId))
    );
  };
  const settled = props.answers?.filter(scopedAnswer);
  const held = props.heldAnswers?.filter(
    ({ answer }) =>
      writable &&
      answer.actorId === scene.readerId &&
      !!answer.optionId &&
      scopedAnswer(answer),
  );
  const mayDecide = (id: string) => {
    const current = currentRequests.get(id);
    return (
      mayWrite &&
      !!current &&
      props.canDecide(id) &&
      (current.request.kind !== "Question" || !!subjectFor(current))
    );
  };
  const canDecide = (id: string) => online && mayDecide(id);
  const retryHref = link(scene.availabilityAction?.href);
  const connectHref = allowedRouteHref(
    base,
    navigation,
    scene.pursuitPrompt?.connectHref,
    undefined,
    { selectNamespace: true },
  );
  const focusedAsk =
    focusedDecision &&
    [...currentRequests.values()].find(
      ({ request }) => request.id === focusedDecision.requestId,
    );
  const scopedFocus = (() => {
    if (
      !focusedDecision ||
      !focus ||
      !("request" in focus) ||
      !focusedAsk ||
      focusedDecision.namespace !== namespace ||
      focusedDecision.spaceId !== spaceId ||
      !props.canStepUp(focusedAsk.id) ||
      !focusedAsk.request.stepUpHref
    )
      return;
    const { request } = focusedAsk;
    const targetId =
      request.target.section === "goals" ? goalId : focusedAsk.targetId;
    const focused = focus.request;
    if (
      !targetId ||
      focusedDecision.targetId !== targetId ||
      focused.target.objectId !== targetId ||
      focused.id !== request.id ||
      focused.target.section !== request.target.section ||
      focused.target.objectKey !== request.target.objectKey ||
      focused.target.spaceId !== spaceId
    )
      return;
    const authority = focusedAsk.focusAuthority;
    const currentDecisions =
      authority?.requestId === request.id &&
      authority.targetId === targetId &&
      authority.version === request.submittedVersion
        ? authority.decisions
        : [];
    let { subject } = focused;
    switch (subject.kind) {
      case "goal": {
        const info =
          confirmation?.request.id === focusedAsk.id
            ? confirmation
            : request.achievement;
        if (
          request.goalAction !== "confirm" ||
          (request.recordId &&
            (focused.goalBinding?.requestId !== request.recordId ||
              focused.goalBinding.goalId !== scene.decisionScope.goalId ||
              focused.goalBinding.spaceId !== scene.decisionScope.spaceId)) ||
          info?.revision !== subject.revision ||
          (request.submittedVersion !== undefined &&
            request.submittedVersion !== subject.revision) ||
          !info.preview ||
          goalConfirmationKey(info.preview) !==
            goalConfirmationKey(subject.preview)
        )
          return;
        break;
      }
      case "result": {
        const full = taskResultFor(
          focusedAsk.taskResult,
          spaceId,
          targetId,
          request.submittedVersion,
        );
        if (
          request.kind !== "Review" ||
          request.goalAction ||
          request.target.section !== "tasks" ||
          subject.taskId !== targetId ||
          !full ||
          request.submittedVersion !== subject.boundVersion ||
          subject.result.task.result.version !== subject.boundVersion
        )
          return;
        subject = {
          ...subject,
          result: full,
          authority: focusedAsk.resultAuthority,
        };
        break;
      }
      case "goal-change":
        if (
          request.goalAction !== "proposal" ||
          request.review?.kind !== "goal" ||
          request.submittedVersion !== subject.boundVersion ||
          goalChangeKey(request.review.change) !==
            goalChangeKey(subject.review.change)
        )
          return;
        subject = { ...subject, decisions: currentDecisions };
        break;
      case "gate":
        if (
          request.kind !== "Approval" ||
          !subject.authority ||
          request.submittedVersion !== subject.authority.version ||
          subject.authority.requestId !== request.id ||
          subject.amount !== request.amount ||
          subject.payee !== request.payee ||
          subject.period !== request.approvalPeriod ||
          subject.gate !== (request.approval?.gate ?? request.askBefore)
        )
          return;
        subject = {
          ...subject,
          authority: { ...subject.authority, decisions: currentDecisions },
        };
        break;
      default:
        return;
    }
    return {
      ...focusedDecision,
      view: { ...focus, request: { ...focused, subject } },
      navigation,
      webBase: base,
      canDecide: mayDecide(focusedAsk.id) && focusedDecision.canDecide,
      online: online && focusedDecision.online,
    };
  })();
  const tasksHref =
    sceneRouteHref(base, props, "tasks") &&
    allowedRouteHref(
      base,
      navigation,
      routePath("tasks", { namespace, space: spaceSlug }) +
        "?" +
        new URLSearchParams({ view: "list", goal: goalKey }).toString(),
      "tasks",
      { spaceId },
    );
  const projectScene = (source: Scene): Scene => {
    const currentChecks = new Map(
      scene.checks.map((check) => [check.id, check]),
    );
    const currentPlan = new Map(
      scene.planTasks?.map((task) => [task.id, task]),
    );
    return {
      ...source,
      liveHref,
      goalHref: scene.goalHref ? (goalHref ?? "") : "",
      canonicalHref: undefined,
      spaceHref: spaceHref ?? "",
      asks: source.asks.flatMap(({ id }) => {
        const ask = currentRequests.get(id);
        return ask ? [ask] : [];
      }),
      otherAsks,
      confirmation,
      chapters: chapters(source.chapters),
      checks: source.checks.flatMap((check) => {
        const current = currentChecks.get(check.id);
        if (!current) return [];
        const href =
          current.evidence?.href === check.evidence?.href
            ? evidenceLink(current.evidence?.href)
            : undefined;
        return [
          {
            ...check,
            evidence:
              check.evidence && href ? { ...check.evidence, href } : undefined,
          },
        ];
      }),
      planTasks: source.planTasks?.flatMap((task) => {
        const current = currentPlan.get(task.id);
        return current
          ? [
              {
                ...task,
                href: allowedRouteHref(
                  base,
                  navigation,
                  current.href,
                  ["task", "task_live"],
                  {
                    spaceId,
                    params: current.key ? { key: current.key } : undefined,
                  },
                ),
              },
            ]
          : [];
      }),
      availabilityAction:
        source.availabilityAction && retryHref
          ? { ...source.availabilityAction, href: retryHref }
          : undefined,
      stopHref: writable ? link(scene.stopHref) : undefined,
      pursuitPrompt:
        source.pursuitPrompt && (source.pursuitPrompt.connected || connectHref)
          ? { ...source.pursuitPrompt, href: liveHref, connectHref }
          : undefined,
    };
  };
  return (
    <FrameWebBase.Provider value={base}>
      <LiveViewActors value={props.actors}>
        <LiveSurface
          key={sceneScopeKey(props, goalId)}
          {...props}
          webBase={base}
          tasksHref={tasksHref}
          writable={writable}
          scene={projectScene(scene)}
          standing={projectStanding(props.standing)}
          rawScene={scene}
          rawStanding={props.standing}
          projectScene={projectScene}
          projectStanding={projectStanding}
          pin={
            isReleased("pins", navigation.released)
              ? readerPin(props.pin, writable)
              : undefined
          }
          catchUp={
            props.catchUp && isReleased("seen_state", navigation.released)
              ? {
                  ...props.catchUp,
                  latestUpdate: props.catchUp.latestUpdate && {
                    ...props.catchUp.latestUpdate,
                    healthHref: link(props.catchUp.latestUpdate.healthHref),
                  },
                }
              : undefined
          }
          focusedDecision={scopedFocus}
          focusedSubmission={focusedSubmission}
          focusedCapture={focusedCapture}
          onBack={back}
          answers={settled}
          heldAnswers={held}
          receipt={
            props.receipt && scopedAnswer(props.receipt)
              ? props.receipt
              : undefined
          }
          suggestion={
            props.suggestion?.goalId === goalId &&
            props.suggestion.spaceId === spaceId
              ? props.suggestion
              : undefined
          }
          canDecide={canDecide}
          canStepUp={(id) =>
            canDecide(id) &&
            Boolean(currentRequests.get(id)?.request.stepUpHref) &&
            props.canStepUp(id)
          }
          canSuggest={
            writable &&
            isReleased("suggestions", navigation.released) &&
            props.canSuggest
          }
          canAssign={writable && props.canAssign}
          stopAuthority={writable ? props.stopAuthority : undefined}
          onUndo={(pick) => {
            const current = [...currentRequests.values()].find(
              (ask) =>
                (ask.request.recordId ?? ask.request.id) ===
                pick.subject.requestId,
            );
            if (
              current &&
              writable &&
              !needsStepUp(current.request) &&
              matchedQuestion(
                subjectFor(current),
                pick.subject,
                pick.optionId,
              ) &&
              held?.some(
                ({ answer }) =>
                  answer.ask === current.id &&
                  answer.optionId === pick.optionId,
              )
            ) {
              questionActions.undo(pick.subject, () => {
                props.onUndo(pick);
              });
            }
          }}
          onDecision={(ask, decision) => {
            const current = currentRequests.get(ask.id);
            if (
              !current ||
              current.request.recordId !== ask.request.recordId ||
              !canDecide(current.id)
            )
              return;
            if (current.request.kind === "Question") {
              const subject = subjectFor(current);
              if (
                !subject ||
                needsStepUp(current.request) ||
                !decision.answer.trim() ||
                !matchedQuestion(
                  subject,
                  decision.question,
                  decision.optionId,
                ) ||
                settled?.some(({ ask }) => ask === current.id) ||
                held?.some(({ answer }) => answer.ask === current.id)
              )
                return;
              questionActions.answer(subject, () => {
                props.onDecision(current, { ...decision, question: subject });
              });
              return;
            }
            if (
              current.request.kind === "Review" &&
              !current.request.goalAction
            ) {
              const { operation } = decision;
              if (
                operation !== "accept_task" &&
                operation !== "return_task" &&
                operation !== "decline_task"
              )
                return;
              const version = current.request.submittedVersion;
              const taskId = current.targetId;
              if (
                !version ||
                !taskId ||
                decision.details?.version !== version ||
                !taskResultFor(current.taskResult, spaceId, taskId, version) ||
                !canDecideResult(
                  current.resultAuthority,
                  current.request.id,
                  taskId,
                  version,
                  operation,
                  false,
                )
              )
                return;
            }
            props.onDecision(current, decision);
          }}
          onNavigate={(target) => {
            const href =
              link(target) ??
              (target === connectHref ? connectHref : undefined);
            if (href) (navigation.onNavigate ?? props.onNavigate)(href);
          }}
        />
      </LiveViewActors>
    </FrameWebBase.Provider>
  );
}

function LiveSurface({
  tasksHref,
  writable,
  navigation,
  duplicateTaskKeys,
  webBase = "",
  namespace,
  scene: incoming,
  standing: incomingStanding,
  rawScene,
  rawStanding,
  projectScene,
  projectStanding,
  address,
  onAddressChange,
  actors,
  phone,
  pin,
  spaceBanner,
  confirmationBar,
  shortcuts,
  onBack,
  onRetry,
  onNavigate,
  onCopyLink,
  canDecide,
  canStepUp,
  onStepUpDecision,
  canSuggest,
  canAssign,
  stopAuthority,
  onDecision,
  onUndo,
  onSuggest,
  onWithdrawSuggestion,
  answers: incomingAnswers = [],
  heldAnswers: incomingHeld = [],
  receipt: incomingReceipt,
  suggestion,
  catchUp,
  initialSuggestion,
  initialMode,
  focusedDecision,
  focusedSubmission,
  focusedCapture,
  playback,
}: GoalLiveViewProps & {
  tasksHref?: string;
  writable: boolean;
  focusedSubmission: ReturnType<typeof useGoalDecisionSubmission>;
  focusedCapture: DecisionCapture;
  rawScene: Scene;
  rawStanding?: StandingLive;
  standing?: ProjectedStandingLive;
  projectScene: (scene: Scene) => Scene;
  projectStanding: (
    standing?: StandingLive,
  ) => ProjectedStandingLive | undefined;
}) {
  const t = useTranslations();
  const formats = useFormats();
  const copy = useLiveLinkCopy(incoming.liveHref, onCopyLink);
  const [manualStandalone, setManualStandalone] = useState<string>();
  const [standaloneCopyAttempt, setStandaloneCopyAttempt] = useState(0);
  const [earlier, setEarlier] = useState(false);
  const [mode, setMode] = useState(initialMode);
  const [suggestTarget, setSuggestTarget] = useState<string>();
  const upstream = {
    scene: rawScene,
    standing: rawStanding,
    version: address.version,
    answers: incomingAnswers,
    heldAnswers: incomingHeld,
    receipt: incomingReceipt,
    catchUp,
    writable,
  };
  const [heldSnapshot, hold] = useState(() =>
    incoming.pursuit === "paused" ? upstream : undefined,
  );
  const [requestedMark, setRequestedMark] = useState<typeof upstream>();
  const [arrivals, setArrivals] = useState(0);
  const sameAddress =
    heldSnapshot &&
    heldSnapshot.scene.id === incoming.id &&
    heldSnapshot.scene.readerId === incoming.readerId &&
    heldSnapshot.version === address.version &&
    heldSnapshot.writable === writable &&
    heldSnapshot.scene.surface === incoming.surface &&
    heldSnapshot.scene.offlineWithData === incoming.offlineWithData &&
    incoming.surface !== "missing" &&
    incoming.surface !== "offline";
  const snapshot = sameAddress ? heldSnapshot : undefined;
  const markAllSeen = incoming.offlineWithData
    ? undefined
    : catchUp?.onMarkAllSeen;
  if (requestedMark) {
    const sameRequest = snapshot === requestedMark;
    if (!sameRequest || catchUp?.lastSeenAt.allSeen) {
      setRequestedMark(undefined);
      if (
        sameRequest &&
        catchUp?.lastSeenAt.allSeen &&
        incoming.lastSeenChapterId === snapshot.scene.chapters.at(-1)?.id
      ) {
        hold({
          ...snapshot,
          catchUp,
          scene: {
            ...snapshot.scene,
            lastSeenChapterId: incoming.lastSeenChapterId,
          },
        });
      }
    }
  }
  if (heldSnapshot && !snapshot) {
    hold(undefined);
    setArrivals(0);
  }
  const paused = Boolean(snapshot);
  const standing = useMemo(
    () => (snapshot ? projectStanding(snapshot.standing) : incomingStanding),
    [snapshot, projectStanding, incomingStanding],
  );
  const grid = standing?.grid;
  const gridShown = !!grid && address.view === "grid";
  const roadScene = useMemo(() => {
    const scene = snapshot ? projectScene(snapshot.scene) : incoming;
    return standing ? { ...scene, periodEnd: standing.periodEnd } : scene;
  }, [snapshot, projectScene, incoming, standing]);
  const scene = useMemo(
    () =>
      standing?.earlierPeriods.length
        ? {
            ...roadScene,
            chapters: [...standing.earlierPeriods, ...roadScene.chapters],
          }
        : roadScene,
    [roadScene, standing],
  );
  function requestFor(id: string) {
    return (
      incoming.asks.find((ask) => ask.id === id) ??
      incoming.otherAsks?.find((ask) => ask.id === id) ??
      (incoming.confirmation?.request?.id === id
        ? incoming.confirmation.request
        : undefined)
    );
  }
  function canOpen(target: Open) {
    switch (target.kind) {
      case "task":
      case "record":
        return !!findThing(scene, target.id);
      case "chapter":
      case "notes":
        return scene.chapters.some(({ id }) => id === target.id);
      case "step":
        return scene.steps.some(({ id }) => id === target.id);
      case "check":
        return scene.checks.some(({ id }) => id === target.id);
      case "request":
        return !!requestFor(target.id);
      default:
        return true;
    }
  }
  const selected =
    address.open && canOpen(address.open) ? address.open : undefined;
  const catchUpData =
    catchUp && !scene.surface && address.version == null
      ? snapshot?.catchUp
        ? {
            ...snapshot.catchUp,
            latestUpdate:
              snapshot.catchUp.latestUpdate?.chapterId ===
              catchUp.latestUpdate?.chapterId
                ? snapshot.catchUp.latestUpdate && {
                    ...snapshot.catchUp.latestUpdate,
                    healthHref: catchUp.latestUpdate?.healthHref,
                  }
                : undefined,
          }
        : catchUp
      : undefined;

  function setPaused(shouldPause: boolean) {
    if (shouldPause) {
      hold(upstream);
      setArrivals(0);
      return;
    }
    if (snapshot) {
      const read = new Set([
        ...scene.chapters.flatMap(({ id, things }) => [
          id,
          ...things.map((thing) => thing.id),
        ]),
        ...snapshot.scene.asks.map(({ id }) => id),
      ]);
      const current = new Set([
        ...[
          ...(incomingStanding?.earlierPeriods ?? []),
          ...incoming.chapters,
        ].flatMap(({ id, things }) => [id, ...things.map((thing) => thing.id)]),
        ...incoming.asks.map(({ id }) => id),
      ]);
      setArrivals([...current].filter((id) => !read.has(id)).length);
    }
    hold(undefined);
  }
  const openId = selected?.kind === "request" ? selected.id : undefined;
  const [barChoice, setBarChoice] = useState({ id: openId, open: openId });
  if (openId !== barChoice.open)
    setBarChoice({ id: openId ?? barChoice.id, open: openId });
  const [largeText, setLargeText] = useState(false);
  const textProbe = useRef<HTMLSpanElement>(null);
  const opener = useRef<HTMLElement>(null);
  const page = useRef<HTMLDivElement>(null);
  const returnAfterClose = useRef(false);
  const narrow = useMedia("(max-width: 900px)");
  const short = useMedia("(max-height: 795px)");
  const outlined = mode ? mode === "outline" : phone || narrow || largeText;
  const requests = incoming.asks;
  const askAt = Math.max(
    0,
    requests.findIndex(({ id }) => id === barChoice.id),
  );
  const ask = requests[askAt];
  const openRequest = openId ? requestFor(openId) : undefined;
  const heldFor = (id?: string) =>
    id ? incomingHeld.find(({ answer }) => answer.ask === id) : undefined;
  const view: LiveView = {
    scene,
    namespace,
    navigation,
    duplicateTaskKeys,
    webBase,
    tasksHref,
    standing,
    live: liveChapter(scene),
    phone,
    largeText,
    shortcuts,
    canDecide,
    canStepUp,
    onStepUpDecision,
    canSuggest,
    canAssign,
    stopAuthority,
    initialSuggestion,
    receipt: incomingReceipt,
    suggestion,
    ask,
    askAt,
    askFor: (id) => requests.find(({ about }) => about.includes(id)),
    openRequest,
    held: heldFor(ask?.id),
    heldFor,
    receiptFor: (id) => incomingAnswers.find(({ ask }) => ask === id),
    confirmation: incoming.confirmation,
    decide: onDecision,
    undo: onUndo,
    send: onSuggest,
    withdraw: onWithdrawSuggestion,
    navigate: onNavigate,
    task: selected?.kind === "task" ? selected.id : undefined,
    turnAsk: (by, excluded) => {
      const available = requests.filter(({ id }) => id !== excluded);
      if (!available.length) return;
      const shown =
        ask?.id === excluded ? requests[(askAt + 1) % requests.length] : ask;
      const index = Math.max(
        0,
        available.findIndex(({ id }) => id === shown?.id),
      );
      setBarChoice({
        id: available[(index + by + available.length) % available.length]?.id,
        open: openId,
      });
    },
  };

  useEffect(() => {
    const element = textProbe.current;
    if (!element) return;
    const observer = new ResizeObserver(([entry]) => {
      if (entry) setLargeText(entry.contentRect.height > 24);
    });
    observer.observe(element);
    return () => {
      observer.disconnect();
    };
  }, [scene.surface]);

  function open(target: Open, origin?: HTMLElement) {
    if (!canOpen(target)) return;
    setSuggestTarget(undefined);
    if (!selected) {
      const active = origin ?? document.activeElement;
      if (active instanceof HTMLElement) opener.current = active;
    }
    onAddressChange((current) => ({
      ...current,
      chapterId:
        target.kind === "chapter" &&
        (!standing || roadScene.chapters.some(({ id }) => id === target.id))
          ? target.id
          : current.chapterId,
      open: target,
    }));
  }
  function returnFocus() {
    const button = opener.current;
    if (button?.isConnected) return button;
    if (button?.hasAttribute("data-live-request-action")) {
      const restored = page.current?.querySelector<HTMLElement>(
        "[data-live-request-action]",
      );
      if (restored) return restored;
    }
    return (
      page.current?.querySelector<HTMLElement>("[data-live-goal-status]") ??
      null
    );
  }
  function close() {
    setSuggestTarget(undefined);
    returnAfterClose.current = true;
    onAddressChange((current) => ({
      ...current,
      chapterId: outlined ? undefined : current.chapterId,
      open: undefined,
    }));
  }
  useEffect(() => {
    if (selected || !returnAfterClose.current) return;
    const frame = requestAnimationFrame(() => {
      returnAfterClose.current = false;
      returnFocus()?.focus({ preventScroll: true });
    });
    return () => {
      cancelAnimationFrame(frame);
    };
  }, [selected]);
  useEffect(() => {
    if (!selected || phone) return;
    const escape = (event: KeyboardEvent) => {
      if (event.key === "Escape" && !event.defaultPrevented) close();
    };
    window.addEventListener("keydown", escape);
    return () => {
      window.removeEventListener("keydown", escape);
    };
  });

  if (incoming.surface === "missing") {
    return (
      <AddressStateView
        state="unknown"
        phone={phone}
        backLabel={outlineWords.backToSpaces(t)}
        onBack={onBack}
      />
    );
  }
  if (incoming.surface === "offline") {
    return (
      <AddressStateView
        state="offline"
        detail={outlineWords.offlineDetail(t)}
        phone={phone}
        onRetry={
          onRetry ??
          (() => {
            window.location.reload();
          })
        }
      />
    );
  }
  if (focusedDecision) {
    const focused = focusedDecision.view;
    if (
      (focused.state === "pending" || focused.state === "decided") &&
      focused.request.subject.kind === "goal"
    ) {
      return (
        <FocusedConfirmation
          {...focusedDecision}
          view={focused}
          submission={focusedSubmission}
        />
      );
    }
    return <CapturedStepUpView {...focusedDecision} capture={focusedCapture} />;
  }

  const readerScope = [
    encodeURIComponent(scene.id),
    encodeURIComponent(scene.goalHref),
    writable,
    address.version,
  ].join(":");
  const loading = scene.surface === "loading";
  const { availability, label: availabilityLabel } = goalAvailability(
    t,
    formats,
    scene,
  );
  const handoff =
    scene.pursuit === "unassigned" ? scene.pursuitPrompt : undefined;
  const visibleSelection =
    selected && "id" in selected && selected.kind !== "request"
      ? linkedTo(scene, selected.id)
      : undefined;
  const readOnlyAsks = scene.otherAsks?.filter(
    ({ requestHref }) => requestHref,
  );
  const bar = (
    <>
      {confirmationBar?.(outlined ? "outline" : "canvas")}
      <RequestBar
        view={view}
        neutral={!!selected}
        exclude={openId}
        open={open}
        layout={outlined ? "outline" : "canvas"}
      />
      {!!readOnlyAsks?.length && (
        <div
          className={local.readOnlyRequests}
          data-canvas={(!outlined && !gridShown && !phone) || undefined}
        >
          <RecordList>
            {readOnlyAsks.map((ask) => (
              <WaitingRequestRow
                key={ask.id}
                ask={ask}
                view={view}
                open={open}
              />
            ))}
          </RecordList>
        </div>
      )}
    </>
  );

  return (
    <GoalViewSurface
      ref={page}
      className={local.page}
      data-large-text={largeText || undefined}
    >
      <span ref={textProbe} className={local.textProbe} aria-hidden="true" />
      {gridShown && phone && !handoff && !loading && (
        <div className={local.phoneRequest}>{bar}</div>
      )}
      {scene.goalHref ? (
        <LiveHeader
          scene={{
            ...scene,
            availability,
            availabilityAction:
              scene.availabilityAction && availabilityLabel
                ? { ...scene.availabilityAction, label: availabilityLabel }
                : undefined,
          }}
          standingRhythm={standing?.rhythm}
          grid={
            grid && {
              shown: gridShown,
              onShow: (shown) => {
                onAddressChange((current) => ({
                  ...current,
                  view: shown ? "grid" : undefined,
                }));
              },
            }
          }
          pin={pin}
          actorByName={(name) => actors[name] ?? { name }}
          phone={phone}
          enlargedText={largeText}
          onHistory={() => {
            open({ kind: "history" });
          }}
          onStop={() => {
            open({ kind: "stop" });
          }}
          onPlan={() => {
            open({ kind: "plan" });
          }}
          onCopyLink={copy.copy}
          notice={
            scene.offlineWithData && (
              <OfflineNotice onRetry={onRetry}>
                {t("web.goalOutlines.live.offlineCached")}
              </OfflineNotice>
            )
          }
          outlined={outlined}
          setOutlined={(value) => {
            setEarlier(false);
            setMode(value ? "outline" : "canvas");
          }}
          paused={paused}
          setPaused={setPaused}
          loading={loading}
          outline={{
            backHref: scene.goalHref,
            backLabel: t("web.goalOutlines.request.backToGoal"),
            alert:
              scene.tone === "off" && scene.status ? scene.status : undefined,
            byline: {
              actor: actors[scene.agent] ?? { name: scene.agent },
              text:
                scene.agent && scene.round ? (
                  <>
                    {scene.tone === "off" && scene.status && (
                      <>
                        <strong className={local.statusAlert}>
                          {scene.status}
                        </strong>
                        {" · "}
                      </>
                    )}
                    {t.rich("web.goalOutlines.live.agentWrote", {
                      agent: scene.agent,
                      age: scene.round.age,
                      strong: (chunks) => <strong>{chunks}</strong>,
                    })}
                  </>
                ) : scene.tone === "off" && scene.status ? (
                  <>
                    <strong className={local.statusAlert}>
                      {scene.status}
                    </strong>
                    {scene.why ? ` · ${scene.why}` : null}
                  </>
                ) : (
                  `${scene.status}${scene.why ? ` · ${scene.why}` : ""}`
                ),
            },
            onOpenCanvas: () => {
              setMode("canvas");
            },
            mapLabel: t("web.goalOutlines.live.mapLabel"),
            extraMenu: view.tasksHref ? (
              <MenuItem
                onClick={() => {
                  if (view.tasksHref) view.navigate(view.tasksHref);
                }}
              >
                {t("web.goalOutlines.menu.openTasks")}
              </MenuItem>
            ) : undefined,
            extraSheet: (
              <>
                {view.tasksHref && (
                  <PhoneSheetAction
                    onClick={() => {
                      if (view.tasksHref) view.navigate(view.tasksHref);
                    }}
                  >
                    {t("web.goalOutlines.menu.openTasks")}
                  </PhoneSheetAction>
                )}
              </>
            ),
          }}
        />
      ) : (
        <PageHeader
          className={local.standaloneHeader}
          title={scene.goal}
          description={t("web.goalOutlines.live.headerSummary", {
            status: scene.status,
            reason: scene.why,
          })}
          actions={
            !loading && (
              <>
                <CopyButton
                  text={scene.liveHref}
                  label={outlineWords.copyLink(t)}
                  data-testid="live-copy-link"
                  failureAnnouncement=""
                  onResult={(result) => {
                    if (result === "failed")
                      setStandaloneCopyAttempt((attempt) => attempt + 1);
                    setManualStandalone(
                      result === "failed" ? scene.liveHref : undefined,
                    );
                  }}
                />
                <Button
                  onClick={() => {
                    if (address.view === "grid")
                      onAddressChange((current) => ({
                        ...current,
                        view: undefined,
                      }));
                    setMode(outlined ? "canvas" : "outline");
                  }}
                >
                  {outlined
                    ? t("web.goalOutlines.live.canvas")
                    : t("web.goalOutlines.live.outline")}
                </Button>
                <Button
                  onClick={() => {
                    open({ kind: "history" });
                  }}
                >
                  {outlineWords.historyTitle(t)}
                </Button>
              </>
            )
          }
        />
      )}
      {!loading && spaceBanner}
      {!loading && copy.manual && (
        <div className={local.copyFallback} data-linked="">
          {copy.manual}
        </div>
      )}
      {!loading && !scene.goalHref && manualStandalone === scene.liveHref && (
        <div className={local.copyFallback}>
          <ManualCopy
            key={standaloneCopyAttempt}
            label={outlineWords.liveViewLinkManual(t)}
            data-testid="live-link-manual"
            value={manualStandalone}
          />
        </div>
      )}
      {catchUpData && (
        <CatchUp
          key={readerScope}
          data={{
            ...catchUpData,
            onMarkAllSeen:
              markAllSeen &&
              (() => {
                if (snapshot && !catchUp?.lastSeenAt.allSeen)
                  setRequestedMark(snapshot);
                markAllSeen();
              }),
          }}
          scene={scene}
          phone={phone}
          openRecord={open}
          onNavigate={onNavigate}
        />
      )}
      {loading ? (
        <LoadingLiveStage phone={phone} />
      ) : (
        <>
          {!paused && arrivals > 0 && (
            <GoalAvailability>
              {outlineWords.newWhilePaused(t, { count: arrivals })}
            </GoalAvailability>
          )}
          {scene.confirmation?.reason && (
            <GoalAvailability>{scene.confirmation.reason}</GoalAvailability>
          )}
          <div className={local.workArea}>
            {handoff && canAssign ? (
              <UnassignedNotice
                phone={phone}
                actor={actors[scene.reader] ?? { name: scene.reader }}
                prompt={{
                  ...handoff,
                  words:
                    handoff.words ??
                    t("web.goalOutlines.live.pursuitPrompt", {
                      goal: scene.key ?? scene.id,
                      href: handoff.href,
                    }),
                }}
                onNavigate={onNavigate}
              />
            ) : gridShown ? (
              <div className={local.gridArea}>
                {!phone && bar}
                <StandingPeriodGrid
                  grid={grid}
                  agent={scene.agent}
                  phone={phone}
                />
              </div>
            ) : outlined ? (
              <div
                className={local.outlineArea}
                data-standing-desktop={(!phone && !!standing) || undefined}
                data-uncovered={(!phone && !!selected) || undefined}
              >
                {(() => {
                  const current = liveChapter(roadScene);
                  const past = pastChapters(roadScene).toReversed();
                  const steps = plannedSteps(roadScene);
                  const files = allThings(scene).flatMap((thing) =>
                    (thing.files ?? []).map((file, idx) => ({
                      key: `${thing.id}:${String(idx)}:${file.name}`,
                      name: file.name,
                      thing,
                    })),
                  );
                  const checkStates = scene.checks.map((check) => check.state);
                  const passedChecks = checkStates.filter(
                    (state) => state === "passed",
                  ).length;
                  const currentFailed = Boolean(
                    current &&
                    (current.hasFailure ||
                      (current.tasksFailed ?? 0) > 0 ||
                      current.things.some(
                        (thing) =>
                          thing.kind === "stopped" ||
                          (thing.kind === "checked" &&
                            thing.state === "failed"),
                      )),
                  );
                  const urgentNow =
                    Boolean(confirmationBar) ||
                    scene.asks.length > 0 ||
                    currentFailed;
                  const earlierPeriods = standing?.earlierPeriods ?? [];
                  const hasFolds =
                    scene.checks.length > 0 ||
                    steps.length > 0 ||
                    earlierPeriods.length > 0 ||
                    files.length > 0;
                  const folds = hasFolds ? (
                    <>
                      {scene.checks.length > 0 && (
                        <ChecksFold
                          states={checkStates}
                          summary={t("web.goalOutlines.live.checkedCount", {
                            checked: passedChecks,
                            total: scene.checks.length,
                          })}
                        >
                          <ul className={local.foldList}>
                            {scene.checks.map((check) => (
                              <li key={check.id}>
                                <Button
                                  className={local.checkRow}
                                  variant="ghost"
                                  size={phone ? "touch" : "md"}
                                  onClick={() => {
                                    open({ kind: "check", id: check.id });
                                  }}
                                >
                                  <span className={local.checkRowContent}>
                                    <Icon
                                      icon={
                                        check.state === "passed"
                                          ? CircleCheck
                                          : check.state === "failed"
                                            ? CircleX
                                            : CircleDashed
                                      }
                                      className={
                                        check.state === "passed"
                                          ? local.checkIconPassed
                                          : check.state === "failed"
                                            ? local.checkIconFailed
                                            : local.checkIconOther
                                      }
                                    />
                                    <span>{check.name}</span>
                                  </span>
                                </Button>
                              </li>
                            ))}
                          </ul>
                        </ChecksFold>
                      )}
                      {steps.length > 0 && (
                        <TaskFold
                          label={t("web.goalOutlines.live.planLabel")}
                          count={steps.length}
                        >
                          <ul className={local.foldList}>
                            {steps.map((step) => (
                              <li key={step.id}>
                                <Button
                                  variant="ghost"
                                  size={phone ? "touch" : "md"}
                                  onClick={() => {
                                    open({ kind: "step", id: step.id });
                                  }}
                                >
                                  {step.title}
                                </Button>
                              </li>
                            ))}
                          </ul>
                          <Button
                            variant="ghost"
                            size={phone ? "touch" : "md"}
                            data-testid="live-open-plan"
                            onClick={() => {
                              open({ kind: "plan" });
                            }}
                          >
                            {t("web.goalOutlines.plan.title")}
                          </Button>
                        </TaskFold>
                      )}
                      {earlierPeriods.length > 0 && (
                        <TaskFold
                          label={t("web.goalOutlines.live.earlierPeriodsLabel")}
                          count={earlierPeriods.length}
                        >
                          <ul className={local.foldList}>
                            {earlierPeriods.map((period) => (
                              <li key={period.id}>
                                <Button
                                  variant="ghost"
                                  size={phone ? "touch" : "md"}
                                  onClick={() => {
                                    open({ kind: "chapter", id: period.id });
                                  }}
                                >
                                  {period.name}
                                </Button>
                              </li>
                            ))}
                          </ul>
                        </TaskFold>
                      )}
                      {files.length > 0 && (
                        <TaskFold
                          label={t("web.goalOutlines.live.filesLabel")}
                          count={files.length}
                        >
                          <ul className={local.foldList}>
                            {files.map(({ key, name, thing }) => (
                              <li key={key}>
                                <Button
                                  variant="ghost"
                                  size={phone ? "touch" : "md"}
                                  onClick={() => {
                                    openThing(view, thing, open);
                                  }}
                                >
                                  {name}
                                </Button>
                              </li>
                            ))}
                          </ul>
                        </TaskFold>
                      )}
                    </>
                  ) : undefined;
                  return (
                    <GoalOutline
                      label={t("web.goalOutlines.live.goalOutlineLabel")}
                      atEarlier={earlier}
                      phone={phone}
                      lead={
                        !handoff ? (
                          <div
                            className={
                              phone
                                ? local.phoneRequest
                                : local.outlineRequestViewport
                            }
                          >
                            {bar}
                          </div>
                        ) : undefined
                      }
                      next={
                        steps[0]
                          ? t("web.goalOutlines.live.nextStep", {
                              step: steps[0].title,
                            })
                          : undefined
                      }
                      now={
                        current && !scene.ended
                          ? {
                              id: current.id,
                              title: current.name,
                              age: current.dates,
                              failed: currentFailed,
                              defaultOpen: urgentNow,
                              body: (
                                <NowCard
                                  view={view}
                                  chapter={current}
                                  open={open}
                                  rowsVisible={short ? 2 : 3}
                                  outline
                                  bare
                                />
                              ),
                            }
                          : undefined
                      }
                      done={past.map((chapter) => ({
                        id: chapter.id,
                        title: chapter.name,
                        age: chapter.dates,
                        failed:
                          chapter.hasFailure ||
                          (chapter.tasksFailed ?? 0) > 0 ||
                          chapter.things.some(
                            (thing) =>
                              thing.kind === "stopped" ||
                              (thing.kind === "checked" &&
                                thing.state === "failed"),
                          ),
                        body: (
                          <ChapterRecords
                            chapter={chapter}
                            view={view}
                            open={open}
                          />
                        ),
                      }))}
                      folds={folds}
                      empty={
                        scene.chapters.length === 0
                          ? t(
                              roadScene.unassigned
                                ? "web.goalOutlines.live.noAgent"
                                : "web.goalOutlines.live.noChapters",
                            )
                          : undefined
                      }
                    />
                  );
                })()}
              </div>
            ) : (
              <GoalRoadCanvas
                key={`${scene.id}:${String(address.version ?? "live")}`}
                scene={roadScene}
                actor={actors[scene.agent] ?? { name: scene.agent }}
                actors={actors}
                level={address.zoom}
                shortcuts={shortcuts}
                trackVisits={isReleased("seen_state", navigation.released)}
                chapterId={address.chapterId}
                onLevel={(zoom) => {
                  onAddressChange((current) => ({ ...current, zoom }));
                }}
                onChapter={(chapterId) => {
                  onAddressChange((current) => ({ ...current, chapterId }));
                }}
                open={open}
                openEarlier={() => {
                  setEarlier(true);
                  setMode("outline");
                }}
                selection={visibleSelection}
                phone={phone}
                overlay={!!selected}
                paused={paused}
                requestBar={
                  <div className={local.outlineRequestViewport}>{bar}</div>
                }
                playback={
                  (!isReleased("seen_state", navigation.released) ||
                    catchUpData) &&
                  playback?.event === "catch-up"
                    ? undefined
                    : playback
                }
                renderNow={(chapter, rowsVisible, layout) => (
                  <NowCard
                    view={view}
                    chapter={chapter}
                    open={open}
                    rowsVisible={rowsVisible}
                    canvas={layout}
                  />
                )}
                renderDetail={(chapter, availableHeight, style) => (
                  <DetailSheet
                    chapter={chapter}
                    view={view}
                    open={open}
                    turn={(chapterId) => {
                      if (
                        standing &&
                        !roadScene.chapters.some(({ id }) => id === chapterId)
                      )
                        open({ kind: "chapter", id: chapterId });
                      else
                        onAddressChange((current) => ({
                          ...current,
                          chapterId,
                        }));
                    }}
                    style={style}
                    availableHeight={availableHeight}
                  />
                )}
              />
            )}
            {standing && standing.earlierPeriods.length > 0 && (
              <div className={local.historyLink}>
                <Button
                  variant="ghost"
                  size="page-action"
                  onClick={() => {
                    open({ kind: "history" });
                  }}
                >
                  {t("web.goalOutlines.history.earlierPeriods", {
                    count: standing.earlierPeriods.length,
                  })}
                </Button>
              </div>
            )}
            {selected && !phone && (
              <div data-canvas-overlay className={local.overlay}>
                <Opened
                  key={readerScope}
                  view={view}
                  target={selected}
                  close={close}
                  open={open}
                  returnFocus={returnFocus}
                />
              </div>
            )}
            {phone && (
              <OverlayPresence
                key={readerScope}
                selection={selected}
                canShow={canOpen}
                selectionKey={
                  selected
                    ? viewStateKey(
                        selected.kind,
                        "id" in selected ? selected.id : undefined,
                      )
                    : undefined
                }
              >
                {(shown, lifecycle) => (
                  <div>
                    <LiveViewActors value={actors}>
                      <Opened
                        view={{
                          ...view,
                          initialSuggestion:
                            initialSuggestion ||
                            ("id" in shown && shown.id === suggestTarget),
                          ...(shown.kind === "request"
                            ? { openRequest: requestFor(shown.id) }
                            : undefined),
                        }}
                        target={shown}
                        close={close}
                        open={open}
                        returnFocus={returnFocus}
                        lifecycle={lifecycle}
                      />
                    </LiveViewActors>
                  </div>
                )}
              </OverlayPresence>
            )}
            {incomingReceipt && !selected && (
              <VisuallyHidden role="status">
                {receiptText(t, formats, incomingReceipt)}
              </VisuallyHidden>
            )}
          </div>
        </>
      )}
    </GoalViewSurface>
  );
}
