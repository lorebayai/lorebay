"use client";

import { useTranslations } from "#translator";
import { ChevronLeft } from "lucide-react";
import { type ReactNode, useLayoutEffect, useRef } from "react";
import { Button } from "../../../primitives/button";
import { LtrValue } from "../../../primitives/ltr-value";
import { CheckPip, type CheckPipState } from "../check-pips";
import styles from "./check-page.module.css";

export interface CheckPageProps {
  onBack: () => void;
  headingLevel: 1 | 2 | 3 | 4;
  state: CheckPipState;
  title: string;
  line: ReactNode;
  /** The check's number within its goal, such as "C-2". */
  number?: string;
  /** The proof to look for. */
  proof?: ReactNode;
  children?: ReactNode;
  action?: ReactNode;
}

/** One check as a phone page, under the page or pane that lists it. Key it by check. */
export function CheckPage({
  onBack,
  headingLevel,
  state,
  title,
  line,
  number,
  proof,
  children,
  action,
}: CheckPageProps) {
  const t = useTranslations();
  const root = useRef<HTMLDivElement>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  const Heading = `h${String(headingLevel)}` as "h1" | "h2" | "h3" | "h4";

  useLayoutEffect(() => {
    root.current?.scrollIntoView({ block: "start" });
    heading.current?.focus({ preventScroll: true });
  }, []);

  return (
    <div ref={root} className={styles.root}>
      <Button
        className={styles.back}
        variant="ghost"
        leadingIcon={ChevronLeft}
        onClick={onBack}
      >
        {t("ui.goalChecks.checkRow.back")}
      </Button>
      <Heading
        ref={heading}
        className={styles.heading}
        tabIndex={-1}
        dir="auto"
      >
        {title}
      </Heading>
      <p className={styles.state}>
        <CheckPip state={state} size="md" />
        <span>{line}</span>
      </p>
      {children}
      {(proof != null || number) && (
        <dl className={styles.facts}>
          {proof != null && (
            <div>
              <dt>{t("ui.goalChecks.checkRow.proofLabel")}</dt>
              <dd dir="auto">{proof}</dd>
            </div>
          )}
          {number && (
            <div>
              <dt>{t("ui.goalChecks.checkRow.number")}</dt>
              <dd>
                <LtrValue>{number}</LtrValue>
              </dd>
            </div>
          )}
        </dl>
      )}
      {action && <div className={styles.action}>{action}</div>}
    </div>
  );
}
