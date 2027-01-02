"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { CheckPip } from "@lorebay/ui/check-pips";
import { CheckListRow, CheckPage } from "@lorebay/ui/check-row";
import { useFormats, type Formats } from "@lorebay/ui/format";
import { Icon } from "@lorebay/ui/icon";
import { Link } from "@lorebay/ui/link";
import { ProvenanceLine } from "@lorebay/ui/provenance-line";
import {
  measure,
  TargetReadings,
  targetWords,
} from "@lorebay/ui/target-readings";
import type { Translate } from "@lorebay/ui/messages";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { Check, ChevronDown, Circle, Flag, X } from "lucide-react";
import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import { shortName } from "../goals-list/goal-words";
import { CheckAuthor, CheckBadge } from "./check-author";
import { remainingChecks, type GoalCheck } from "./goal-model";
import css from "./goal-tabs.module.css";

export function Fold({
  title,
  children,
  done = false,
  reveal = false,
}: {
  title: string;
  children: ReactNode;
  done?: boolean;
  reveal?: boolean;
}) {
  const [expanded, setExpanded] = useState(reveal);
  const [previousReveal, setPreviousReveal] = useState(reveal);
  if (reveal !== previousReveal) {
    setPreviousReveal(reveal);
    if (reveal) setExpanded(true);
  }
  const id = useId();
  return (
    <>
      <button
        type="button"
        className={css.row}
        aria-expanded={expanded}
        aria-controls={id}
        onClick={() => {
          setExpanded(!expanded);
        }}
      >
        <span className={css.mark} data-state={done ? "passed" : undefined}>
          <Icon icon={done ? Check : Circle} />
        </span>
        <span>{title}</span>
        <Icon className={css.disclosure} icon={ChevronDown} />
      </button>
      <div id={id} hidden={!expanded}>
        {expanded && children}
      </div>
    </>
  );
}

function checkWords(t: Translate, check: GoalCheck) {
  const usesDefault = check.state === "unchecked" || check.state === "proposed";
  return {
    finding:
      usesDefault && check.defaultFinding && !check.finding
        ? t(
            check.defaultFinding === "not_checked_yet"
              ? "web.goals.checksTab.notCheckedYetDetail"
              : "web.goals.checksTab.defaultFinding",
          )
        : check.finding,
    summary:
      usesDefault && check.defaultSummary && !check.summary
        ? t("web.goals.checksTab.notCheckedYet")
        : check.summary,
  };
}

function hasDistinctMetric(check: GoalCheck) {
  const metric = check.target?.name?.trim();
  return Boolean(
    metric && metric.toLowerCase() !== check.title.trim().toLowerCase(),
  );
}

/** The one line under a check's title on a phone: what happened to it last. */
function checkLine(
  t: Translate,
  formats: Formats,
  check: GoalCheck,
  showTargetReadings = true,
) {
  const v = (chunks: ReactNode) => <bdi>{chunks}</bdi>;
  const { target, by } = check;
  const reading = showTargetReadings
    ? target?.readings.find(
        ({ setsState, version }) => setsState && version === target.version,
      )
    : undefined;
  if (target && reading)
    return t.rich(
      reading.independent && reading.evidenced !== false
        ? "web.goals.checksTab.readingChecked"
        : "web.goals.checksTab.readingReported",
      {
        author: reading.source,
        value: measure(t, formats, reading.value, reading.unit),
        terms: targetWords(
          t,
          formats,
          target.direction,
          target.target,
          target.unit,
        ),
        v,
      },
    );
  const named = by?.kind === "action" ? by.actor : undefined;
  const agentName = by?.kind === "agent" ? by.name : undefined;
  const text = by?.kind === "text" ? by.text : undefined;
  const author =
    typeof named === "string"
      ? named
      : (check.badge?.name ??
        agentName ??
        (typeof text === "string" ? text : undefined));
  const date =
    by?.kind === "action" && typeof by.date === "string"
      ? by.date
      : check.observedOn;
  const words = {
    author: author ?? "",
    dated: date ? "yes" : "no",
    date: date ?? "",
    v,
  };
  switch (check.state) {
    case "passed":
    case "frozen":
      if (author) return t.rich("web.goals.checksTab.passedLine", words);
      return check.state === "passed"
        ? t("web.goals.checksTab.passedBare")
        : checkWords(t, check).summary;
    case "failed":
      if (author && check.summary && !check.badge) return check.summary;
      return author
        ? t.rich("web.goals.checksTab.failedLine", words)
        : checkWords(t, check).summary || t("web.goals.checksTab.failedBare");
    case "claimed":
    case "says":
      // A token's claim names both its person and the token only in its summary.
      if (by?.kind === "channel") return check.summary;
      return author
        ? t.rich("web.goals.checksTab.claimedLine", words)
        : t("web.goals.checksTab.claimedBare");
    case "cleared":
      return t("web.goals.checksTab.clearedLine");
    case "unchecked":
    case "proposed":
      if (check.decider && check.state === "unchecked") {
        if (check.mayDecide) return t("web.goals.checksTab.youDecideLine");
        return t.rich("web.goals.checksTab.decidesLine", {
          decider: shortName(check.decider),
          v,
        });
      }
      return (
        checkWords(t, check).summary || t("web.goals.checksTab.notCheckedYet")
      );
  }
}

function CheckEvidence({
  check,
  finding,
  proofLink,
  action,
  earlier,
  onEarlier,
  phone,
  showTargetReadings = true,
}: {
  check: GoalCheck;
  finding?: string;
  proofLink?: ReactNode;
  action?: ReactNode;
  earlier: boolean;
  onEarlier: () => void;
  phone: boolean;
  showTargetReadings?: boolean;
}) {
  const t = useTranslations();
  return (
    <>
      {check.proofNeeded && <p>{check.proofNeeded}</p>}
      {finding !== undefined && <p>{finding}</p>}
      {check.by?.kind === "channel" && (
        <p>
          <ProvenanceLine segments={[check.by]} />
        </p>
      )}
      {check.evidence?.map((evidence, index) => (
        <p key={index}>{evidence}</p>
      ))}
      {showTargetReadings &&
        check.target &&
        hasDistinctMetric(check) &&
        check.target.lines[0] && (
          <p dir="auto" aria-hidden="true">
            {check.target.lines[0]}
          </p>
        )}
      {showTargetReadings && check.target && (
        <TargetReadings {...check.target} />
      )}
      <div className={css.evidenceActions} data-phone={phone || undefined}>
        <div className={css.evidenceLinks}>
          {check.attachments
            ?.filter(
              ({ wordingVersion }) =>
                wordingVersion === (check.wordingVersion ?? "1"),
            )
            .map(({ file }, index) => (
              <Link
                key={index}
                render={<button type="button" />}
                onClick={() => {
                  const href = URL.createObjectURL(file);
                  const link = document.createElement("a");
                  link.href = href;
                  link.download = file.name;
                  link.click();
                  setTimeout(() => {
                    URL.revokeObjectURL(href);
                  }, 1000);
                }}
              >
                {file.name}
              </Link>
            ))}
          {proofLink}
          {check.proofLinks?.map((extra, index) => (
            <Link key={`${extra.href}-${String(index)}`} href={extra.href}>
              {extra.label}
            </Link>
          ))}
          {!!check.history?.length && (
            <Link
              variant="ink"
              render={<button type="button" />}
              aria-expanded={earlier}
              className={css.earlierTrigger}
              onClick={onEarlier}
            >
              {t("web.goals.checksTab.earlierFindings")}{" "}
              <Icon icon={ChevronDown} />
            </Link>
          )}
        </div>
        {action}
      </div>
      {earlier && (
        <ul className={css.history}>
          {check.history?.map((item, index) => (
            <li key={index}>{item}</li>
          ))}
        </ul>
      )}
    </>
  );
}

export function openedCheck<T extends GoalCheck>(
  checks: readonly T[],
  openCheck: string | undefined,
  phone: boolean,
) {
  return phone ? checks.find(({ id }) => id === openCheck) : undefined;
}

/** Returns focus to a check's phone row when the check's page closes. */
export function useCheckRowFocus(opened: string | undefined) {
  const list = useRef<HTMLElement>(null);
  const last = useRef<string>(undefined);
  useEffect(() => {
    if (opened !== undefined) last.current = opened;
    else if (last.current !== undefined) {
      list.current
        ?.querySelector<HTMLElement>(
          `[data-check-row="${CSS.escape(last.current)}"]`,
        )
        ?.focus();
      last.current = undefined;
    }
  }, [opened]);
  return list;
}

export function CheckSubView({
  check,
  terms,
  headingLevel,
  onBack,
  onCheck,
  showTargetReadings = true,
}: {
  check: GoalCheck;
  /** A target kept as words only, with no readings to draw. */
  terms?: string;
  headingLevel: 1 | 3;
  onBack: () => void;
  onCheck?: (id: string) => void;
  showTargetReadings?: boolean;
}) {
  const t = useTranslations();
  const formats = useFormats();
  const [earlier, setEarlier] = useState(false);
  const { finding } = checkWords(t, check);
  // A new check keeps its proof where the finding goes until someone records one.
  const findingIsProof =
    (check.state === "unchecked" || check.state === "proposed") &&
    !check.proof &&
    !check.proofWords &&
    check.defaultFinding !== "not_checked_yet";
  const proof = check.proof ? (
    <Link href={check.proof.href}>{check.proof.label}</Link>
  ) : (
    check.proofWords || (findingIsProof ? finding : "") || undefined
  );
  return (
    <CheckPage
      headingLevel={headingLevel}
      onBack={onBack}
      state={check.state === "claimed" ? "says" : check.state}
      title={check.title}
      line={checkLine(t, formats, check, showTargetReadings)}
      number={check.number}
      proof={proof}
      action={
        check.canCheck &&
        onCheck && (
          <Button
            variant="primary"
            size="touch"
            onClick={() => {
              onCheck(check.id);
            }}
          >
            {t("web.goals.checksTab.checkThis")}
          </Button>
        )
      }
    >
      <CheckAuthor check={check} />
      <div className={css.pageEvidence}>
        {terms && <p dir="auto">{terms}</p>}
        <CheckEvidence
          check={check}
          finding={findingIsProof ? undefined : finding}
          earlier={earlier}
          onEarlier={() => {
            setEarlier(!earlier);
          }}
          phone
          showTargetReadings={showTargetReadings}
        />
      </div>
    </CheckPage>
  );
}

function CheckRow({
  check,
  expanded,
  onToggle,
  onCheck,
  proofHref,
  phone,
  appearance,
  inlineMode = false,
  showTargetReadings = true,
}: {
  check: GoalCheck;
  expanded: boolean;
  onToggle: () => void;
  onCheck?: () => void;
  proofHref?: string;
  phone: boolean;
  appearance?: ChecksTabProps["appearance"];
  inlineMode?: boolean;
  showTargetReadings?: boolean;
}) {
  const t = useTranslations();
  const formats = useFormats();
  const [earlier, setEarlier] = useState(false);
  const id = useId();
  const by = check.by;
  const human =
    by?.kind === "action" || (by?.kind === "text" && Boolean(check.badge));
  const author =
    by?.kind === "action" ? by.actor : human ? check.badge?.name : undefined;
  const date = by?.kind === "action" ? by.date : check.summary;
  const compactHuman = appearance === "record" && human;
  const fileFinding = appearance === "file" && human && author;
  const state =
    check.state === "failed"
      ? "failed"
      : check.state === "passed"
        ? "passed"
        : "unchecked";
  const { finding, summary } = checkWords(t, check);
  const currentReading =
    showTargetReadings && check.target
      ? check.target.readings.find(
          ({ setsState, version }) =>
            setsState && version === check.target?.version,
        )
      : undefined;
  const readingText = currentReading
    ? measure(t, formats, currentReading.value, currentReading.unit)
    : undefined;
  const fallbackStateWord =
    check.state === "failed"
      ? t("web.goals.checksTab.failedBare")
      : check.state === "claimed" || check.state === "says"
        ? t("web.goals.checksTab.claimedBare")
        : check.state === "passed"
          ? t("web.goals.checksTab.passedBare")
          : t("web.goals.checksTab.notCheckedYet");
  const isClaimed = check.state === "claimed" || check.state === "says";
  const inlineSummary =
    inlineMode && check.state === "unchecked" && check.defaultSummary
      ? check.mayDecide
        ? t("web.goals.checksTab.waitingOnYou")
        : ""
      : inlineMode && check.state === "failed"
        ? readingText
          ? `${readingText} · ${t("web.goals.checksTab.failedBare")}`
          : t("web.goals.checksTab.failedBare")
        : inlineMode && isClaimed
          ? readingText
            ? `${readingText} · ${t("web.goals.checksTab.claimedBare")}`
            : check.badge?.name && !summary.startsWith(check.badge.name)
              ? `${check.badge.name} ${summary}`
              : summary
          : inlineMode && readingText
            ? readingText
            : !showTargetReadings && check.target
              ? fallbackStateWord
              : summary;
  const failedLead =
    inlineMode && check.state === "failed" && (author || check.observedOn)
      ? author && finding.startsWith(`${author}:`)
        ? check.observedOn
          ? finding.replace(`${author}:`, `${author}, ${check.observedOn}:`)
          : finding
        : [[author, check.observedOn].filter(Boolean).join(", "), finding]
            .filter(Boolean)
            .join(": ")
      : finding;
  const isSays = check.state === "claimed" || check.state === "says";
  const trigger = (
    <button
      type="button"
      className={css.row}
      data-inline={inlineMode || undefined}
      aria-expanded={expanded}
      aria-controls={id}
      onClick={onToggle}
    >
      <span className={css.mark} data-state={check.state}>
        {inlineMode && isSays ? (
          <CheckPip state="says" size="sm" />
        ) : (
          <Icon
            icon={
              check.state === "failed"
                ? X
                : check.state === "passed"
                  ? Check
                  : Circle
            }
          />
        )}
      </span>
      <span className={css.rowTitle}>{check.title}</span>
      <VisuallyHidden>
        {finding}
        {compactHuman && author ? ` · ${author}` : ""}
      </VisuallyHidden>
      <span
        className={css.meta}
        data-failed={(inlineMode && check.state === "failed") || undefined}
      >
        {!inlineMode &&
          (compactHuman || fileFinding ? (
            <CheckBadge check={check} />
          ) : (
            <CheckAuthor check={check} />
          ))}
        {fileFinding ? (
          <span>
            {t.rich("web.goals.checksTab.checkedBy", {
              state,
              dated: date ? "yes" : "no",
              author,
              date: date ?? "",
              v: (chunks) => <bdi>{chunks}</bdi>,
            })}
          </span>
        ) : (
          inlineSummary
        )}
      </span>
      <Icon className={css.disclosure} icon={ChevronDown} />
    </button>
  );
  return (
    <li className={css.item} data-inline={inlineMode || undefined}>
      {trigger}
      <div id={id} className={css.evidence} hidden={!expanded}>
        {expanded && (
          <CheckEvidence
            check={check}
            finding={failedLead}
            earlier={earlier}
            onEarlier={() => {
              setEarlier(!earlier);
            }}
            phone={phone}
            showTargetReadings={showTargetReadings}
            proofLink={
              (proofHref || check.proof) && (
                <Link
                  href={proofHref ?? check.proof?.href}
                  title={check.proof?.label}
                >
                  {check.proof &&
                  (proofHref === check.proof.href ||
                    (!proofHref && check.proof.kind === "file")) ? (
                    <bdi>{check.proof.label}</bdi>
                  ) : (
                    t("web.goals.checksTab.seeProof")
                  )}
                </Link>
              )
            }
            action={
              check.canCheck &&
              onCheck && (
                <Button
                  className={css.checkAction}
                  size={phone ? "touch" : "lg"}
                  onClick={onCheck}
                >
                  {t("web.goals.checksTab.checkThis")}
                </Button>
              )
            }
          />
        )}
      </div>
    </li>
  );
}

export interface ChecksTabProps {
  phone: boolean;
  checks: readonly GoalCheck[];
  openCheck?: string;
  onOpenCheck: (id?: string) => void;
  onCheck?: (id: string) => void;
  evidenceHref?: (check: GoalCheck) => string | undefined;
  finalStep?: ReactNode;
  appearance?: "record" | "file";
  inlineMode?: boolean;
  showTargetReadings?: boolean;
}

export function ChecksTab({
  checks,
  openCheck,
  onOpenCheck,
  onCheck,
  evidenceHref,
  finalStep,
  phone,
  appearance,
  inlineMode = false,
  showTargetReadings = true,
}: ChecksTabProps) {
  const t = useTranslations();
  const formats = useFormats();
  const [prevOpenCheck, setPrevOpenCheck] = useState(openCheck);
  const [expandedOverrides, setExpandedOverrides] = useState<
    ReadonlyMap<string, boolean>
  >(() => new Map());
  if (prevOpenCheck !== openCheck) {
    setPrevOpenCheck(openCheck);
    if (openCheck && expandedOverrides.get(openCheck) === false) {
      setExpandedOverrides((current) => {
        const updated = new Map(current);
        updated.delete(openCheck);
        return updated;
      });
    }
  }
  const left = remainingChecks(checks);
  const passed = checks.filter(({ state }) => state === "passed");
  const isInlineExpanded = (check: GoalCheck) => {
    const override = expandedOverrides.get(check.id);
    if (override !== undefined) return override;
    if (openCheck === check.id) return true;
    return check.state === "failed";
  };
  const toggleInline = (check: GoalCheck) => {
    const next = !isInlineExpanded(check);
    setExpandedOverrides((current) => {
      const updated = new Map(current);
      updated.set(check.id, next);
      return updated;
    });
    if (!next && openCheck === check.id) onOpenCheck(undefined);
  };
  const computerRow = (check: GoalCheck) => (
    <CheckRow
      key={check.id}
      check={check}
      phone={phone}
      appearance={appearance}
      inlineMode={inlineMode}
      showTargetReadings={showTargetReadings}
      expanded={inlineMode ? isInlineExpanded(check) : openCheck === check.id}
      onToggle={() => {
        if (inlineMode) toggleInline(check);
        else onOpenCheck(openCheck === check.id ? undefined : check.id);
      }}
      onCheck={
        onCheck
          ? () => {
              onCheck(check.id);
            }
          : undefined
      }
      proofHref={evidenceHref?.(check)}
    />
  );
  if (evidenceHref)
    return <ul className={css.rows}>{checks.map(computerRow)}</ul>;
  const phoneRow = (check: GoalCheck) => {
    if (inlineMode) {
      const pipState = check.state === "claimed" ? "says" : check.state;
      const isFailed = check.state === "failed";
      const isWaiting = Boolean(check.mayDecide && check.state === "unchecked");
      const currentReading =
        showTargetReadings && check.target
          ? check.target.readings.find(
              ({ setsState, version }) =>
                setsState && version === check.target?.version,
            )
          : undefined;
      const readingText = currentReading
        ? measure(t, formats, currentReading.value, currentReading.unit)
        : undefined;
      const shortMeta = isFailed
        ? readingText
          ? `${readingText} · ${t("web.goals.checksTab.failedBare")}`
          : t("web.goals.checksTab.failedBare")
        : isWaiting
          ? t("web.goals.checksTab.waitingOnYou")
          : check.state === "claimed" || check.state === "says"
            ? readingText
              ? `${readingText} · ${t("web.goals.checksTab.claimedBare")}`
              : t("web.goals.checksTab.claimedBare")
            : readingText;
      return (
        <li key={check.id}>
          <button
            type="button"
            className={css.phoneFlatRow}
            data-check-row={check.id}
            onClick={() => {
              onOpenCheck(check.id);
            }}
          >
            <span className={css.mark} data-state={check.state}>
              {pipState === "says" ? (
                <CheckPip state="says" size="sm" />
              ) : (
                <Icon
                  icon={
                    isFailed ? X : check.state === "passed" ? Check : Circle
                  }
                />
              )}
            </span>
            <span className={css.phoneFlatTitle}>{check.title}</span>
            {shortMeta && (
              <span
                className={css.phoneFlatMeta}
                data-failed={isFailed || undefined}
                data-waiting={isWaiting || undefined}
              >
                {shortMeta}
              </span>
            )}
          </button>
        </li>
      );
    }
    return (
      <li key={check.id}>
        <CheckListRow
          data-check-row={check.id}
          state={check.state === "claimed" ? "says" : check.state}
          title={check.title}
          line={checkLine(t, formats, check, showTargetReadings)}
          onClick={() => {
            onOpenCheck(check.id);
          }}
        />
      </li>
    );
  };
  const row = phone ? phoneRow : computerRow;
  if (inlineMode) {
    return (
      <ul className={css.rows} data-inline={phone ? undefined : ""}>
        {left.map(row)}
        {passed.map(row)}
        {!phone && finalStep && (
          <li className={css.item} data-inline="">
            <div className={css.row} data-inline="">
              <span className={css.mark}>
                <Icon icon={Flag} />
              </span>
              <span className={css.rowTitle}>
                {t("web.goals.confirmAchieved.title")}
              </span>
              <span className={css.meta}>
                <span>{finalStep}</span>
              </span>
            </div>
          </li>
        )}
      </ul>
    );
  }
  return (
    <ul className={css.rows}>
      {left.map(row)}
      {!left.length && passed.map(row)}
      {finalStep && (
        <li className={css.item}>
          <div className={css.row}>
            <span className={css.mark}>
              <Icon icon={Flag} />
            </span>
            <span className={css.rowTitle}>
              {t("web.goals.confirmAchieved.title")}
            </span>
            <span className={css.meta}>
              <span>{finalStep}</span>
            </span>
          </div>
        </li>
      )}
      {!!left.length && !!passed.length && (
        <li className={css.item}>
          <Fold
            title={t("web.goals.checksTab.passedCount", {
              count: passed.length,
            })}
            done
            reveal={passed.some(({ id }) => id === openCheck)}
          >
            <ul className={css.rows}>{passed.map(row)}</ul>
          </Fold>
        </li>
      )}
    </ul>
  );
}
