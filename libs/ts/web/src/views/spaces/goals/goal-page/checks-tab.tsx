"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { Icon } from "@lorebay/ui/icon";
import { Link } from "@lorebay/ui/link";
import { ProvenanceLine } from "@lorebay/ui/provenance-line";
import { TargetReadings } from "@lorebay/ui/target-readings";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { Check, ChevronDown, Circle, Flag, X } from "lucide-react";
import { useId, useState, type ReactNode } from "react";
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

function CheckRow({
  check,
  expanded,
  onToggle,
  onCheck,
  proofHref,
  phone,
  appearance,
}: {
  check: GoalCheck;
  expanded: boolean;
  onToggle: () => void;
  onCheck?: () => void;
  proofHref?: string;
  phone: boolean;
  appearance?: ChecksTabProps["appearance"];
}) {
  const t = useTranslations();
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
  const usesDefault = check.state === "unchecked" || check.state === "proposed";
  const finding =
    usesDefault && check.defaultFinding && !check.finding
      ? t(
          check.defaultFinding === "not_checked_yet"
            ? "web.goals.checksTab.notCheckedYetDetail"
            : "web.goals.checksTab.defaultFinding",
        )
      : check.finding;
  const summary =
    usesDefault && check.defaultSummary && !check.summary
      ? t("web.goals.checksTab.notCheckedYet")
      : check.summary;
  return (
    <li className={css.item}>
      <button
        type="button"
        className={css.row}
        aria-expanded={expanded}
        aria-controls={id}
        onClick={onToggle}
      >
        <span className={css.mark} data-state={check.state}>
          <Icon
            icon={
              check.state === "failed"
                ? X
                : check.state === "passed"
                  ? Check
                  : Circle
            }
          />
        </span>
        <span className={css.rowTitle}>{check.title}</span>
        <VisuallyHidden>
          {finding}
          {compactHuman && author ? ` · ${author}` : ""}
        </VisuallyHidden>
        <span className={css.meta}>
          {compactHuman || fileFinding ? (
            <CheckBadge check={check} />
          ) : (
            <CheckAuthor check={check} />
          )}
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
            summary
          )}
        </span>
        <Icon className={css.disclosure} icon={ChevronDown} />
      </button>
      <div id={id} className={css.evidence} hidden={!expanded}>
        {expanded && (
          <>
            <p>{finding}</p>
            {by?.kind === "channel" && (
              <p>
                <ProvenanceLine segments={[by]} />
              </p>
            )}
            {check.evidence?.map((evidence, index) => (
              <p key={index}>{evidence}</p>
            ))}
            {check.target && <TargetReadings {...check.target} />}
            <div
              className={css.evidenceActions}
              data-phone={phone || undefined}
            >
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
                {(proofHref || check.proof) && (
                  <Link
                    href={proofHref ?? check.proof?.href}
                    title={check.proof?.label}
                  >
                    {proofHref && proofHref === check.proof?.href
                      ? check.proof.label
                      : t("web.goals.checksTab.seeProof")}
                  </Link>
                )}
                {!!check.history?.length && (
                  <Link
                    variant="ink"
                    render={<button type="button" />}
                    aria-expanded={earlier}
                    className={css.earlierTrigger}
                    onClick={() => {
                      setEarlier(!earlier);
                    }}
                  >
                    {t("web.goals.checksTab.earlierFindings")}{" "}
                    <Icon icon={ChevronDown} />
                  </Link>
                )}
              </div>
              {check.canCheck && onCheck && (
                <Button
                  className={css.checkAction}
                  size={phone ? "touch" : "lg"}
                  onClick={onCheck}
                >
                  {t("web.goals.checksTab.checkThis")}
                </Button>
              )}
            </div>
            {earlier && (
              <ul className={css.history}>
                {check.history?.map((item) => (
                  <li key={item}>{item}</li>
                ))}
              </ul>
            )}
          </>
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
}: ChecksTabProps) {
  const t = useTranslations();
  const left = remainingChecks(checks);
  const passed = checks.filter(({ state }) => state === "passed");
  const row = (check: GoalCheck) => (
    <CheckRow
      key={check.id}
      check={check}
      phone={phone}
      appearance={appearance}
      expanded={openCheck === check.id}
      onToggle={() => {
        onOpenCheck(openCheck === check.id ? undefined : check.id);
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
  if (evidenceHref) return <ul className={css.rows}>{checks.map(row)}</ul>;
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
