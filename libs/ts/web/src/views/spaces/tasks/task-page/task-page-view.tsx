"use client";

import { ConfirmDialogPresence } from "../../../../shell/confirm-dialog-presence";

import { FrameWebBase } from "../../../../shell/app-frame";
import {
  allowedRouteHref,
  sceneRouteHref,
  sceneScopeKey,
} from "../../../../shell/route-navigation";
import { AddressStateView } from "../../../../shell/not-found/address-state-view";
import {
  Dialog,
  DialogBackdrop,
  DialogContent,
  DialogClose,
  DialogTitle,
} from "@lorebay/ui/dialog";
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
import { Dock } from "@lorebay/ui/dock";
import { OutcomeLine } from "@lorebay/ui/outcome-line";
import { SidePanelActions } from "@lorebay/ui/side-panel";
import { WaitingCard } from "@lorebay/ui/waiting-card";
import {
  useContext,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type RefObject,
} from "react";
import { stylesFor } from "../tasks-list/task-appearance";
import {
  useDecisionCapture,
  type DecisionCapture,
} from "../../requests/step-up/step-up-view";
import { ApprovalStepUp } from "./approval";
import {
  CompactVerdictEffect,
  Foot,
  ReviewEvidence,
  Verdict,
} from "./decision";
import { CancelTaskDialog } from "./decision-dialogs";
import { LoadingTask, MissingTask, useServerMarkup } from "./edges";
import { TaskActors, TaskNavigation } from "./frame";
import { PriorVerdict } from "./prior-verdict";
import { projectTaskFile, taskSourceHref } from "./files-model";
import { TaskBody } from "./task-body";
import { Facts } from "./task-facts";
import { Header } from "./task-header";
import { TaskRequestPager } from "./task-request-controls";
import {
  AcceptanceAuthorityNotice,
  AskSponsor,
  currentAction,
  decisionReceipt,
  DeliveredActs,
  NoReviewerCard,
  readOnlyRequest,
  ReviewStrip,
  Side,
} from "./task-waiting";
import { DetailsDrawer } from "./details-drawer";
import { FileCard } from "./file-card";
import { hasDetails, isResultPage } from "./review-bar";
import { useTask, type TaskPageViewProps, type TaskView } from "./use-task";
import { failureReporter } from "./views";
import dialogCss from "./decision-dialogs.module.css";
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

function ExtraVerdict({
  view,
  focusRoot,
}: {
  view: TaskView;
  focusRoot: RefObject<HTMLElement | null>;
}) {
  const reviewing = view.reviewOpen;
  if (!reviewing && (!view.verdictDialog || !view.supplementVerdicts))
    return null;
  const title = reviewing
    ? `Review version ${String(view.version)}`
    : view.verdictDialog === "changes"
      ? "Request changes"
      : view.verdictDialog === "declined"
        ? "Decline result"
        : "Review result";
  return (
    <Dialog
      open
      presentation={view.phone ? "sheet" : "dialog"}
      onOpenChange={(open) => {
        if (!open) view.closeVerdictDialog();
      }}
    >
      <DialogBackdrop />
      <DialogContent
        className={dialogCss.dialog}
        data-phone={view.phone || undefined}
        initialFocus="content"
        finalFocus={() => {
          const root = focusRoot.current;
          if (view.decidedNow)
            return root?.querySelector<HTMLElement>("[data-task-status]");
          if (
            view.scene.kind === "delivered" &&
            (view.verdictDialog === "accepted" || reviewing)
          ) {
            const accept = root?.querySelector<HTMLElement>(
              "[data-delivered-accept]",
            );
            if (accept) return accept;
          }
          return root?.querySelector<HTMLElement>("[data-task-menu]");
        }}
      >
        <div className={[dialogCss.body, dialogCss.verdictBody].join(" ")}>
          <DialogTitle className={dialogCss.title}>{title}</DialogTitle>
          <Verdict view={view} standalone onLeave={view.closeVerdictDialog} />
        </div>
        <DialogClose className={dialogCss.close} />
      </DialogContent>
    </Dialog>
  );
}

function TaskPage({
  props,
  paymentCapture,
}: {
  props: TaskPageViewProps;
  paymentCapture: DecisionCapture;
}) {
  const view = useTask(props, paymentCapture);
  const { phone, scene, setTight } = view;
  const serverMarkup = useServerMarkup();
  const page = useRef<HTMLElement>(null);
  const foot = useRef<HTMLDivElement>(null);
  const panel = view.layout === "panel" && !phone;
  const phoneSheet = phone && view.layout === "sheet";
  const [manualReturn, setManualReturn] = useState<string>();
  const [manualReturnAttempt, setManualReturnAttempt] = useState(0);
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
  if (view.availability === "loading")
    return <LoadingTask phone={phone} tight={view.tight} pageRef={page} />;
  if (view.availability === "not-found" || view.availability === "no-access")
    return <MissingTask view={view} />;
  if (view.stepUp && view.approvalStepUp) return <ApprovalStepUp view={view} />;
  const action = currentAction(view);
  const receipt = view.historyRequest ? undefined : decisionReceipt(view);
  const readOnlyWaiting = !receipt ? readOnlyRequest(view) : undefined;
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
        label={`Ask ${scene.sponsor.split(" ")[0] ?? scene.sponsor} to retry`}
      />
    );
  const result = scene.kind === "result";
  const delivered = scene.kind === "delivered";
  const resultPage = isResultPage(view);
  const detailed = hasDetails(view);
  const phoneFactsFirst = !result || Boolean(scene.noReviewerReason);
  const phoneFacts = phone && (
    <div className={css.phoneFacts}>
      <NoReviewerCard view={view} />
      <DeliveredActs view={view} />
      <AcceptanceAuthorityNotice view={view} />
      {!resultPage && <Facts view={view} />}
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
          sponsor={scene.sponsor}
          sponsorIsViewer={view.isSponsor}
          pending={view.cancelPending}
          preview={view.cancelPreview}
          error={view.cancelError}
          refused={view.cancelRefused}
          onCancel={() => {
            view.setMode("ask");
          }}
          onConfirm={view.cancel}
        />
      )}
    </ConfirmDialogPresence>
  );
  const extraVerdict = <ExtraVerdict view={view} focusRoot={page} />;
  if (props.embedded) {
    const chip = scene.status && stylesFor[scene.status];
    const tone = chip?.statusTone === "quiet" ? "neutral" : chip?.statusTone;
    const { deliverable } = props;
    const canceled = view.content.canceled;
    const planned = view.content.planned;
    const failed = view.content.failed;
    const waiting =
      scene.kind === "failed" || scene.word === "Returned"
        ? undefined
        : (action ?? (receipt ? undefined : readOnlyRequest(view)));
    const earlier = view.earlierVerdicts.filter(
      ({ version }) => version <= view.version,
    );
    const returned = scene.word === "Returned";
    const recordedReason = view.verdict ? undefined : view.verdictReason;
    const previewed = view.files.find(({ id }) => id === view.previewFile);
    const reporter =
      scene.kind === "failed" ? failureReporter(scene, failed) : null;
    const status =
      returned && scene.statusBy && !recordedReason
        ? `${scene.statusBy.split(" ")[0] ?? scene.statusBy} returned v${String(view.version)}`
        : reporter
          ? `${reporter} reports it failed: ${scene.why}`
          : recordedReason && !returned
            ? `${scene.why} · ${recordedReason}`
            : scene.why;
    const effects =
      scene.kind === "canceled" && canceled
        ? [
            ...(canceled.why ? [{ label: "Reason", value: canceled.why }] : []),
            ...(canceled.replacement
              ? [
                  {
                    label: "Superseded by",
                    value: canceled.replacement.label,
                    detail: canceled.replacement.state,
                  },
                ]
              : []),
            ...(canceled.partial
              ? [{ label: "Partial result", value: canceled.partial }]
              : []),
            ...(canceled.sideEffect
              ? [{ label: "Side effects", value: canceled.sideEffect }]
              : []),
          ]
        : scene.kind === "failed" && failed
          ? [
              { label: "Tried", value: failed.tried },
              { label: "Needs", value: failed.needs },
              { label: "Next step", value: failed.next },
            ].filter(({ value }) => value)
          : scene.kind === "planned" && planned?.brief
            ? [{ label: "Brief", value: planned.brief }]
            : [];
    return (
      <article
        ref={page}
        className={css.embedded}
        data-phone={phone || undefined}
      >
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
                ? { text: "Canceled task" }
                : receipt
          }
        />
        {scene.kind === "now" &&
          view.canAct &&
          view.isSponsor &&
          scene.word === "Working" && (
            <p className={css.embeddedHint}>
              Stopping happens in {scene.agent}’s own chat.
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
                      label="Next-attempt prompt to copy by hand"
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
          <TaskFold label="Earlier verdicts" count={earlier.length}>
            {earlier.map((record) => (
              <PriorVerdict key={record.id ?? record.version} record={record} />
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
              <Group title="Deliverable">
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
        {extraVerdict}
      </article>
    );
  }
  if (panel) {
    const pinnedActions =
      !view.historyRequest &&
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
        <Header view={view} level={2} />
        {!view.historyRequest &&
          view.stale &&
          !view.verdictDialog &&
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
                ? "Review latest version"
                : `Review version ${String(view.latestVersion)}`}
            </Button>
          )}
        <TaskBody view={view} compact />
        {!view.historyRequest && (
          <>
            <NoReviewerCard view={view} />
            <DeliveredActs view={view} />
            <AcceptanceAuthorityNotice view={view} />
            {!resultPage && <Facts view={view} />}
          </>
        )}
        {pinnedActions && <SidePanelActions main={pinnedActions} />}
        {cancel}
        {extraVerdict}
        {detailed && <DetailsDrawer view={view} />}
      </article>
    );
  }

  const content = (
    <>
      <Header view={view} />
      {props.spaceBanner}
      {view.stale &&
        !view.verdictDialog &&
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
              ? "Review latest version"
              : `Review version ${String(view.latestVersion)}`}
          </Button>
        )}
      {phoneFactsFirst && !view.historyRequest && phoneFacts}
      {!phone && resultPage && (
        <ReviewStrip
          view={view}
          action={waiting}
          receipt={receipt}
          pager={pager}
          retry={retry}
        />
      )}
      <div className={css.main}>
        <TaskBody view={view} compact={view.layout === "panel"} />
      </div>
      {phone ? (
        !phoneFactsFirst && !view.historyRequest && phoneFacts
      ) : resultPage ? null : (
        <Side
          view={view}
          action={waiting}
          receipt={receipt}
          pager={pager}
          retry={retry}
        />
      )}
    </>
  );
  const dock = phone && !view.historyRequest && (
    <Dock
      className={css.phoneDock}
      action={waiting}
      pager={pager}
      count={
        action && view.requestPager && view.requestPager.total > 1
          ? String(view.requestPager.total)
          : undefined
      }
      receipt={receipt}
      animate={view.animateVerdict}
      focusSheetTitle={Boolean(
        view.decisionAsk &&
        (view.decisionAsk.kind === "answer" ||
          view.decisionAsk.kind === "approval"),
      )}
      open={view.showDecision}
      onOpenChange={view.openDecision}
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
      {view.tight &&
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
      data-server-markup={serverMarkup || undefined}
      data-tight={view.tight || undefined}
      data-phone={phone || undefined}
      data-sheet={phoneSheet || undefined}
      data-delivered={delivered || undefined}
      data-reading={(result && !view.historyRequest) || undefined}
      data-single={(resultPage && !phone) || undefined}
      data-wide={result || undefined}
      data-verdict-focus={Boolean(view.onCloseFocus) || undefined}
    >
      {phoneSheet ? (
        <>
          <div className={css.sheetScroll} data-task-sheet-scroll="">
            {content}
            {additionalActions}
          </div>
          {dock}
        </>
      ) : (
        <>
          {content}
          {dock}
          {additionalActions}
        </>
      )}
      {cancel}
      {extraVerdict}
      {detailed && <DetailsDrawer view={view} />}
    </article>
  );
}
