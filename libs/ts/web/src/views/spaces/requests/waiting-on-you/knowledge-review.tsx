"use client";

import { useTranslations } from "#translator";
import {
  Accordion,
  AccordionHeader,
  AccordionItem,
  AccordionPanel,
  AccordionTrigger,
} from "@lorebay/ui/accordion";
import { Button } from "@lorebay/ui/button";
import {
  isTextRead,
  ReadFirstButton,
  showRest,
  TextEnd,
  useTextRead,
} from "@lorebay/ui/read-first";
import { DiffView } from "@lorebay/ui/diff-view";
import { useFormats } from "@lorebay/ui/format";
import { SheetBand } from "@lorebay/ui/sheet-band";
import {
  useEffect,
  useEffectEvent,
  useId,
  useLayoutEffect,
  useRef,
  type Ref,
} from "react";
import type { Changes, Request, Settled } from "../request";
import { usePressHold } from "../use-press-hold";
import { ActionRow, type DialogPlacement } from "./action-row";
import { ReasonForm, declineKnowledge } from "./decision-reason";
import css from "./decision-view.module.css";

export function KnowledgeReview({
  changes,
  entries,
  targetTitle,
  asker,
  phone,
  openChange,
  setOpenChange,
  viewed,
  view,
  settled,
  approve,
  decline,
  declining,
  setDeclining,
  locked,
  textKeys,
}: {
  changes: Changes;
  entries?: Request["knowledgeEntries"];
  targetTitle: string;
  asker: string;
  phone: boolean;
  openChange: string;
  setOpenChange: (id: string) => void;
  viewed: readonly string[];
  view: (id: string) => void;
  settled: Settled;
  approve: (id: string) => (() => void) | undefined;
  decline: (id: string) => ((reason: string) => void) | undefined;
  declining: string;
  setDeclining: (id: string) => void;
  locked: boolean;
  textKeys?: Readonly<Record<string, string>>;
}) {
  const t = useTranslations();
  const body = useRef<HTMLDivElement>(null);
  const tooSoon = usePressHold(openChange);
  const startOfDiff = useRef<HTMLSpanElement>(null);
  const endOfDiff = useRef<HTMLSpanElement>(null);
  const markViewed = useEffectEvent(view);
  useEffect(() => {
    const start = startOfDiff.current;
    const end = endOfDiff.current;
    if (!start || !end || !openChange) return;
    const seen = new Set<Element>();
    const observer = new IntersectionObserver(
      (entries) => {
        for (const entry of entries) {
          if (entry.isIntersecting && entry.intersectionRatio === 1)
            seen.add(entry.target);
        }
        if (seen.size === 2) {
          observer.disconnect();
          markViewed(openChange);
        }
      },
      { threshold: 1 },
    );
    observer.observe(start);
    observer.observe(end);
    return () => {
      observer.disconnect();
    };
  }, [openChange]);
  return (
    <div ref={body}>
      <Accordion
        value={openChange ? [openChange] : []}
        onValueChange={(value) => {
          setDeclining("");
          setOpenChange(value.at(-1) ?? "");
        }}
      >
        {changes.map(({ id, title, before, after }) => {
          const outcome = settled[id];
          const seen = viewed.includes(id);
          const accept = approve(id);
          const reject = decline(id);
          const textKey = textKeys?.[id];
          return (
            <AccordionItem key={id} value={id}>
              <AccordionHeader>
                <AccordionTrigger>
                  <span className={css.changeHead}>
                    <span>{title}</span>
                    <span data-settled={outcome ? "" : undefined}>
                      {outcome
                        ? t.rich(
                            "web.requests.knowledgeReview.settledOutcome",
                            {
                              verb: outcome.verb,
                              hasReason: outcome.reason ? "yes" : "no",
                              reason: outcome.reason,
                              v: (chunks) => <bdi>{chunks}</bdi>,
                            },
                          )
                        : t(
                            seen
                              ? "web.requests.knowledgeReview.viewed"
                              : "web.requests.knowledgeReview.notViewed",
                          )}
                    </span>
                  </span>
                </AccordionTrigger>
              </AccordionHeader>
              <AccordionPanel className={css.changePanel}>
                <SheetBand>
                  {id === openChange && (
                    <span className={css.diffEnd} ref={startOfDiff} />
                  )}
                  <DiffView
                    entries={entries}
                    title={title}
                    path={targetTitle}
                    changes={[
                      {
                        byline: asker,
                        body: { before, after },
                      },
                    ]}
                    surface="embedded"
                    context="full"
                    header="legend"
                  />
                  {id === openChange && (
                    <>
                      <span className={css.diffEnd} ref={endOfDiff} />
                      {textKey && <TextEnd textKey={textKey} />}
                    </>
                  )}
                </SheetBand>
                {!locked &&
                  !outcome &&
                  (declining === id && reject ? (
                    <ReasonForm
                      form={{
                        label: t("web.requests.decisionView.whyDecline"),
                        variant: "optional",
                        options: declineKnowledge(t),
                        placeholder: t("web.requests.decisionView.goesBackTo", {
                          asker: `\u2068${asker}\u2069`,
                        }),
                        submit: t("web.requests.knowledgeReview.declineChange"),
                      }}
                      size="compact"
                      phone={phone}
                      send={(reason) => {
                        setDeclining("");
                        reject(reason);
                      }}
                      cancel={() => {
                        setDeclining("");
                        requestAnimationFrame(() => {
                          body.current
                            ?.querySelector<HTMLElement>(
                              "[data-decline-change]",
                            )
                            ?.focus();
                        });
                      }}
                    />
                  ) : (
                    <div className={css.changeActions}>
                      {!seen && (
                        <Button
                          variant="ghost"
                          size="sm"
                          onClick={() => {
                            view(id);
                          }}
                        >
                          {t("web.requests.knowledgeReview.markViewed")}
                        </Button>
                      )}
                      <ActionRow>
                        {reject && (
                          <Button
                            data-decline-change
                            onClick={() => {
                              setDeclining(id);
                            }}
                          >
                            {t("web.requests.decisionView.declineEllipsis")}
                          </Button>
                        )}
                        {accept && (
                          <ReadFirstButton
                            textKey={textKey}
                            variant="primary"
                            data-dialog-submit=""
                            onClick={(event) => {
                              if (
                                !isTextRead(textKey) ||
                                tooSoon(event.detail > 0)
                              )
                                return;
                              accept();
                            }}
                          >
                            {t("web.requests.knowledgeReview.approve")}
                          </ReadFirstButton>
                        )}
                      </ActionRow>
                    </div>
                  ))}
              </AccordionPanel>
            </AccordionItem>
          );
        })}
      </Accordion>
    </div>
  );
}

export function ChangeActions({
  changes,
  viewed,
  settled,
  nextChange,
  onReviewReady,
  approveRemaining,
  actionSize,
  canApprove = true,
  canReviewMore = false,
  approvalLabel,
  actionRef,
  className,
  progressClassName,
  textKeys,
  openKey,
  onShowRest,
  dialog,
  dialogShell,
  dialogCancel,
}: DialogPlacement & {
  changes: Changes;
  viewed: readonly string[];
  settled: Settled;
  nextChange: () => void;
  onReviewReady: () => void;
  approveRemaining?: () => void;
  actionSize?: "touch" | "lg";
  canApprove?: boolean;
  canReviewMore?: boolean;
  approvalLabel?: string;
  actionRef?: Ref<HTMLButtonElement>;
  className?: string;
  progressClassName?: string;
  textKeys?: Readonly<Record<string, string>>;
  openKey?: string;
  onShowRest?: () => void;
}) {
  const t = useTranslations();
  const { number } = useFormats();
  const progressId = useId();
  const keyboardReview = useRef(false);
  const openRead = useTextRead(openKey);
  const open = changes.filter(({ id }) => !settled[id]);
  const seen = changes.filter(({ id }) => viewed.includes(id)).length;
  const viewedAll = open.every(({ id }) => viewed.includes(id));
  const readAll = !textKeys || open.every(({ id }) => isTextRead(textKeys[id]));
  const ready = canApprove && viewedAll && readAll && !!approveRemaining;
  const showRestOpen = openKey !== undefined && openRead === false;
  const needsRead = !readAll;
  const stateToken = ready
    ? "ready"
    : needsRead
      ? "read"
      : viewedAll
        ? "more"
        : "next";
  // Also from when Show the rest / Next change turns into Approve on the same button.
  const tooSoon = usePressHold(
    `${stateToken}:${open.map(({ id }) => id).join()}`,
  );

  useLayoutEffect(() => {
    if (!ready || !keyboardReview.current) return;
    keyboardReview.current = false;
    onReviewReady();
  }, [onReviewReady, ready]);

  if (!open.length) return dialogCancel;
  const progress = (
    <span
      className={
        dialog ? css.dialogProgress : (progressClassName ?? css.rowProgress)
      }
      id={progressId}
      aria-live="polite"
      data-progress
    >
      {t("web.requests.knowledgeReview.progress", {
        seen: number(seen, { useGrouping: false }),
        total: number(changes.length, { useGrouping: false }),
        totalNumber: changes.length,
      })}
    </span>
  );
  // A shared row holds only buttons, so its progress stands above it.
  const above = !dialog && !className;
  const row = (
    <ActionRow
      className={className}
      dialog={dialog}
      dialogShell={dialogShell}
      dialogCancel={dialogCancel}
    >
      {dialog && progress}
      {(ready || needsRead || !viewedAll || canReviewMore) && (
        <ReadFirstButton
          ref={actionRef}
          textKey={showRestOpen || ready ? openKey : undefined}
          needsRest={showRestOpen || needsRead}
          variant="primary"
          size={actionSize}
          aria-describedby={progressId}
          onShowRest={() => {
            if (showRestOpen) {
              if (onShowRest) onShowRest();
              else if (openKey) showRest(openKey);
              return;
            }
            nextChange();
          }}
          onClick={(event) => {
            const pointer = event.detail > 0;
            if (!ready) {
              keyboardReview.current = !pointer;
              nextChange();
              return;
            }
            if (!tooSoon(pointer)) approveRemaining();
          }}
        >
          {ready
            ? (approvalLabel ??
              (open.length === changes.length
                ? t("web.requests.knowledgeReview.approveAll", {
                    count: number(changes.length, { useGrouping: false }),
                    countNumber: changes.length,
                  })
                : open.length > 1
                  ? t("web.requests.knowledgeReview.approveOther", {
                      count: number(open.length, { useGrouping: false }),
                      countNumber: open.length,
                    })
                  : t("web.requests.knowledgeReview.approveLastOne")))
            : t("web.requests.knowledgeReview.nextChange")}
        </ReadFirstButton>
      )}
      {!dialog && !above && progress}
    </ActionRow>
  );
  return above ? (
    <>
      {progress}
      {row}
    </>
  ) : (
    row
  );
}
