"use client";

import { CheckPipsTrack, type CheckPipState } from "@lorebay/ui/check-pips";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "@lorebay/ui/disclosure";
import type { ReactNode } from "react";
import css from "./checks-fold.module.css";

const checkOrder: readonly CheckPipState[] = [
  "passed",
  "says",
  "failed",
  "unchecked",
];

export function ChecksFold({
  states,
  summary,
  emptyLabel,
  open,
  defaultOpen,
  onOpenChange,
  lead,
  className,
  triggerVariant = "row",
  triggerClassName,
  children,
}: {
  states: readonly CheckPipState[];
  summary: string;
  emptyLabel?: string;
  open?: boolean;
  defaultOpen?: boolean;
  onOpenChange?: (open: boolean) => void;
  lead?: ReactNode;
  className?: string;
  triggerVariant?: "row" | "detail";
  triggerClassName?: string;
  children?: ReactNode;
}) {
  const hasChecks = states.length > 0;
  if (!hasChecks && !emptyLabel && !lead) return null;
  const ordered = checkOrder.flatMap((state) =>
    states.filter((item) => item === state),
  );
  return (
    <div
      className={[css.checksSlot, className].filter(Boolean).join(" ")}
      data-result-checks=""
    >
      {lead}
      {hasChecks ? (
        <Disclosure
          open={open}
          defaultOpen={defaultOpen ?? states.includes("failed")}
          onOpenChange={onOpenChange}
        >
          <DisclosureTrigger
            variant={triggerVariant}
            className={[css.checksTrigger, triggerClassName]
              .filter(Boolean)
              .join(" ")}
          >
            <span className={css.checksInline}>
              <CheckPipsTrack variant="task" states={ordered} />
              <span className={css.checksSummary}>{summary}</span>
            </span>
          </DisclosureTrigger>
          <DisclosurePanel>{children}</DisclosurePanel>
        </Disclosure>
      ) : emptyLabel ? (
        <p className={css.checksPlain}>{emptyLabel}</p>
      ) : null}
    </div>
  );
}
