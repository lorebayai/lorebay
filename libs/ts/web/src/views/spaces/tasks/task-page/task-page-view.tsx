"use client";

import { Notice } from "@lorebay/ui/notice";

import { useTranslations } from "#translator";
import { ConfirmDialogPresence } from "../../../../shell/confirm-dialog-presence";

import { FrameWebBase } from "../../../../shell/app-frame";
import {
  allowedRouteHref,
  sceneRouteHref,
  sceneScopeKey,
} from "../../../../shell/route-navigation";
import { AddressStateView } from "../../../../shell/not-found/address-state-view";
import { Button } from "@lorebay/ui/button";
import { CopyButton } from "@lorebay/ui/copy-button";
import { ManualCopy } from "@lorebay/ui/manual-copy";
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
import { Mark, TaskActors, TaskNavigation } from "./frame";
import { PriorVerdict } from "./prior-verdict";
import { projectTaskFile, taskSourceHref } from "./files-model";
import { TaskBody } from "./task-body";
import { Facts } from "./task-facts";
import { Header, PhoneHeaderRow } from "./task-header";
import {
  ReadOnlyRequestDrafts,
  TaskRequestPager,
} from "./task-request-controls";
import {
  AcceptanceAuthorityNotice,
  AskSponsor,
  currentAction,
  decisionReceipt,
  DeliveredActs,
  NoReviewerNotice,
  readOnlyRequest,
  WaitingDock,
  ReviewDock,
  ReviewStrip,
  Side,
} from "./task-waiting";
import { ReviewSheet } from "./review-sheet";
import { ReadOnlyCheckDrafts } from "./tested-popover";
import { DetailsDrawer } from "./details-drawer";
import { FileCard } from "./file-card";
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
      ) ?? root?.querySelector<HTMLElement>("[data-task-status]");
    target?.focus({ preventScroll: true });
  }, [versionPage?.loading, versionPage?.unavailable, versionPage?.error]);
  const foot = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    view.bindRoot(page.current);
  });
  const panel = view.layout === "panel" && !phone;
  const phoneSheet = phone && view.layout === "sheet";
  const [manualReturn, setManualReturn] = useState<string>();
  const [manualReturnAttempt, setManualReturnAttempt] = useState(0);
  const [wide, setWide] = useState(false);
  const wasFocused = useRef(view.stepUp);

  useLayoutEffect(() => {
    if (wasFocused.current && !view.stepUp) {
      const selector = phone
        ? "[data-decision-dock-button]"
        : "[data-approval-approve]:not([disabled])";
      const target =
        page.current?.querySelector<HTMLElement>(selector) ??
        page.current?.querySelector<HTMLElement>("[data-task-status]");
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
      page.current?.querySelector<HTMLElement>("[data-task-status]");
    target?.focus({ preventScroll: true });
  }, [view.decidedNow, view.verdict]);

  useEffect(() => {
    if (!view.reviewer && !view.cancelReason) return;
    const frame = requestAnimationFrame(() =>
      page.current
        ?.querySelector<HTMLElement>("[data-task-status]")
        ?.focus({ preventScroll: true }),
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
        data-page-column={view.layout === "page" ? "wide" : undefined}
      >
        <PhoneHeaderRow view={view} />
        <Header
          view={view}
          level={view.layout === "page" ? 1 : 2}
          onRetryVersion={retryVersion}
        />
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
  const action = currentAction(view, t);
  const receipt = view.historyRequest ? undefined : decisionReceipt(view);
  const readOnlyWaiting = !receipt ? readOnlyRequest(view, t) : undefined;
  const readOnlyPanelWaiting =
    !view.decisionAsk &&
    !receipt &&
    (view.scene.ask?.kind === "answer" || view.scene.ask?.kind === "approval")
      ? readOnlyWaiting
      : undefined;
  const waiting = action ?? readOnlyWaiting;
  const pager =
    waiting && view.requestPager ? (
      <TaskRequestPager {...view.requestPager} phone={phone} />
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
          sponsor: scene.sponsor.split(" ")[0] ?? scene.sponsor,
        })}
      />
    );
  const result = scene.kind === "result";
  const delivered = scene.kind === "delivered";
  const resultPage = isResultPage(view);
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
  const phoneFacts = phone && (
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
            who: scene.statusBy.split(" ")[0] ?? scene.statusBy,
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
                onNotMe={view.takeBackVerdict(record.id)}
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
    const pinnedActions = panelReview ? undefined : !view.historyRequest &&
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

  const phoneQuestion =
    phone &&
    !view.historyRequest &&
    !view.showDecision &&
    view.decisionAsk?.kind === "answer";
  const phoneApproval =
    phone &&
    !view.historyRequest &&
    !view.showDecision &&
    view.decisionAsk?.kind === "approval";
  const phoneMinimalTask =
    phone &&
    !view.historyRequest &&
    (scene.kind === "now" || scene.kind === "failed");
  const recommendedOption =
    view.decisionAsk?.options?.find((opt) => opt.recommended) ??
    view.decisionAsk?.options?.[0];
  const desktopFailedCard =
    !phone && scene.kind === "failed" && scene.ask?.kind === "prompt";
  const content = (
    <>
      <PhoneHeaderRow view={view} />
      <Header view={view} />
      {props.spaceBanner}
      {notMeNotice}
      <ReadOnlyRequestDrafts view={view} />
      <ReadOnlyCheckDrafts view={view} />
      {view.stale &&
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
      {!phoneMinimalTask &&
        !phoneQuestion &&
        !phoneApproval &&
        !(phone && resultPage) &&
        phoneFactsFirst &&
        !view.historyRequest &&
        phoneFacts}
      {phoneQuestion && view.decisionAsk ? (
        <div className={css.phoneAsk} data-phone-question="">
          <div className={css.phoneAskBody}>
            <div className={css.phoneAskWho}>
              <Mark name={view.decisionAsk.who} size="lg" />
              <div>
                <strong>
                  {t("web.tasks.taskReview.phoneAsks", {
                    agent: view.decisionAsk.who,
                  })}
                </strong>
                <small>{view.scene.space}</small>
              </div>
            </div>
            <p className={css.phoneAskTitle}>
              <q dir="auto">{view.decisionAsk.title}</q>
            </p>
          </div>
          <div className={css.phoneAskFoot}>
            {recommendedOption && (
              <>
                {recommendedOption.recommended && (
                  <p className={css.phoneRec}>
                    <Mark name={view.decisionAsk.who} size="xs" />
                    <span>
                      {t("web.tasks.taskReview.phoneRecommends", {
                        agent: view.decisionAsk.who,
                      })}
                    </span>
                  </p>
                )}
                <Button
                  type="button"
                  variant="primary"
                  size="touch"
                  onClick={() => {
                    if (view.decisionAsk) {
                      view.answer(view.decisionAsk, {
                        optionId: recommendedOption.id,
                        hold: true,
                      });
                    }
                  }}
                >
                  {recommendedOption.label}
                </Button>
              </>
            )}
            <Button
              type="button"
              variant="secondary"
              size="touch"
              onClick={() => {
                view.openDecision(true);
              }}
            >
              {t("web.tasks.taskReview.moreAnswers")}
            </Button>
            <button
              type="button"
              className={css.phoneDetailsLink}
              onClick={() => {
                view.setDetailsOpen(true);
              }}
            >
              {t("web.tasks.taskPage.seeDetails")}
            </button>
          </div>
        </div>
      ) : phoneApproval && view.decisionAsk ? (
        <div className={css.phoneAsk} data-phone-approval="">
          <div className={css.phoneAskBody}>
            <div className={css.phoneAskWho}>
              <Mark name={view.decisionAsk.who} size="lg" />
              <div>
                <strong>
                  {t("web.tasks.taskReview.phoneAsks", {
                    agent: view.decisionAsk.who,
                  })}
                </strong>
                <small>{view.scene.space}</small>
              </div>
            </div>
            <p className={css.phoneAskTitle}>
              <q dir="auto">{view.decisionAsk.title}</q>
            </p>
          </div>
          <div className={css.phoneAskFoot}>
            <Button
              type="button"
              variant="primary"
              size="touch"
              onClick={() => {
                view.openDecision(true);
              }}
            >
              {view.decisionAsk.act}
            </Button>
            <button
              type="button"
              className={css.phoneDetailsLink}
              onClick={() => {
                view.setDetailsOpen(true);
              }}
            >
              {t("web.tasks.taskPage.seeDetails")}
            </button>
          </div>
        </div>
      ) : (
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
            <TaskBody
              view={view}
              compact={view.layout === "panel"}
              wide={wide}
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
      {phone &&
        !phoneMinimalTask &&
        !phoneQuestion &&
        !phoneApproval &&
        !resultPage &&
        !phoneFactsFirst &&
        !view.historyRequest &&
        phoneFacts}
    </>
  );
  const reviewDock = reviewDockActive ? <ReviewDock view={view} /> : null;
  const dock = phone &&
    !phoneMinimalTask &&
    !view.historyRequest &&
    !reviewDock &&
    !phoneQuestion &&
    !phoneApproval && (
      <WaitingDock
        view={view}
        action={waiting ?? claimDock}
        pager={pager}
        counted={Boolean(action)}
        receipt={receipt}
      />
    );
  const additionalActions = (
    <>
      {phone && retry}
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
      data-review-dock={reviewDockActive || undefined}
      data-server-markup={serverMarkup || undefined}
      data-phone-header-pending={serverMarkup || undefined}
      data-tight={view.tight || undefined}
      data-phone={phone || undefined}
      data-sheet={phoneSheet || undefined}
      data-delivered={delivered || undefined}
      data-failed={scene.kind === "failed" || undefined}
      data-reading={(result && !view.historyRequest) || undefined}
      data-single={(resultPage && !phone) || undefined}
      data-page-column={
        view.layout === "page"
          ? result || (resultPage && !phone)
            ? "wide"
            : "record"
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
      {cancel}
      <ReviewSheet view={view} />
      {phone && <DetailsDrawer view={view} />}
    </article>
  );
}
