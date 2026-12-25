"use client";

import { useTranslations } from "#translator";
import type { LucideIcon } from "lucide-react";
import { useId, useState, type ReactNode } from "react";
import { Icon } from "../../../icon";
import { Link } from "../../../primitives/link";
import { StateChip, type StateChipTone } from "../../../primitives/state-chip";
import { cx } from "../../../styles/cx";
import styles from "./status-line.module.css";

export interface StatusLineProps {
  word: ReactNode;
  icon?: LucideIcon;
  mark?: ReactNode;
  tone?: StateChipTone | "quiet";
  reason?: ReactNode;
  additional?: ReactNode;
  additionalLabel?: string;
  onOpen?: () => void;
  className?: string;
  phone?: boolean;
}

export function StatusLine({
  word,
  icon,
  mark,
  tone = "neutral",
  reason,
  additional,
  additionalLabel,
  onOpen,
  className,
  phone,
}: StatusLineProps) {
  const t = useTranslations();
  const [expanded, setExpanded] = useState(false);
  const reasonsId = useId();
  const moreLabel = additionalLabel ?? t("ui.shared.statusLine.oneMoreReason");

  return (
    <div className={cx(styles.line, className)}>
      <div className={styles.summary}>
        <StateChip
          className={phone ? styles.phoneTarget : undefined}
          appearance="plain"
          tone={tone === "quiet" ? "neutral" : tone}
          leading={mark ?? (icon && <Icon icon={icon} />)}
          render={onOpen && <button type="button" onClick={onOpen} />}
        >
          {word}
        </StateChip>
        {(reason || additional) && (
          <span className={styles.reason}>
            {reason}
            {additional && (
              <>
                {reason && " · "}
                <Link
                  render={<button type="button" />}
                  aria-controls={reasonsId}
                  aria-expanded={expanded}
                  onClick={() => {
                    setExpanded((value) => !value);
                  }}
                >
                  {expanded
                    ? t("ui.shared.statusLine.fewerReasons")
                    : moreLabel}
                </Link>
              </>
            )}
          </span>
        )}
      </div>
      {additional && (
        <div id={reasonsId} hidden={!expanded}>
          {additional}
        </div>
      )}
    </div>
  );
}
