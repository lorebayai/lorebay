"use client";

import { personFirstName } from "@lorebay/ui/person-initials";
import { Notice } from "@lorebay/ui/notice";

import { useTranslations } from "#translator";
import { ConfirmDialogPresence } from "../../../../shell/confirm-dialog-presence";

import { FrameWebBase } from "../../../../shell/app-frame";
import {
  allowedRouteHref,
  followRouteLink,
  sceneRouteHref,
  sceneScopeKey,
} from "../../../../shell/route-navigation";
import { AddressStateView } from "../../../../shell/not-found/address-state-view";
import { Button } from "@lorebay/ui/button";
import { CopyButton } from "@lorebay/ui/copy-button";
import { ManualCopy } from "@lorebay/ui/manual-copy";
import { isTextRead, ReadFirstButton, TextEnd } from "@lorebay/ui/read-first";
import { TaskFold } from "../tasks-list/task-fold";
import { FactList } from "@lorebay/ui/fact-list";
import { FileThumbnail } from "@lorebay/ui/file-thumbnail";
import { Icon } from "@lorebay/ui/icon";
import { Group, Modal, Row } from "@lorebay/ui/space-list";
import { FileText } from "lucide-react";
import { StateChip } from "@lorebay/ui/state-chip";
import { StatusLine } from "@lorebay/ui/status-line";
import { OutcomeLine } from "@lorebay/ui/outcome-line";
import { SidePanelActions } from "@lorebay/ui/side-panel";
import { WaitingCard } from "@lorebay/ui/waiting-card";
import {
  useContext,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { stylesFor } from "../tasks-list/task-appearance";
import {
  useDecisionCapture,
  type DecisionCapture,
} from "../../requests/step-up/step-up-view";
import { ApprovalStepUp } from "./approval";
import { CompactVerdictEffect, Foot, ReviewEvidence } from "./decision";
import { CancelTaskDialog } from "./decision-dialogs";
import { MissingTask, useServerMarkup } from "./edges";
import { LoadingTask } from "./task-loading";
import { TaskActors, TaskNavigation, Mark } from "./frame";
import { PriorVerdict } from "./prior-verdict";
import { projectTaskFile, taskSourceHref } from "./files-model";
import { TaskBody } from "./task-body";
import { Facts } from "./task-facts";
import { Header, PhoneHeaderRow, PhoneTaskNotices } from "./task-header";
import {
  approvalReadKey,
  ApprovalReceipt,
  QuestionFallback,
  ReadOnlyRequestDrafts,
  ReadOnlyTaskRequestDetail,
  TaskApprovalEvidence,
  TaskQuestionAnswerStatus,
  TaskRequestPager,
} from "./task-request-controls";
import { PhoneAskHeader, PhoneTaskScreen } from "./phone-task-screen";
import {
  AcceptanceAuthorityNotice,
  AskSponsor,
  currentAction,
  decisionReceipt,
  DeliveredActs,
  DesktopQuestionCard,
  NoReviewerNotice,
  PhoneDecisionSheet,
  readOnlyRequest,
  WaitingDock,
  ReviewDock,
  ReviewStrip,
  Side,
} from "./task-waiting";
import { usePressHold } from "../../requests/use-press-hold";
import { isAskForReader } from "./model";
import { ReviewSheet } from "./review-sheet";
import { ReadOnlyCheckDrafts } from "./tested-popover";
import { DetailsDrawer } from "./details-drawer";
import { FileCard } from "./file-card";
import { isWaitingResultReview, isWordsResultReview } from "./result-page";
import { SeeDetailsLine } from "./task-sheet";
import { isResultPage, showsReviewDock } from "./review-bar";
import {
  useTask,
  useTaskRequestDrafts,
  type TaskPageViewProps,
} from "./use-task";
import { failureReporter } from "./views";
import css from "./page.module.css";

export type { TaskPageViewProps } from "./use-task";

export function TaskPageView(props: TaskPageViewProps) {
  const frameBase = useContext(FrameWebBase);
  const paymentCapture = useDecisionCapture();
  const base = props.webBase ?? frameBase;
  const { navigation, taskId, taskKey, spaceId, scene } = props;
  const scope = { ...props, webBase: base };
  const taskHref = sceneRouteHref(base, scope, "task", taskKey);
  const href = (address?: string) =>
    allowedRouteHref(base, navigation, address, undefined, { spaceId });
  const backHref = href(props.backHref);
  const back = sceneRouteHref(base, scope, "tasks") ? props.onBack : undefined;
  if (
    !taskHref ||
    !taskId ||
    scene.id !== taskId ||
    scene.key !== taskKey ||
    scene.spaceId !== spaceId
  )
    return (
      <AddressStateView
        state="no-access"
        phone={props.device === "phone"}
        onBack={back}
      />
    );
  const ask =
    scene.ask?.taskId === taskId && scene.ask.spaceId === spaceId
      ? scene.ask
      : undefined;
  return (
    <FrameWebBase.Provider value={base}>
      <TaskNavigation.Provider value={scope}>
        <TaskActors value={props.actors ?? {}}>
          <TaskPage
            key={sceneScopeKey(scope, taskId)}
            paymentCapture={paymentCapture}
            props={{
              ...scope,
              scene: { ...scene, ask },
              content: {
                ...props.content,
                now: props.content.now && {
                  ...props.content.now,
                  drafts: props.content.now.drafts?.flatMap((draft) => {
                    if (draft.url !== undefined)
                      return [
                        {
                          ...draft,
                          href: undefined,
                          url: taskSourceHref(scope, draft.url),
                        },
                      ];
                    if (draft.href === undefined) return [draft];
                    const address = allowedRouteHref(
                      base,
                      navigation,
                      draft.href,
                      ["file", "file_link", "goal_check_file"],
                      { spaceId },
                    );
                    if (address) return [{ ...draft, href: address }];
                    const files = allowedRouteHref(
                      base,
                      navigation,
                      draft.href,
                      "files",
                      {
                        spaceId,
                        params: {
                          namespace: scope.namespace,
                          space: scope.spaceSlug,
                        },
                      },
                    );
                    if (!files) return [];
                    const pathAndQuery = files.split("#", 1)[0] ?? "";
                    const queryStart = pathAndQuery.indexOf("?");
                    if (queryStart < 0) return [];
                    const keys = new URLSearchParams(
                      pathAndQuery.slice(queryStart + 1),
                    ).getAll("task");
                    return keys.length === 1 && keys[0] === taskKey
                      ? [{ ...draft, href: files }]
                      : [];
                  }),
                },
              },
              files: props.files.flatMap((file) => {
                const projected = projectTaskFile(file, scope);
                return projected ? [projected] : [];
              }),
              taskHref: props.taskHref
                ? allowedRouteHref(base, navigation, props.taskHref, "task", {
                    spaceId,
                    params: { key: taskKey },
                  })
                : undefined,
              shortLink: allowedRouteHref(
                base,
                navigation,
                props.shortLink,
                "task_link",
                { spaceId },
              ),
              planSheetHref: href(props.planSheetHref),
              deliverable: props.deliverable && {
                ...props.deliverable,
                href: href(props.deliverable.href),
              },
              backHref,
              onBack: back,
              navigate: (target) => {
                const next = href(target);
                if (next) (navigation.onNavigate ?? props.navigate)(next);
              },
            }}
          />
        </TaskActors>
      </TaskNavigation.Provider>
    </FrameWebBase.Provider>
  );
}

function TaskPage({
  props,
  paymentCapture,
}: {
  props: TaskPageViewProps;
  paymentCapture: DecisionCapture;
}) {
  const requestDrafts = useTaskRequestDrafts(
    props.spaceId,
    props.taskId,
    props.readOnly,
  );
  const view = useTask(props, paymentCapture, requestDrafts);
  const t = useTranslations();
  const reviewDockActive = showsReviewDock(view);
  const { phone, scene, setTight } = view;
  const serverMarkup = useServerMarkup();
  const page = useRef<HTMLElement>(null);
  const restoreVersionFocus = useRef(false);
  const versionPage = view.versionPage;
  const retryVersion = () => {
    restoreVersionFocus.current = true;
    versionPage?.onRetry();
  };
  useLayoutEffect(() => {
    if (
      !restoreVersionFocus.current ||
      versionPage?.loading !== undefined ||
      (versionPage?.unavailable && !versionPage.error)
    )
      return;
    restoreVersionFocus.current = false;
    const root = page.current;
    const target =
      root?.querySelector<HTMLElement>(
        "[data-result-version]:not([disabled])",
      ) ??
      root?.querySelector<HTMLElement>("[data-task-status]") ??
      root?.querySelector<HTMLElement>("[data-task-heading]");
    target?.focus({ preventScroll: true });
  }, [versionPage?.loading, versionPage?.unavailable, versionPage?.error]);
  const foot = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    view.bindRoot(page.current);
  });
  const panel = view.layout === "panel" && !phone;
  const phoneSheet = phone && view.layout === "sheet";
  const phoneFull = phone && !phoneSheet && !view.onCloseFocus;
  const [declineSheet, setDeclineSheet] = useState(false);
  const [checkOpen, setCheckOpen] = useState(false);
  const approvalTooSoon = usePressHold(view.decisionAsk?.id ?? "");
  const phoneQuestionUndoRef = useRef<HTMLButtonElement>(null);
  const phoneQuestionReceiptRef = useRef<HTMLSpanElement>(null);
  const phoneQuestionOptionsRef = useRef<HTMLDivElement>(null);
  const phoneQuestionShouldFocus = useRef(false);
  useEffect(() => {
    if (!phoneQuestionShouldFocus.current || view.requestPending) return;
    phoneQuestionShouldFocus.current = false;
    if (view.requestError && !view.answerRecord) return;
    if (view.answerRecord) {
      if (view.undoable && phoneQuestionUndoRef.current) {
        phoneQuestionUndoRef.current.focus({ preventScroll: true });
      } else {
        phoneQuestionReceiptRef.current?.focus({ preventScroll: true });
      }
    } else {
      phoneQuestionOptionsRef.current
        ?.querySelector("button")
        ?.focus({ preventScroll: true });
    }
  }, [
    view.answerRecord,
    view.undoable,
    view.requestError,
    view.requestPending,
  ]);
  const [manualReturn, setManualReturn] = useState<string>();
  const [manualReturnAttempt, setManualReturnAttempt] = useState(0);
  const [wide, setWide] = useState(false);
  const wasFocused = useRef(view.stepUp);

  useLayoutEffect(() => {
    if (wasFocused.current && !view.stepUp) {
      const target =
        page.current?.querySelector<HTMLElement>(
          "[data-approval-approve]:not([disabled])",
        ) ??
        (phone
          ? page.current?.querySelector<HTMLElement>(
              "[data-decision-dock-button]",
            )
          : null) ??
        page.current?.querySelector<HTMLElement>("[data-task-status]") ??
        page.current?.querySelector<HTMLElement>("[data-task-heading]");
      target?.focus({ preventScroll: true });
    }
    wasFocused.current = view.stepUp;
  }, [phone, view.stepUp]);

  useLayoutEffect(() => {
    const element = page.current;
    if (!element || panel) return;
    const measure = () => {
      setTight(element.clientWidth < 780);
      setWide(element.clientWidth >= 1000);
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => {
      observer.disconnect();
    };
  }, [setTight, panel, view.availability, view.stepUp]);

  useLayoutEffect(() => {
    const pageEl = page.current;
    const footEl = foot.current;
    if (!pageEl || !footEl) return;
    const measure = () => {
      const top = footEl.getBoundingClientRect().top;
      const stuck =
        getComputedStyle(footEl).position === "sticky" &&
        Array.from(pageEl.children).some(
          (child) =>
            child !== footEl &&
            getComputedStyle(child).position !== "fixed" &&
            child.getBoundingClientRect().bottom > top + 2,
        );
      footEl.toggleAttribute("data-fade-above", stuck);
    };
    measure();
    const sizes = new ResizeObserver(measure);
    sizes.observe(pageEl);
    sizes.observe(footEl);
    for (const child of Array.from(pageEl.children)) {
      if (child !== footEl) sizes.observe(child);
    }
    window.addEventListener("resize", measure, { passive: true });
    window.addEventListener("scroll", measure, { passive: true });
    document.addEventListener("scroll", measure, {
      capture: true,
      passive: true,
    });
    return () => {
      sizes.disconnect();
      window.removeEventListener("resize", measure);
      window.removeEventListener("scroll", measure);
      document.removeEventListener("scroll", measure, true);
    };
  }, [
    panel,
    phone,
    scene,
    view.availability,
    view.historyRequest,
    view.stepUp,
    view.tight,
    view.verdict,
  ]);

  useLayoutEffect(() => {
    const pageEl = page.current;
    if (!pageEl) return;
    const dockEl = pageEl.querySelector<HTMLElement>("#task-review-dock");
    if (!dockEl) {
      pageEl.style.removeProperty("--task-review-dock-height");
      return;
    }
    const measure = () => {
      pageEl.style.setProperty(
        "--task-review-dock-height",
        `${String(dockEl.getBoundingClientRect().height)}px`,
      );
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(dockEl);
    return () => {
      observer.disconnect();
      pageEl.style.removeProperty("--task-review-dock-height");
    };
  }, [phone, view.historyRequest, reviewDockActive]);

  useLayoutEffect(() => {
    if (!view.decidedNow) return;
    const target =
      page.current?.querySelector<HTMLElement>("[data-decision-receipt]") ??
      page.current?.querySelector<HTMLElement>("[data-task-status]") ??
      page.current?.querySelector<HTMLElement>("[data-task-heading]");
    target?.focus({ preventScroll: true });
  }, [view.decidedNow, view.verdict]);

  useEffect(() => {
    if (!view.reviewer && !view.cancelReason) return;
    const frame = requestAnimationFrame(() =>
      (
        page.current?.querySelector<HTMLElement>("[data-task-status]") ??
        page.current?.querySelector<HTMLElement>("[data-task-heading]")
      )?.focus({ preventScroll: true }),
    );
    return () => {
      cancelAnimationFrame(frame);
    };
  }, [view.reviewer, view.cancelReason]);

  if (view.resultComments?.unavailableLink) {
    return (
      <AddressStateView
        state="unknown"
        phone={phone}
        onBack={
          view.onBack ??
          (view.backHref
            ? () => {
                view.navigate(view.backHref ?? "");
              }
            : undefined)
        }
      />
    );
  }
  if (versionPage?.unavailable && versionPage.error) {
    return (
      <article
        ref={page}
        className={panel ? css.panelBody : css.page}
        data-single=""
        data-phone={phone || undefined}
        data-page-column={view.layout === "page" ? "task-result" : undefined}
      >
        <PhoneHeaderRow view={view} />
        {phoneFull ? (
          <PhoneTaskNotices view={view} onRetryVersion={retryVersion} />
        ) : (
          <Header
            view={view}
            level={view.layout === "page" ? 1 : 2}
            onRetryVersion={retryVersion}
          />
        )}
        {phone && (
          <Button
            className={css.versionRetry}
            variant="primary"
            size="touch"
            onClick={retryVersion}
          >
            {t("web.tasks.retry")}
          </Button>
        )}
      </article>
    );
  }
  if (view.availability === "loading" || versionPage?.unavailable)
    return (
      <LoadingTask
        phone={phone}
        tight={view.tight}
        page={view.layout === "page"}
        pageRef={page}
      />
    );
  if (view.availability === "not-found" || view.availability === "no-access")
    return <MissingTask view={view} />;
  if (view.stepUp && view.approvalStepUp) return <ApprovalStepUp view={view} />;
  const notMeNotice = !view.detailsOpen && view.notMeError && (
    <Notice tone="danger" role="alert">
      {view.notMeError}
    </Notice>
  );
  const handleDecisionOpenChange = (nextOpen: boolean) => {
    if (!nextOpen) setDeclineSheet(false);
    view.openDecision(nextOpen);
  };
  const action = currentAction(view, t, {
    initialDeclining: declineSheet,
    onLeave: () => {
      handleDecisionOpenChange(false);
    },
  });
  const receipt = view.historyRequest ? undefined : decisionReceipt(view);
  const readOnlyWaiting = !receipt ? readOnlyRequest(view, t) : undefined;
  const readOnlyPanelWaiting =
    !view.decisionAsk &&
    !receipt &&
    (view.scene.ask?.kind === "answer" || view.scene.ask?.kind === "approval")
      ? readOnlyWaiting
      : undefined;
  const waiting = action ?? readOnlyWaiting;
  const safeRequestPager = view.requestPager
    ? {
        ...view.requestPager,
        onPrevious: () => {
          setDeclineSheet(false);
          view.requestPager?.onPrevious();
        },
        onNext: () => {
          setDeclineSheet(false);
          view.requestPager?.onNext();
        },
      }
    : undefined;
  const pager =
    waiting && safeRequestPager ? (
      <TaskRequestPager {...safeRequestPager} phone={phone} />
    ) : undefined;
  const retry = scene.kind === "failed" &&
    view.content.failed &&
    view.canAct &&
    view.onAskSponsor &&
    !view.isSponsor &&
    !view.historyRequest && (
      <AskSponsor
        key={scene.key}
        view={view}
        topic="retry"
        label={t("web.tasks.taskPage.askSponsorToRetry", {
          sponsor: personFirstName(scene.sponsor),
        })}
      />
    );
  const result = scene.kind === "result";
  const delivered = scene.kind === "delivered";
  const resultPage = isResultPage(view);
  const wordsReview = isWordsResultReview(view);
  const hideChromeForCheck = wordsReview && checkOpen;
  const activeAskId = scene.ask?.id;
  const activeKey = scene.ask?.requestKey;
  const urgentFacts = !view.historyRequest
    ? view.scene.facts.filter(
        ({ id, value, figure }) =>
          (id.startsWith("wait-") || figure === "off") &&
          (!activeAskId || id !== `wait-${activeAskId}`) &&
          (!activeKey || !value.includes(activeKey)),
      )
    : [];
  const claimDock =
    phone && !waiting && !receipt ? props.claimOffer : undefined;
  const offerFollowup = !view.historyRequest && (
    <>
      {props.offerConnect}
      {props.claimOffer && !claimDock && (
        <WaitingCard action={props.claimOffer} />
      )}
    </>
  );
  const phoneFactsFirst = !result || Boolean(scene.noReviewerReason);
  const phoneFacts = phone && !wordsReview && (
    <div className={css.phoneFacts}>
      <NoReviewerNotice view={view} />
      <DeliveredActs view={view} />
      <AcceptanceAuthorityNotice view={view} />
      {urgentFacts.length > 0 && (
        <Facts
          view={{
            ...view,
            scene: {
              ...view.scene,
              facts: urgentFacts,
            },
          }}
        />
      )}
      {offerFollowup}
    </div>
  );
  const cancel = (
    <ConfirmDialogPresence
      selection={view.mode === "cancel" ? scene : undefined}
      presentation={phone ? "sheet" : "dialog"}
    >
      {(scene, presence) => (
        <CancelTaskDialog
          presence={presence}
          focusRoot={page}
          phone={phone}
          agent={scene.agent}
          harness={scene.harness}
          sponsor={scene.sponsor}
          personIsAgentSponsor={scene.personIsAgentSponsor}
          sponsorIsViewer={view.isSponsor}
          pending={view.cancelPending}
          error={view.cancelError}
          refused={view.cancelRefused}
          readOnly={view.readOnly || !view.canCancelTask}
          onCancel={() => {
            view.setMode("ask");
          }}
          onConfirm={view.cancel}
        />
      )}
    </ConfirmDialogPresence>
  );
  if (props.embedded) {
    const chip = scene.status && stylesFor[scene.status];
    const tone = chip?.statusTone === "quiet" ? "neutral" : chip?.statusTone;
    const { deliverable } = props;
    const canceled = view.content.canceled;
    const planned = view.content.planned;
    const failed = view.content.failed;
    const returned = scene.status === "returned";
    const waiting =
      scene.kind === "failed" || returned
        ? undefined
        : (action ?? (receipt ? undefined : readOnlyRequest(view, t)));
    const earlier = view.earlierVerdicts.filter(
      ({ version }) => version <= view.version,
    );
    const recordedReason = view.verdict ? undefined : view.verdictReason;
    const previewed = view.files.find(({ id }) => id === view.previewFile);
    const reporter =
      scene.kind === "failed" ? failureReporter(scene, failed) : null;
    const status =
      returned && scene.statusBy && !recordedReason
        ? t("web.tasks.taskReview.returnedVersionShort", {
            who: personFirstName(scene.statusBy),
            version: view.version,
          })
        : reporter
          ? t("web.tasks.taskPage.reportsItFailed", {
              reporter,
              why: scene.why,
            })
          : recordedReason && !returned
            ? `${scene.why} · ${recordedReason}`
            : scene.why;
    const effects =
      scene.kind === "canceled" && canceled
        ? [
            ...(canceled.why
              ? [
                  {
                    label: t("web.tasks.taskPage.reasonLabel"),
                    value: canceled.why,
                  },
                ]
              : []),
            ...(canceled.replacement
              ? [
                  {
                    label: t("web.tasks.taskPage.supersededByLabel"),
                    value: canceled.replacement.label,
                    detail: canceled.replacement.state,
                  },
                ]
              : []),
            ...(canceled.partial
              ? [
                  {
                    label: t("web.tasks.taskPage.partialResultLabel"),
                    value: canceled.partial,
                  },
                ]
              : []),
            ...(canceled.sideEffect
              ? [
                  {
                    label: t("web.tasks.taskPage.sideEffectsLabel"),
                    value: canceled.sideEffect,
                  },
                ]
              : []),
          ]
        : scene.kind === "failed" && failed
          ? [
              {
                label: t("web.tasks.taskPage.triedLabel"),
                value: failed.tried,
              },
              {
                label: t("web.tasks.taskPage.needsLabel"),
                value: failed.needs,
              },
              {
                label: t("web.tasks.taskPage.nextStepLabel"),
                value: failed.next,
              },
            ].filter(({ value }) => value)
          : scene.kind === "planned" && planned?.brief
            ? [
                {
                  label: t("web.tasks.taskPage.briefLabel"),
                  value: planned.brief,
                },
              ]
            : [];
    return (
      <article
        ref={page}
        className={css.embedded}
        data-phone={phone || undefined}
      >
        {notMeNotice}
        {props.embedded === "board" ? (
          <StatusLine
            icon={chip?.glyph}
            word={scene.word}
            tone={tone}
            reason={status}
          />
        ) : (
          <p className={css.embeddedStatus}>
            <span className={css.embeddedStatusMark}>
              <StateChip appearance="plain" tone={tone}>
                {chip && (
                  <>
                    <Icon
                      icon={chip.glyph}
                      className={css.embeddedStatusGlyph}
                    />{" "}
                  </>
                )}
                {scene.word}
              </StateChip>
            </span>
            {status && <> {status}</>}
          </p>
        )}
        {scene.kind === "delivered" &&
          view.verdictConflict?.kind === "already_decided" && (
            <OutcomeLine
              outcome={{
                kind: "refused",
                message: view.verdictConflict.message,
              }}
            />
          )}
        {scene.kind === "result" &&
          view.content.delivered &&
          scene.headline && (
            <div className={css.deliveredSummary}>
              <p className={css.deliveredHeadline}>{scene.headline}</p>
              {!waiting && !returned && <ReviewEvidence view={view} />}
            </div>
          )}
        <WaitingCard
          action={waiting}
          pager={pager}
          receipt={
            returned
              ? undefined
              : canceled?.at !== undefined
                ? { text: t("web.tasks.taskPage.canceledTaskReceipt") }
                : receipt
          }
        />
        {scene.kind === "now" &&
          view.canAct &&
          view.isSponsor &&
          scene.status === "working" && (
            <p className={css.embeddedHint}>
              {t.rich("web.tasks.taskPage.stoppingInOwnChat", {
                agent: scene.agent,
                bdi: (chunks) => <bdi>{chunks}</bdi>,
              })}
            </p>
          )}
        {returned && (
          <div className={css.returnedSummary}>
            <div className={css.returnedActions}>
              <p className={css.embeddedHint}>{recordedReason ?? scene.why}</p>
              {props.returnedPrompt && (
                <>
                  <CopyButton
                    {...props.returnedPrompt}
                    persistFailure
                    failureAnnouncement=""
                    variant="secondary"
                    size={view.buttonSize}
                    onResult={(result) => {
                      if (result === "failed")
                        setManualReturnAttempt((attempt) => attempt + 1);
                      setManualReturn(
                        result === "failed"
                          ? props.returnedPrompt?.text
                          : undefined,
                      );
                    }}
                  />
                  {manualReturn === props.returnedPrompt.text && (
                    <ManualCopy
                      key={manualReturnAttempt}
                      label={t(
                        "web.tasks.taskPage.nextAttemptPromptCopyFallback",
                      )}
                      value={manualReturn}
                      hideFailurePrefix
                    />
                  )}
                </>
              )}
            </div>
            <div>
              <ReviewEvidence view={view} inline />
              {view.canDecideResult && <CompactVerdictEffect scene={scene} />}
            </div>
          </div>
        )}
        {earlier.length > 0 && (
          <TaskFold
            label={t("web.tasks.taskReview.earlierVerdicts")}
            count={earlier.length}
          >
            {earlier.map((record) => (
              <PriorVerdict
                key={record.id ?? record.version}
                record={record}
                buttonSize={view.buttonSize}
                onNotMe={
                  view.pendingVerdict
                    ? undefined
                    : view.takeBackVerdict(record.id)
                }
                notMePending={view.pendingTakeBackVerdictId === record.id}
              />
            ))}
          </TaskFold>
        )}
        {effects.length > 0 && (
          <div className={css.compactFacts}>
            <FactList facts={effects} variant="detail" phone={phone} />
          </div>
        )}
        {delivered && (
          <div className={css.deliveredSummary}>
            {scene.headline && (
              <p className={css.deliveredHeadline}>{scene.headline}</p>
            )}
            <div>
              <ReviewEvidence view={view} />
              {(view.canDecideResult || view.canRequestReview) && (
                <CompactVerdictEffect scene={scene} />
              )}
            </div>
          </div>
        )}
        {(!view.historyRequest || deliverable) && (
          <div>
            {!view.historyRequest && <Facts view={view} compact />}
            {deliverable && (
              <Group title={t("web.tasks.taskPage.deliverableHeading")}>
                <Row
                  title={deliverable.title}
                  reason={deliverable.summary}
                  leading={
                    deliverable.cover ? (
                      <FileThumbnail
                        preview={{ kind: "cover", file: { kind: "document" } }}
                        size="xs"
                      />
                    ) : (
                      <Icon icon={FileText} />
                    )
                  }
                  onOpen={
                    deliverable.href
                      ? () => {
                          if (deliverable.href) view.navigate(deliverable.href);
                        }
                      : undefined
                  }
                />
              </Group>
            )}
          </div>
        )}
        {previewed && (
          <Modal
            phone={phone}
            title={previewed.filename ?? previewed.title}
            scrollBody
            onClose={view.closeFilePreview}
          >
            <FileCard file={previewed} phone={phone} />
          </Modal>
        )}
        {cancel}
      </article>
    );
  }
  if (panel) {
    const panelReview =
      resultPage &&
      !view.historyRequest &&
      view.canDecideResult &&
      view.decisionAsk?.kind === "verdict" &&
      !view.compareOpen;
    const panelFailedCard =
      scene.kind === "failed" &&
      Boolean(view.content.failed?.failure) &&
      view.decisionAsk?.kind === "prompt" &&
      Boolean(view.decisionAsk.prompt);
    const pinnedActions =
      panelReview ||
      (panelFailedCard &&
        !receipt &&
        !view.taskConflictNotice) ? undefined : !view.historyRequest &&
        (view.decisionAsk ||
          receipt ||
          view.taskConflictNotice ||
          Boolean(readOnlyPanelWaiting)) ? (
        <Foot view={view} />
      ) : (
        retry
      );
    return (
      <article ref={page} className={css.panelBody} data-task-panel="">
        <PhoneHeaderRow view={view} />
        <Header view={view} level={2} />
        {props.spaceBanner}
        {notMeNotice}
        <ReadOnlyRequestDrafts view={view} />
        <ReadOnlyCheckDrafts view={view} />
        {!view.historyRequest && resultPage && urgentFacts.length > 0 && (
          <Facts
            view={{
              ...view,
              scene: {
                ...view.scene,
                facts: urgentFacts,
              },
            }}
          />
        )}
        {!view.historyRequest &&
          view.stale &&
          !view.verdictDialog &&
          !view.reviewOpen &&
          view.decisionAsk?.kind !== "verdict" &&
          (view.latestVersion !== undefined ||
            view.verdictConflict?.kind === "version_changed") && (
            <Button
              className={css.latestVersion}
              variant="primary"
              size={view.buttonSize}
              onClick={view.latest}
            >
              {view.latestVersion === undefined
                ? t("web.tasks.taskReview.reviewLatestVersion")
                : t("web.tasks.taskReview.reviewVersion", {
                    version: view.latestVersion,
                  })}
            </Button>
          )}
        <TaskBody view={view} compact />
        {!view.historyRequest && (
          <>
            <NoReviewerNotice view={view} />
            <DeliveredActs view={view} />
            <AcceptanceAuthorityNotice view={view} />
            {!resultPage && <Facts view={view} />}
            {offerFollowup}
          </>
        )}
        {pinnedActions && <SidePanelActions main={pinnedActions} />}
        {cancel}
        <ReviewSheet view={view} />
      </article>
    );
  }

  const hasOfferFollowup =
    !view.historyRequest &&
    Boolean(props.offerConnect || (props.claimOffer && !claimDock));
  const desktopQuestionWaiting =
    !phone &&
    !view.historyRequest &&
    scene.kind === "now" &&
    view.decisionAsk?.kind === "answer" &&
    !hasOfferFollowup;
  const desktopFailedCard =
    !phone &&
    scene.kind === "failed" &&
    Boolean(view.content.failed?.failure) &&
    view.decisionAsk?.kind === "prompt" &&
    Boolean(view.decisionAsk.prompt) &&
    !hasOfferFollowup;
  const phoneQuestion =
    phoneFull && !view.historyRequest && view.decisionAsk?.kind === "answer";
  const phoneApproval =
    phoneFull && !view.historyRequest && view.decisionAsk?.kind === "approval";
  const phoneReadOnlyAsk =
    phoneFull &&
    !view.historyRequest &&
    !view.decisionAsk &&
    !receipt &&
    (scene.ask?.kind === "answer" || scene.ask?.kind === "approval");
  const phoneReviewWaiting =
    phoneFull &&
    !view.historyRequest &&
    isWaitingResultReview(view) &&
    (result || delivered);
  const phoneNoDock = phoneQuestion || phoneApproval || phoneReviewWaiting;
  const phoneDecisionOpen = view.showDecision && Boolean(waiting || receipt);
  const phoneDecisionBody = (() => {
    if (phoneQuestion && view.decisionAsk) {
      const ask = view.decisionAsk;
      const options = ask.options ?? [];
      const recommended = options.find((opt) => opt.recommended);
      const firstOption = recommended ?? options[0];
      const secondOption =
        ask.optionOnly && options.length === 2
          ? options.find((opt) => opt.id !== firstOption?.id)
          : undefined;
      const busy = view.requestPending;
      return (
        <PhoneTaskScreen
          align="start"
          inert={phoneDecisionOpen}
          center={
            <div className={css.phoneAsk}>
              {safeRequestPager && (
                <TaskRequestPager {...safeRequestPager} phone />
              )}
              <PhoneAskHeader
                name={ask.who}
                bareName={ask.bareName}
                harness={ask.harness}
                title={t("web.tasks.taskPage.phoneAsks", {
                  who: ask.name ?? ask.who,
                })}
                subtitle={
                  ask.blocking !== false
                    ? t("web.tasks.taskPage.phoneSpaceHoldsUp", {
                        space: scene.spaceName ?? scene.space,
                      })
                    : (scene.spaceName ?? scene.space)
                }
              />
              <h2 className={css.phoneQuestion}>{ask.title}</h2>
              {ask.note && (
                <p className={css.phoneNote} dir="auto">
                  {ask.note}
                </p>
              )}
              <QuestionFallback ask={ask} />
              <OutcomeLine
                outcome={
                  view.answerNote ??
                  (view.requestError
                    ? {
                        kind: view.requestOutcomeKind ?? "refused",
                        message: view.requestError,
                      }
                    : undefined)
                }
              />
            </div>
          }
          foot={
            <>
              <div
                ref={phoneQuestionOptionsRef}
                className={css.phoneFootActions}
              >
                {view.answerRecord ? (
                  <TaskQuestionAnswerStatus
                    view={view}
                    ask={ask}
                    undoRef={phoneQuestionUndoRef}
                    receiptRef={phoneQuestionReceiptRef}
                    onUndoStart={() => {
                      phoneQuestionShouldFocus.current = true;
                    }}
                  />
                ) : options.length > 0 && firstOption ? (
                  <>
                    {recommended && (
                      <span className={css.phoneRecommends}>
                        <Mark
                          name={ask.who}
                          bareName={ask.bareName}
                          harness={ask.harness}
                          size="sm"
                        />
                        <span>
                          {t("web.tasks.taskPage.phoneRecommends", {
                            who: ask.name ?? ask.who,
                          })}
                        </span>
                      </span>
                    )}
                    <Button
                      variant="primary"
                      size="touch"
                      disabled={busy}
                      onClick={() => {
                        if (busy) return;
                        phoneQuestionShouldFocus.current = true;
                        view.answer(ask, {
                          optionId: firstOption.id,
                          hold: true,
                        });
                      }}
                    >
                      {firstOption.label}
                    </Button>
                    {secondOption ? (
                      <Button
                        variant="secondary"
                        size="touch"
                        disabled={busy}
                        onClick={() => {
                          if (busy) return;
                          phoneQuestionShouldFocus.current = true;
                          view.answer(ask, {
                            optionId: secondOption.id,
                            hold: true,
                          });
                        }}
                      >
                        {secondOption.label}
                      </Button>
                    ) : options.length > 1 || !ask.optionOnly ? (
                      <Button
                        variant="secondary"
                        size="touch"
                        disabled={busy}
                        onClick={() => {
                          handleDecisionOpenChange(true);
                        }}
                      >
                        {t("web.tasks.taskPage.moreAnswers")}
                      </Button>
                    ) : null}
                  </>
                ) : (
                  <Button
                    variant="primary"
                    size="touch"
                    disabled={busy}
                    onClick={() => {
                      handleDecisionOpenChange(true);
                    }}
                  >
                    {ask.act}
                  </Button>
                )}
              </div>
              <SeeDetailsLine view={view} />
            </>
          }
        />
      );
    }
    if (phoneApproval && view.decisionAsk?.approval) {
      const ask = view.decisionAsk;
      const approval = view.decisionAsk.approval;
      const readKey = approvalReadKey(view, ask);
      const eligible = view.canApprovePayment || view.canAcceptFocusedPayment;
      const busy = view.requestPending;
      const subline = [approval.payee, approval.period]
        .filter(Boolean)
        .join(" · ");
      const hasFigure = Boolean(approval.amount && !approval.values?.length);
      return (
        <PhoneTaskScreen
          align="start"
          inert={phoneDecisionOpen}
          center={
            <div className={css.phoneAsk}>
              {safeRequestPager && (
                <TaskRequestPager {...safeRequestPager} phone />
              )}
              <PhoneAskHeader
                name={ask.who}
                bareName={ask.bareName}
                harness={ask.harness}
                title={t("web.tasks.taskPage.phoneAsksForApproval", {
                  who: ask.name ?? ask.who,
                })}
                subtitle={scene.spaceName ?? scene.space}
              />
              <h2 className={css.phoneQuestion}>{ask.title}</h2>
              {hasFigure ? (
                <div className={css.phoneFigure}>
                  <span className={css.phoneAmount}>{approval.amount}</span>
                  {subline && (
                    <span className={css.phoneFigureSub}>{subline}</span>
                  )}
                </div>
              ) : (
                <TaskApprovalEvidence
                  approval={approval}
                  meanwhile={ask.meanwhile}
                />
              )}
              {hasFigure &&
                (approval.effect || approval.gate || ask.meanwhile) && (
                  <p className={css.phoneEffect}>
                    {approval.effect}
                    {approval.gate && <span>{approval.gate}</span>}
                    {ask.meanwhile && <span>{ask.meanwhile}</span>}
                  </p>
                )}
              <TextEnd textKey={readKey} />
              <OutcomeLine
                outcome={
                  view.answerNote ??
                  (view.requestError
                    ? {
                        kind: view.requestOutcomeKind ?? "refused",
                        message: view.requestError,
                      }
                    : undefined)
                }
              />
            </div>
          }
          foot={
            <>
              {view.answerRecord ? (
                <ApprovalReceipt view={view} ask={ask} />
              ) : (
                <>
                  {view.approvalHandoff ? (
                    <Button
                      render={<a href={view.approvalHandoff} />}
                      onClick={(event) => {
                        if (view.approvalHandoff)
                          followRouteLink(
                            event,
                            view.approvalHandoff,
                            view.navigate,
                          );
                      }}
                      variant="primary"
                      size="touch"
                      data-approval-approve=""
                      data-main-action=""
                    >
                      {t("web.tasks.taskPage.continueToApproval")}
                    </Button>
                  ) : (
                    eligible && (
                      <ReadFirstButton
                        textKey={readKey}
                        variant="primary"
                        size="touch"
                        data-approval-approve=""
                        data-main-action=""
                        disabled={busy}
                        onClick={(event) => {
                          if (
                            busy ||
                            !isTextRead(readKey) ||
                            approvalTooSoon(event.detail > 0)
                          )
                            return;
                          if (view.canApprovePayment)
                            view.decidePayment("approve_request");
                          else view.setStepUp(true);
                        }}
                      >
                        {t("web.tasks.taskPage.approveAct")}
                      </ReadFirstButton>
                    )
                  )}
                  {view.canDeclinePayment && (
                    <Button
                      variant="secondary"
                      size="touch"
                      disabled={busy}
                      onClick={() => {
                        setDeclineSheet(true);
                        view.openDecision(true);
                      }}
                    >
                      {t("web.tasks.taskReview.declineAction")}
                    </Button>
                  )}
                </>
              )}
              <SeeDetailsLine view={view} />
            </>
          }
        />
      );
    }
    if (phoneReadOnlyAsk && scene.ask) {
      const ask = scene.ask;
      const forReader = isAskForReader(ask, scene.viewer);
      const first = personFirstName(ask.answerer ?? "") || undefined;
      const whoLine = forReader
        ? view.availability === "read-only"
          ? t("web.tasks.taskPage.readOnly")
          : t("web.tasks.taskPage.viewOnly")
        : first
          ? t("web.tasks.taskReview.waitingOnPerson", { name: first })
          : t("web.tasks.taskPage.waitingForDecision");
      return (
        <PhoneTaskScreen
          align="start"
          center={
            <div className={css.phoneAsk}>
              {safeRequestPager && (
                <TaskRequestPager {...safeRequestPager} phone />
              )}
              <PhoneAskHeader
                name={ask.who}
                bareName={ask.bareName}
                harness={ask.harness}
                title={ask.name ?? ask.who}
                subtitle={whoLine}
              />
              <h2 className={css.phoneQuestion}>{ask.title}</h2>
              <ReadOnlyTaskRequestDetail
                ask={ask}
                unavailableReason={view.unavailableReason}
                availability={view.availability}
                age={ask.age}
              />
            </div>
          }
          foot={<SeeDetailsLine view={view} />}
        />
      );
    }
    return null;
  })();
  const content = (
    <>
      {!hideChromeForCheck && <PhoneHeaderRow view={view} />}
      {!hideChromeForCheck &&
        (phoneFull ? (
          <PhoneTaskNotices view={view} onRetryVersion={retryVersion} />
        ) : (
          <Header view={view} />
        ))}
      {props.spaceBanner}
      {notMeNotice}
      <ReadOnlyRequestDrafts view={view} />
      <ReadOnlyCheckDrafts view={view} />
      {view.stale &&
        !wordsReview &&
        !view.verdictDialog &&
        !view.reviewOpen &&
        !(
          view.decisionAsk?.kind === "verdict" &&
          (!phone || view.showDecision)
        ) &&
        (view.latestVersion !== undefined ||
          view.verdictConflict?.kind === "version_changed") && (
          <Button
            className={css.latestVersion}
            variant="primary"
            size={view.buttonSize}
            onClick={view.latest}
          >
            {view.latestVersion === undefined
              ? t("web.tasks.taskReview.reviewLatestVersion")
              : t("web.tasks.taskReview.reviewVersion", {
                  version: view.latestVersion,
                })}
          </Button>
        )}
      {!phoneFull && phoneFactsFirst && !view.historyRequest && phoneFacts}
      {phoneDecisionBody ?? (
        <div className={css.bodyGrid}>
          {!phone &&
            resultPage &&
            !(wide && !view.historyRequest && !view.compareOpen) && (
              <ReviewStrip
                view={view}
                action={waiting}
                receipt={receipt}
                pager={pager}
                retry={retry}
              />
            )}
          {!phone &&
            !resultPage &&
            !desktopFailedCard &&
            !desktopQuestionWaiting &&
            !view.historyRequest && (
              <Side
                view={view}
                action={waiting}
                receipt={receipt}
                pager={pager}
                retry={
                  <>
                    {retry}
                    {offerFollowup}
                  </>
                }
              />
            )}
          <div className={css.main}>
            {desktopQuestionWaiting && (
              <DesktopQuestionCard view={view} pager={pager} />
            )}
            <TaskBody
              view={view}
              compact={view.layout === "panel"}
              wide={wide}
              phoneFull={phoneFull}
              questionWaiting={desktopQuestionWaiting}
              claimOffer={props.claimOffer}
              offerConnect={props.offerConnect}
              retry={retry}
              checkOpen={hideChromeForCheck}
              onCheckOpenChange={setCheckOpen}
              strip={
                !phone && resultPage ? (
                  <ReviewStrip
                    view={view}
                    action={waiting}
                    receipt={receipt}
                    pager={pager}
                    retry={retry}
                  />
                ) : undefined
              }
            />
          </div>
        </div>
      )}
      {!phoneFull &&
        phone &&
        !phoneFactsFirst &&
        !view.historyRequest &&
        phoneFacts}
    </>
  );
  const reviewDock =
    reviewDockActive && phoneSheet ? <ReviewDock view={view} /> : null;
  const dock = phoneSheet && !view.historyRequest && !reviewDock && (
    <WaitingDock
      view={view}
      action={waiting ?? claimDock}
      pager={pager}
      counted={Boolean(action)}
      receipt={receipt}
    />
  );
  const phoneSheetNode =
    phoneFull && !view.historyRequest && (waiting || receipt) ? (
      <PhoneDecisionSheet
        view={view}
        action={waiting}
        receipt={receipt}
        pager={pager}
        onOpenChange={handleDecisionOpenChange}
      />
    ) : null;
  const additionalActions = (
    <>
      {phone && !phoneFull && retry}
      {phone && view.taskConflictNotice && (
        <OutcomeLine
          outcome={{
            kind: view.requestOutcomeKind ?? "refused",
            message: view.taskConflictNotice,
          }}
        />
      )}
      {view.onCloseFocus && (waiting || receipt) && (
        <div className={css.decisionFooter}>
          <WaitingCard action={waiting} receipt={receipt} pager={pager} />
        </div>
      )}
      {phone &&
        !phoneFull &&
        view.tight &&
        !resultPage &&
        (action ||
          receipt ||
          view.taskConflictNotice ||
          Boolean(readOnlyPanelWaiting)) && (
          <div ref={foot} className={css.footBar} data-task-foot="">
            <Foot view={view} />
          </div>
        )}
    </>
  );
  return (
    <article
      ref={page}
      className={css.page}
      data-task-view=""
      data-phone-no-dock={phoneNoDock || undefined}
      data-review-dock={reviewDockActive || undefined}
      data-server-markup={serverMarkup || undefined}
      data-phone-header-pending={serverMarkup || undefined}
      data-tight={view.tight || undefined}
      data-phone={phone || undefined}
      data-phone-bleed={(phone && wordsReview) || undefined}
      data-words-review={wordsReview || undefined}
      data-sheet={phoneSheet || undefined}
      data-delivered={delivered || undefined}
      data-failed={scene.kind === "failed" || undefined}
      data-reading={(result && !view.historyRequest) || undefined}
      data-replaying={Boolean(view.historyRequest) || undefined}
      data-single={(resultPage && !phone) || undefined}
      data-page-column={
        view.layout === "page"
          ? wordsReview
            ? "task-review"
            : result || (resultPage && !phone)
              ? "task-result"
              : "task"
          : undefined
      }
      data-verdict-focus={Boolean(view.onCloseFocus) || undefined}
    >
      {phoneSheet ? (
        <>
          <div className={css.sheetScroll} data-task-sheet-scroll="">
            {content}
            {additionalActions}
          </div>
          {dock}
          {reviewDock}
        </>
      ) : (
        <>
          {content}
          {dock}
          {reviewDock}
          {additionalActions}
        </>
      )}
      {phoneSheetNode}
      {cancel}
      <ReviewSheet view={view} />
      {phone && (
        <DetailsDrawer
          view={view}
          extra={!view.historyRequest && offerFollowup}
        />
      )}
    </article>
  );
}
