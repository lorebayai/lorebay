"use client";

import { useTranslations } from "#translator";
import { AgentMark } from "@lorebay/ui/agent-mark";
import { Button } from "@lorebay/ui/button";
import { Icon } from "@lorebay/ui/icon";
import { Link } from "@lorebay/ui/link";
import { OutcomeLine } from "@lorebay/ui/outcome-line";
import { Textarea } from "@lorebay/ui/textarea";
import {
  ArrowLeft,
  ChevronDown,
  ChevronLeft,
  ChevronUp,
  FileText,
} from "lucide-react";
import { useContext, useEffect, useId, useRef, useState } from "react";
import type { SceneNavigation } from "../../../../shell/route-navigation";
import {
  EVIDENCE_COLLAPSED_LINES,
  EVIDENCE_DESKTOP_COLS,
  EVIDENCE_PHONE_COLS,
  isPersonViewer,
  LONG_CHECK_TITLE_CHARS,
  nextOpenCheckId,
  parseEvidenceList,
  splitCheckOutcomes,
} from "./check-evidence";
import { TaskLink, TaskNavigation, Who } from "./frame";
import type { Tested } from "./model";
import {
  isUsableLink,
  renderLinkedText,
  safeEvidenceHref,
} from "./tested-popover";
import type { TaskView } from "./use-task";
import css from "./check-review-view.module.css";

type CheckSubmissionOutcome = {
  ok: boolean;
  error?: string;
  latest?: boolean;
};

function EvidenceGrid({
  values,
  phone,
}: {
  values: readonly string[];
  phone: boolean;
}) {
  const t = useTranslations();
  const [expanded, setExpanded] = useState(false);
  const cols = phone ? EVIDENCE_PHONE_COLS : EVIDENCE_DESKTOP_COLS;
  const limit = cols * EVIDENCE_COLLAPSED_LINES;
  const hasMore = values.length > limit;
  const shown = expanded || !hasMore ? values : values.slice(0, limit);
  return (
    <>
      <ul className={css.evidenceGrid} role="list">
        {shown.map((value, index) => (
          <li key={`${value}-${String(index)}`} className={css.evidenceToken}>
            <bdi>{value}</bdi>
          </li>
        ))}
      </ul>
      {hasMore && (
        <button
          type="button"
          className={css.evidenceToggle}
          aria-expanded={expanded}
          onClick={() => {
            setExpanded((current) => !current);
          }}
        >
          <span>
            {expanded
              ? t("web.tasks.taskReview.showFewer")
              : t("web.tasks.taskReview.showAllCount", {
                  count: values.length,
                })}
          </span>
          <Icon icon={expanded ? ChevronUp : ChevronDown} />
        </button>
      )}
    </>
  );
}

function EvidenceContent({
  item,
  rawEvidence,
  view,
  scope,
  useItemFile = false,
  onOpenFile,
}: {
  item: Tested;
  rawEvidence: string | undefined;
  view: TaskView;
  scope: SceneNavigation | undefined;
  useItemFile?: boolean;
  onOpenFile?: () => void;
}) {
  const file = useItemFile
    ? (view.files.find(
        ({ id }) => id === item.evidenceFileKey || id === rawEvidence,
      ) ??
      (rawEvidence && !item.evidenceFileKey
        ? view.files.find(({ filename }) => filename === rawEvidence)
        : undefined))
    : undefined;
  const tombstone = useItemFile
    ? (file?.tombstone ?? item.evidenceTombstone)
    : undefined;

  if (file) {
    return (
      <div className={css.evidenceBox}>
        <button
          type="button"
          className={css.evidenceFile}
          onClick={() => {
            view.openResultFile(file);
            if (!view.phone) onOpenFile?.();
          }}
        >
          <Icon icon={FileText} />
          <span>{file.filename ?? file.title}</span>
        </button>
        {tombstone && <p className={css.evidenceNotice}>{tombstone}</p>}
      </div>
    );
  }
  if (tombstone) {
    return (
      <div className={css.evidenceBox}>
        <p className={css.evidenceNotice}>
          {item.evidenceFileKey
            ? `${item.evidenceFileKey} · ${tombstone}`
            : tombstone}
        </p>
      </div>
    );
  }
  if (!rawEvidence) return null;

  const values = parseEvidenceList(rawEvidence);
  if (values) {
    return (
      <div className={css.evidenceBox}>
        <EvidenceGrid values={values} phone={view.phone} />
      </div>
    );
  }

  const direct = safeEvidenceHref(rawEvidence, scope);
  if (direct) {
    return (
      <div className={css.evidenceBox}>
        {direct.external ? (
          <Link
            variant="prose"
            href={direct.href}
            target="_blank"
            rel="noopener noreferrer"
          >
            {rawEvidence}
          </Link>
        ) : (
          <TaskLink variant="prose" href={direct.href}>
            {rawEvidence}
          </TaskLink>
        )}
      </div>
    );
  }

  return (
    <div className={css.evidenceBox} dir="auto">
      <span>{renderLinkedText(rawEvidence, scope)}</span>
    </div>
  );
}

export function CheckReviewView({
  view,
  ordered,
  checkId,
  animate,
  onBack,
  onSelectCheck,
  onSaved,
}: {
  view: TaskView;
  ordered: readonly Tested[];
  checkId: string;
  animate: boolean;
  onBack: () => void;
  onSelectCheck: (id: string, viaKeyboard: boolean) => void;
  onSaved: (
    nextId: string | undefined,
    announcement: string,
    viaKeyboard: boolean,
  ) => void;
}) {
  const t = useTranslations();
  const scope = useContext(TaskNavigation);
  const titleRef = useRef<HTMLHeadingElement>(null);
  const fieldRef = useRef<HTMLTextAreaElement>(null);
  const contentRef = useRef<HTMLDivElement>(null);
  const footerRef = useRef<HTMLDivElement>(null);
  const mountedRef = useRef(true);
  const pendingRef = useRef(false);
  const submitViaKeyboard = useRef(false);
  const inputId = useId();
  const hintId = useId();
  const [fadeFooter, setFadeFooter] = useState(false);

  const index = Math.max(
    0,
    ordered.findIndex((item) => item.id === checkId),
  );
  const item = ordered[index];
  const position = index + 1;
  const total = ordered.length;
  const draftKey = item ? `${String(view.version)}:${item.id}` : "";
  const savedDraft = draftKey ? view.checkDrafts[draftKey] : undefined;

  const [activeOutcome, setActiveOutcome] = useState<
    "passed" | "failed" | undefined
  >(() => (savedDraft?.words.trim() ? savedDraft.outcome : undefined));
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<{ message: string; latest?: boolean }>();

  const words = savedDraft?.words ?? "";
  const blocked = !view.canCheck;
  const usableLink = item
    ? isUsableLink(item.evidence, scope)
      ? item.evidence
      : undefined
    : undefined;

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  useEffect(() => {
    titleRef.current?.focus({ preventScroll: true });
  }, [checkId]);

  useEffect(() => {
    if (!view.phone) return;
    const update = () => {
      const content = contentRef.current;
      const footer = footerRef.current;
      if (!content || !footer) {
        setFadeFooter(false);
        return;
      }
      setFadeFooter(
        content.getBoundingClientRect().bottom >
          footer.getBoundingClientRect().top + 1,
      );
    };
    update();
    document.addEventListener("scroll", update, {
      capture: true,
      passive: true,
    });
    window.addEventListener("resize", update, { passive: true });
    const observer = new ResizeObserver(update);
    if (contentRef.current) observer.observe(contentRef.current);
    if (footerRef.current) observer.observe(footerRef.current);
    return () => {
      document.removeEventListener("scroll", update, { capture: true });
      window.removeEventListener("resize", update);
      observer.disconnect();
    };
  }, [view.phone, checkId, activeOutcome]);

  useEffect(() => {
    if (!activeOutcome) return;
    if (view.phone) {
      fieldRef.current?.scrollIntoView({ block: "nearest" });
    }
    fieldRef.current?.focus({ preventScroll: view.phone });
  }, [activeOutcome, view.phone]);

  if (!item) return null;

  const { independent, claims } = splitCheckOutcomes(item, view.scene.agent);
  const claimUsesItemFile = claims.some((claim) => Boolean(claim.useItemFile));
  const hasUncoveredItemEvidence =
    !claimUsesItemFile &&
    (Boolean(item.evidenceFileKey || item.evidenceTombstone) ||
      (Boolean(item.evidence) &&
        !independent.some((entry) => entry.evidence === item.evidence) &&
        !claims.some((entry) => entry.evidence === item.evidence)));
  const hasAnyEvidence = Boolean(
    item.evidence ||
    item.evidenceFileKey ||
    item.evidenceTombstone ||
    independent.some((entry) => entry.evidence) ||
    claims.some((entry) => entry.evidence),
  );
  const isEmpty =
    independent.length === 0 && claims.length === 0 && !hasAnyEvidence;
  const trimmed = words.trim();
  const canSubmit =
    !blocked && Boolean(activeOutcome) && Boolean(trimmed) && !pending;

  async function save(
    result: "passed" | "failed",
    submission: string,
    viaKeyboard = false,
  ) {
    if (!item || pendingRef.current || blocked) return;
    pendingRef.current = true;
    setPending(true);
    setError(undefined);
    const submittedWords = words;
    try {
      const answer = (await (view.record(
        item.id,
        result,
        submission,
      ) as unknown)) as CheckSubmissionOutcome | undefined;
      if (answer && !answer.ok) {
        if (!mountedRef.current) return;
        setError({
          message: answer.error ?? t("web.tasks.taskReview.saveCheckRetry"),
          latest: answer.latest,
        });
        return;
      }
      view.discardCheckDraft(draftKey, {
        outcome: result,
        words: submittedWords,
      });
      if (!mountedRef.current) return;
      setActiveOutcome(undefined);
      const nextId = nextOpenCheckId(ordered, item.id, item.id);
      if (nextId) {
        const nextIndex = ordered.findIndex((entry) => entry.id === nextId);
        const nextItem = ordered[nextIndex];
        onSaved(
          nextId,
          t("web.tasks.taskReview.nextCheckAnnouncement", {
            title: nextItem?.title ?? "",
            position: nextIndex + 1,
            total,
          }),
          viaKeyboard,
        );
      } else {
        onSaved(
          undefined,
          t("web.tasks.taskReview.allChecksAnswered"),
          viaKeyboard,
        );
      }
    } catch {
      if (!mountedRef.current) return;
      setError({ message: t("web.tasks.taskReview.saveCheckRetry") });
    } finally {
      pendingRef.current = false;
      if (mountedRef.current) setPending(false);
    }
  }

  return (
    <div
      className={css.wrapper}
      data-phone={view.phone || undefined}
      data-centered={(!view.phone && isEmpty && !activeOutcome) || undefined}
      data-check-review=""
      onKeyDown={(event) => {
        if (event.key !== "Escape" || event.nativeEvent.isComposing) return;
        event.preventDefault();
        event.stopPropagation();
        if (activeOutcome) {
          setError(undefined);
          setActiveOutcome(undefined);
          titleRef.current?.focus({ preventScroll: true });
        } else {
          onBack();
        }
      }}
    >
      <div
        className={css.navBar}
        data-phone-header={view.phone ? "" : undefined}
      >
        <div className={css.navStart}>
          <button
            type="button"
            className={css.backButton}
            onClick={onBack}
            aria-label={t("web.tasks.taskReview.backToResultTitle", {
              title: view.scene.title,
            })}
          >
            <Icon icon={view.phone ? ArrowLeft : ChevronLeft} />
            {!view.phone && (
              <span className={css.backLabel}>{view.scene.title}</span>
            )}
          </button>
          {view.phone && (
            <span className={css.position}>
              {t("web.tasks.taskReview.checkPosition", { position, total })}
            </span>
          )}
        </div>

        <div className={css.navControls}>
          {!view.phone && (
            <span className={css.position}>
              {t("web.tasks.taskReview.checkPosition", { position, total })}
            </span>
          )}
          <button
            type="button"
            className={css.arrow}
            disabled={index <= 0}
            aria-label={t("web.tasks.taskReview.previousCheck")}
            onClick={(event) => {
              const prev = ordered[index - 1];
              if (prev) onSelectCheck(prev.id, event.detail === 0);
            }}
          >
            <Icon icon={ChevronUp} />
          </button>
          <button
            type="button"
            className={css.arrow}
            disabled={index >= total - 1}
            aria-label={t("web.tasks.taskReview.nextCheck")}
            onClick={(event) => {
              const next = ordered[index + 1];
              if (next) onSelectCheck(next.id, event.detail === 0);
            }}
          >
            <Icon icon={ChevronDown} />
          </button>
        </div>
      </div>

      <section
        className={css.sheet}
        data-animate={animate || undefined}
        aria-labelledby={`${inputId}-title`}
      >
        <h2
          id={`${inputId}-title`}
          ref={titleRef}
          className={css.title}
          data-long={item.title.length > LONG_CHECK_TITLE_CHARS || undefined}
          dir="auto"
          tabIndex={-1}
        >
          {item.title}
        </h2>

        {isEmpty ? (
          <div ref={contentRef}>
            <p className={css.empty}>
              {t("web.tasks.taskReview.nobodyCheckedYet")}
            </p>
          </div>
        ) : (
          <div ref={contentRef}>
            <ul className={css.outcomes} role="list">
              {independent.map((entry) => {
                const isViewer = isPersonViewer(
                  entry.by.kind,
                  entry.by.id,
                  view.viewerId,
                );
                const verdictText = entry.pass
                  ? isViewer
                    ? t("web.tasks.taskReview.youPassedCheck")
                    : t("web.tasks.taskReview.personPassedCheck", {
                        name: entry.by.name,
                      })
                  : isViewer
                    ? t("web.tasks.taskReview.youFailedCheck")
                    : t("web.tasks.taskReview.personFailedCheck", {
                        name: entry.by.name,
                      });
                return (
                  <li key={entry.id} className={css.outcome}>
                    <div className={css.outcomeHead}>
                      <Who
                        name={entry.by.name}
                        harness={entry.by.harness}
                        size="sm"
                        words={
                          <span
                            className={css.outcomeLabel}
                            data-failed={!entry.pass || undefined}
                          >
                            {verdictText}
                          </span>
                        }
                      />
                      {entry.at && (
                        <span className={css.outcomeDate}>{entry.at}</span>
                      )}
                    </div>
                    {entry.note && (
                      <p className={css.outcomeNote} dir="auto">
                        {renderLinkedText(entry.note, scope)}
                      </p>
                    )}
                    {entry.evidence && (
                      <EvidenceContent
                        item={item}
                        rawEvidence={entry.evidence}
                        view={view}
                        scope={scope}
                      />
                    )}
                  </li>
                );
              })}

              {claims.map((claim, idx) => (
                <li
                  key={claim.id}
                  className={
                    independent.length > 0 && idx === 0
                      ? [css.outcome, css.divider].filter(Boolean).join(" ")
                      : css.outcome
                  }
                >
                  <div className={css.outcomeHead}>
                    <AgentMark
                      name={claim.byName}
                      harness={claim.harness}
                      badge="corner"
                      size="compact"
                      hideName
                      nested
                    />
                    <span
                      className={css.outcomeLabel}
                      data-failed={!claim.pass || undefined}
                    >
                      {claim.pass
                        ? t("web.tasks.taskReview.builderSaysPasses", {
                            name: claim.byName,
                          })
                        : t("web.tasks.taskReview.failedSays", {
                            name: claim.byName,
                          })}
                    </span>
                    {claim.at && (
                      <span className={css.outcomeDate}>{claim.at}</span>
                    )}
                  </div>
                  {claim.note && (
                    <p className={css.outcomeNote} dir="auto">
                      {renderLinkedText(claim.note, scope)}
                    </p>
                  )}
                  {(claim.evidence ||
                    (claim.useItemFile &&
                      (item.evidenceFileKey || item.evidenceTombstone))) && (
                    <EvidenceContent
                      item={item}
                      rawEvidence={claim.evidence}
                      view={view}
                      scope={scope}
                      useItemFile={claim.useItemFile}
                      onOpenFile={onBack}
                    />
                  )}
                </li>
              ))}

              {hasUncoveredItemEvidence && (
                <li
                  className={
                    independent.length > 0 && claims.length === 0
                      ? [css.outcome, css.divider].filter(Boolean).join(" ")
                      : css.outcome
                  }
                >
                  <EvidenceContent
                    item={item}
                    rawEvidence={item.evidence}
                    view={view}
                    scope={scope}
                    useItemFile
                    onOpenFile={onBack}
                  />
                </li>
              )}
            </ul>
          </div>
        )}

        {activeOutcome ? (
          <form
            noValidate
            className={css.form}
            onSubmit={(event) => {
              event.preventDefault();
              if (!canSubmit) return;
              const viaKeyboard = submitViaKeyboard.current;
              submitViaKeyboard.current = false;
              void save(activeOutcome, trimmed, viaKeyboard);
            }}
          >
            <div className={css.field}>
              <div className={css.labelRow}>
                <label htmlFor={inputId} className={css.label}>
                  {t(
                    activeOutcome === "failed"
                      ? "web.tasks.taskReview.whatIsWrong"
                      : "web.tasks.taskReview.whatDidYouSee",
                  )}
                </label>
                <span id={hintId} className={css.hint}>
                  {t("web.tasks.taskReview.wordsOrLink")}
                </span>
              </div>
              <Textarea
                id={inputId}
                ref={fieldRef}
                className={css.textarea}
                aria-describedby={hintId}
                aria-required
                readOnly={pending || blocked}
                value={words}
                onChange={(event) => {
                  view.setCheckDraft(item, activeOutcome, event.target.value);
                }}
              />
            </div>

            <div
              ref={footerRef}
              className={css.footer}
              data-fade-above={(view.phone && fadeFooter) || undefined}
            >
              {error && (
                <OutcomeLine
                  outcome={{ kind: "refused", message: error.message }}
                  action={
                    error.latest
                      ? {
                          label: t("web.tasks.taskReview.viewLatestVersion"),
                          onClick: () => {
                            setError(undefined);
                            view.latest();
                          },
                        }
                      : undefined
                  }
                />
              )}
              <div className={css.actions}>
                <Button
                  type="button"
                  variant="secondary"
                  size={view.phone ? "touch" : "lg"}
                  disabled={pending}
                  onClick={() => {
                    setError(undefined);
                    setActiveOutcome(undefined);
                    titleRef.current?.focus({ preventScroll: true });
                  }}
                >
                  {t("web.tasks.taskReview.backAction")}
                </Button>
                <Button
                  type="submit"
                  variant={activeOutcome === "failed" ? "danger" : "primary"}
                  size={view.phone ? "touch" : "lg"}
                  data-main-action=""
                  loading={pending}
                  disabled={!canSubmit}
                  onClick={(event) => {
                    submitViaKeyboard.current = event.detail === 0;
                  }}
                >
                  {t(
                    activeOutcome === "failed"
                      ? "web.tasks.taskReview.failCheck"
                      : "web.tasks.taskReview.passCheck",
                  )}
                </Button>
              </div>
            </div>
          </form>
        ) : (
          !blocked && (
            <div
              ref={footerRef}
              className={css.footer}
              data-fade-above={(view.phone && fadeFooter) || undefined}
            >
              {error && (
                <OutcomeLine
                  outcome={{ kind: "refused", message: error.message }}
                  action={
                    error.latest
                      ? {
                          label: t("web.tasks.taskReview.viewLatestVersion"),
                          onClick: () => {
                            setError(undefined);
                            view.latest();
                          },
                        }
                      : undefined
                  }
                />
              )}
              <div className={css.actions}>
                <Button
                  type="button"
                  variant="secondary"
                  size={view.phone ? "touch" : "lg"}
                  disabled={pending}
                  onClick={() => {
                    setError(undefined);
                    setActiveOutcome("failed");
                    view.setCheckDraft(item, "failed", words);
                  }}
                >
                  {t("web.tasks.taskReview.failAction")}
                </Button>
                <Button
                  type="button"
                  variant="primary"
                  size={view.phone ? "touch" : "lg"}
                  data-main-action=""
                  loading={pending}
                  onClick={(event) => {
                    setError(undefined);
                    if (usableLink) void save("passed", "", event.detail === 0);
                    else {
                      setActiveOutcome("passed");
                      view.setCheckDraft(item, "passed", words);
                    }
                  }}
                >
                  {t("web.tasks.taskReview.passAction")}
                </Button>
              </div>
            </div>
          )
        )}
      </section>
    </div>
  );
}
