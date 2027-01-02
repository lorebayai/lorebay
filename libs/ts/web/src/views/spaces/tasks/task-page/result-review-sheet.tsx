"use client";

import { useTranslations } from "#translator";
import type { Translate } from "@lorebay/ui/messages";
import { AgentMark } from "@lorebay/ui/agent-mark";
import { Button } from "@lorebay/ui/button";
import { CheckPipsBar } from "@lorebay/ui/check-pips";
import { Icon } from "@lorebay/ui/icon";
import { OutcomeLine } from "@lorebay/ui/outcome-line";
import { TextEnd, useReadFirstVersion } from "@lorebay/ui/read-first";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { Check, ChevronDown, ChevronRight, ChevronsDown } from "lucide-react";
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { resultPartReadKey } from "../../requests/read-first-keys";
import {
  isPersonViewer,
  LONG_HEADLINE_CHARS,
  REVIEW_BAR_THRESHOLD,
  reviewBarStates,
  withTrailingPeriod,
} from "./check-evidence";
import { AskForReview } from "./decision-dialogs";
import type { Tested } from "./model";
import {
  canAcceptResultNow,
  hasUnavailableHiddenRuns,
  hiddenTextFilesCount,
  resultHasBody,
  revealUnreadPart,
  unreadResultPart,
} from "./result-read";
import { StandingVerdictLine } from "./task-header";
import type { TaskView } from "./use-task";
import { DeliveredWork } from "./views";
import css from "./result-review-sheet.module.css";

const PRESS_GUARD_MS = 600;

function checkRowStateText(
  t: Translate,
  item: Tested,
  viewerId: string | undefined,
  fallbackAgent: string,
): string {
  const isViewer = isPersonViewer(item.whoKind, item.whoId, viewerId);
  switch (item.state) {
    case "failed":
      return isViewer
        ? t("web.tasks.taskReview.youFailedCheck")
        : t("web.tasks.taskReview.failedSays", {
            name: item.who ?? fallbackAgent,
          });
    case "claimed":
      return t("web.tasks.taskReview.builderSaysPasses", {
        name: item.who ?? item.claimedBy ?? fallbackAgent,
      });
    case "passed":
      return isViewer
        ? t("web.tasks.taskReview.youPassedCheck")
        : item.who
          ? t("web.tasks.taskReview.personPassedCheck", { name: item.who })
          : t("web.tasks.taskReview.outcomePassed");
    case "unchecked":
      return t("web.tasks.taskReview.notCheckedYet");
  }
}

function CheckRowItem({
  item,
  viewerId,
  fallbackAgent,
  onOpen,
  registerRef,
}: {
  item: Tested;
  viewerId: string | undefined;
  fallbackAgent: string;
  onOpen: (checkId: string, viaKeyboard: boolean) => void;
  registerRef: (checkId: string, node: HTMLButtonElement | null) => void;
}) {
  const t = useTranslations();
  const stateText = checkRowStateText(t, item, viewerId, fallbackAgent);
  return (
    <li className={css.item}>
      <button
        ref={(node) => {
          registerRef(item.id, node);
        }}
        type="button"
        className={css.row}
        data-check-row={item.id}
        onClick={(event) => {
          onOpen(item.id, event.detail === 0);
        }}
      >
        <span className={css.mark} data-state={item.state} aria-hidden="true">
          {item.state === "passed" && <Icon icon={Check} />}
        </span>
        <bdi className={css.name} dir="auto">
          {item.title}
        </bdi>
        <VisuallyHidden>, </VisuallyHidden>
        <span className={css.state} data-state={item.state}>
          {stateText}
        </span>
        <span className={css.chevron} aria-hidden="true">
          <Icon icon={ChevronRight} />
        </span>
      </button>
    </li>
  );
}

export function ResultReviewSheet({
  view,
  ordered,
  animate,
  onOpenCheck,
  restoreFocusId,
  onFocusRestored,
  passedOpen,
  onPassedOpenChange,
}: {
  view: TaskView;
  ordered: readonly Tested[];
  animate: boolean;
  onOpenCheck: (checkId: string, viaKeyboard: boolean) => void;
  restoreFocusId?: string;
  onFocusRestored?: () => void;
  passedOpen: boolean;
  onPassedOpenChange: (open: boolean) => void;
}) {
  const t = useTranslations();
  useReadFirstVersion();
  const rowRefs = useRef(new Map<string, HTMLButtonElement>());
  const passedTriggerRef = useRef<HTMLButtonElement>(null);
  const focusFirstPassed = useRef(false);
  const shownAt = useRef(0);
  const hadUnread = useRef(false);
  const [fadeFooter, setFadeFooter] = useState(false);
  const checksRef = useRef<HTMLDivElement>(null);
  const { scene } = view;
  const accepted =
    view.verdict === "accepted" ||
    (view.decidedNow && scene.status === "accepted");
  const hasBody = resultHasBody(view);
  const delivered =
    scene.kind === "delivered" ? view.content.delivered : undefined;
  const unread = unreadResultPart(view, view.version);
  const isUnread = Boolean(unread);
  const canAcceptNow = canAcceptResultNow(view, view.version);
  const canShowMain =
    !accepted &&
    view.canAccept &&
    !view.readOnly &&
    !view.reviewReadOnly &&
    !view.stale &&
    !view.compareOpen &&
    view.version === view.latestVersion &&
    view.failedDocuments.length === 0;
  const canShowChanges = !accepted && view.canRequestChanges;
  const canShowDecline = !accepted && view.canDecideResult;
  const headlineText = scene.headline || view.decisionAsk?.title || scene.title;
  const longHeadline = headlineText.length > LONG_HEADLINE_CHARS;
  const useBar = ordered.length >= REVIEW_BAR_THRESHOLD;
  const passedChecks = useMemo(
    () => (useBar ? ordered.filter((item) => item.state === "passed") : []),
    [ordered, useBar],
  );
  const mainChecks = useBar
    ? ordered.filter((item) => item.state !== "passed")
    : ordered;
  const passedCount = ordered.filter((item) => item.state === "passed").length;
  const barStates = useBar ? reviewBarStates(ordered) : [];

  useLayoutEffect(() => {
    if (isUnread) {
      hadUnread.current = true;
      shownAt.current = performance.now();
    } else if (hadUnread.current) {
      shownAt.current = performance.now();
    }
  }, [isUnread]);

  useEffect(() => {
    if (!focusFirstPassed.current || !passedOpen) return;
    focusFirstPassed.current = false;
    const firstId = passedChecks[0]?.id;
    if (firstId) rowRefs.current.get(firstId)?.focus({ preventScroll: false });
  }, [passedOpen, passedChecks]);

  useEffect(() => {
    if (!restoreFocusId) return;
    const isFoldedPassed =
      !passedOpen && passedChecks.some((item) => item.id === restoreFocusId);
    const target = isFoldedPassed
      ? passedTriggerRef.current
      : (rowRefs.current.get(restoreFocusId) ??
        passedTriggerRef.current ??
        rowRefs.current.values().next().value);
    if (target) target.focus({ preventScroll: false });
    onFocusRestored?.();
  }, [restoreFocusId, passedOpen, passedChecks, onFocusRestored]);

  useEffect(() => {
    const box = checksRef.current;
    const update = () => {
      if (!box) {
        setFadeFooter(false);
        return;
      }
      const rect = box.getBoundingClientRect();
      setFadeFooter(rect.bottom > window.innerHeight - 108);
    };
    update();
    document.addEventListener("scroll", update, {
      capture: true,
      passive: true,
    });
    window.addEventListener("resize", update, { passive: true });
    const observer = box ? new ResizeObserver(update) : undefined;
    if (box && observer) observer.observe(box);
    return () => {
      document.removeEventListener("scroll", update, { capture: true });
      window.removeEventListener("resize", update);
      observer?.disconnect();
    };
  }, [ordered.length, passedOpen]);

  const registerRef = (checkId: string, node: HTMLButtonElement | null) => {
    if (node) rowRefs.current.set(checkId, node);
    else rowRefs.current.delete(checkId);
  };

  const hiddenCount = hiddenTextFilesCount(view);
  const unavailableHidden = hasUnavailableHiddenRuns(view);
  const metaSentences: string[] = [];
  if (hiddenCount > 0) {
    metaSentences.push(
      t("web.tasks.taskReview.hiddenTextSentence", { count: hiddenCount }),
    );
  }
  if (unavailableHidden) {
    metaSentences.push(t("web.tasks.taskPage.hiddenTextScanUnavailable"));
  }
  if (metaSentences.length === 0) {
    if (!view.canAccept && view.acceptanceAuthority) {
      metaSentences.push(view.acceptanceAuthority);
    } else if (scene.noReviewerReason) {
      metaSentences.push(withTrailingPeriod(scene.noReviewerReason));
    }
  }
  const showAskForReview =
    !accepted && view.canRequestReview && view.reviewers.length > 0;
  const showMetaLine =
    !accepted &&
    (metaSentences.length > 0 || showAskForReview || canShowDecline);

  const conflict =
    view.verdictConflict?.kind === "already_decided" ||
    view.verdictConflict?.kind === "version_changed"
      ? view.verdictConflict.message
      : view.decisionError;
  const staleChanged =
    view.verdictConflict?.kind === "version_changed" || view.stale;
  const earlierVersion =
    view.latestVersion !== undefined && view.version !== view.latestVersion;
  const notMe = view.takeBackVerdict(scene.standingVerdictId);
  const receiptText = accepted
    ? scene.agentGone
      ? t("web.tasks.reviewSheet.closes")
      : t.rich("web.tasks.taskReview.closesAndTells", {
          agent: scene.agent,
          bdi: (chunks) => <bdi>{chunks}</bdi>,
        })
    : undefined;

  return (
    <section
      className={css.sheet}
      data-phone={view.phone || undefined}
      data-result-review-sheet=""
      data-animate={animate || undefined}
      aria-label={scene.title}
    >
      <header className={css.header}>
        <div className={css.asker}>
          <AgentMark
            name={scene.agent}
            harness={scene.harness}
            badge="corner"
            size="compact"
            hideName
            nested
          />
          <span>
            {accepted ? (
              <strong>
                <bdi>{scene.agent}</bdi>
              </strong>
            ) : (
              t.rich("web.tasks.taskReview.askerAsksResult", {
                name: scene.agent,
                agent: (chunks) => (
                  <strong>
                    <bdi>{chunks}</bdi>
                  </strong>
                ),
              })
            )}
          </span>
        </div>
        <h2
          className={css.quote}
          data-long={longHeadline || undefined}
          dir="auto"
          data-prose=""
        >
          <span className={css.openQuote}>“</span>
          {headlineText}”
        </h2>
      </header>

      {hasBody && (
        <div className={css.body}>
          <DeliveredWork view={view} content={delivered} />
        </div>
      )}

      {!view.compareOpen && view.canDecideResult && (
        <TextEnd
          textKey={resultPartReadKey(
            view.spaceId,
            view.scene.id,
            view.version,
            hasBody ? ":summary" : "",
          )}
        />
      )}

      <div ref={checksRef} className={css.checksArea}>
        {ordered.length === 0 ? (
          <p className={css.noChecks}>
            {t("web.tasks.taskReview.noChecksAgreed")}
          </p>
        ) : (
          <>
            {useBar && (
              <div className={css.progress}>
                <p className={css.progressLine}>
                  <span className={css.progressCount}>
                    {t("web.tasks.taskReview.checkCountOf", {
                      passed: passedCount,
                      total: ordered.length,
                    })}
                  </span>
                  <span className={css.progressNoun}>
                    {t("web.tasks.taskReview.checksNoun", {
                      count: ordered.length,
                    })}
                  </span>
                </p>
                <CheckPipsBar tone="primary" states={barStates} />
              </div>
            )}
            <ul className={css.list} role="list">
              {mainChecks.map((item) => (
                <CheckRowItem
                  key={item.id}
                  item={item}
                  viewerId={view.viewerId}
                  fallbackAgent={scene.agent}
                  onOpen={onOpenCheck}
                  registerRef={registerRef}
                />
              ))}
              {useBar &&
                passedOpen &&
                passedChecks.map((item) => (
                  <CheckRowItem
                    key={item.id}
                    item={item}
                    viewerId={view.viewerId}
                    fallbackAgent={scene.agent}
                    onOpen={onOpenCheck}
                    registerRef={registerRef}
                  />
                ))}
            </ul>
            {useBar && passedChecks.length > 0 && !passedOpen && (
              <div className={css.passedFold}>
                <button
                  ref={passedTriggerRef}
                  type="button"
                  className={css.passedTrigger}
                  aria-expanded={false}
                  onClick={() => {
                    focusFirstPassed.current = true;
                    onPassedOpenChange(true);
                  }}
                >
                  <span>
                    {t("web.tasks.taskReview.showPassedChecks", {
                      count: passedChecks.length,
                    })}
                  </span>
                  <Icon icon={ChevronDown} />
                </button>
              </div>
            )}
          </>
        )}
      </div>

      {showMetaLine && (
        <div className={css.metaLine}>
          <div className={css.metaStart}>
            {metaSentences.map((sentence) => (
              <p key={sentence}>{sentence}</p>
            ))}
            {showAskForReview && (
              <AskForReview
                phone={view.phone}
                reviewers={view.reviewers}
                onSelect={view.askForReview}
                variant="link"
              />
            )}
          </div>
          {canShowDecline && (
            <button
              type="button"
              className={css.declineLink}
              disabled={view.pendingVerdict}
              onClick={() => {
                view.openReview("declined");
              }}
            >
              {t("web.tasks.taskReview.declineAction")}
            </button>
          )}
        </div>
      )}

      <div className={css.footer} data-fade-above={fadeFooter || undefined}>
        {!view.reviewOpen &&
          !view.verdictDialog &&
          (view.verdictStatus || conflict) && (
            <OutcomeLine
              outcome={
                view.verdictStatus ??
                (conflict ? { kind: "refused", message: conflict } : undefined)
              }
              action={
                staleChanged
                  ? {
                      label: t("web.tasks.taskReview.viewLatestVersion"),
                      onClick: view.latest,
                    }
                  : undefined
              }
            />
          )}

        {!view.reviewOpen &&
          !view.verdictDialog &&
          !view.verdictStatus &&
          !conflict &&
          (staleChanged || earlierVersion) &&
          view.latestVersion !== undefined && (
            <OutcomeLine
              outcome={{
                kind: "refused",
                message: t("web.tasks.taskPage.readingEarlierVersion", {
                  version: view.version,
                  latest: view.latestVersion,
                }),
              }}
              action={{
                label: staleChanged
                  ? t("web.tasks.taskReview.viewLatestVersion")
                  : t("web.tasks.taskPage.backToVersion", {
                      version: view.latestVersion,
                    }),
                onClick: view.latest,
              }}
            />
          )}

        {accepted ? (
          <div
            className={css.decidedBlock}
            data-decision-receipt=""
            tabIndex={-1}
            role="status"
          >
            {receiptText && <p className={css.decidedReceipt}>{receiptText}</p>}
            <div className={css.decidedLine}>
              <p>
                <StandingVerdictLine view={view} />
              </p>
              {notMe && (
                <Button
                  variant="ghost"
                  size={view.phone ? "touch" : "md"}
                  onClick={notMe}
                  loading={
                    view.pendingTakeBackVerdictId === scene.standingVerdictId
                  }
                >
                  {t("web.tasks.taskReview.notMe")}
                </Button>
              )}
            </div>
          </div>
        ) : (
          (canShowChanges || canShowMain) && (
            <div className={css.actions}>
              {canShowChanges && (
                <Button
                  type="button"
                  variant="secondary"
                  size={view.phone ? "touch" : "lg"}
                  disabled={view.pendingVerdict}
                  onClick={() => {
                    view.openReview("changes");
                  }}
                >
                  {t("web.tasks.taskReview.requestChanges")}
                </Button>
              )}
              {canShowMain && (
                <Button
                  type="button"
                  variant="primary"
                  size={view.phone ? "touch" : "lg"}
                  data-main-action=""
                  focusableWhenDisabled
                  loading={view.pendingVerdict && !view.verdictStatus}
                  disabled={view.pendingVerdict || (!isUnread && !canAcceptNow)}
                  leadingIcon={isUnread ? ChevronsDown : undefined}
                  onKeyDown={(event) => {
                    if (
                      event.repeat &&
                      (event.key === "Enter" || event.key === " ")
                    )
                      event.preventDefault();
                  }}
                  onClick={(event) => {
                    if (unread) {
                      hadUnread.current = true;
                      revealUnreadPart(view, unread, view.version);
                      return;
                    }
                    if (
                      event.detail > 0 &&
                      hadUnread.current &&
                      performance.now() - shownAt.current < PRESS_GUARD_MS
                    ) {
                      return;
                    }
                    if (canAcceptNow) {
                      view.decide(
                        "accepted",
                        undefined,
                        event.detail > 0,
                        undefined,
                        true,
                      );
                    }
                  }}
                >
                  {isUnread
                    ? t("web.tasks.taskReview.readTheRest")
                    : t("web.tasks.looksGood")}
                </Button>
              )}
            </div>
          )
        )}
      </div>
    </section>
  );
}
