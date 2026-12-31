"use client";

import { useTranslations } from "#translator";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "@lorebay/ui/disclosure";
import type { ReactNode } from "react";
import css from "./goal-page-view.module.css";

export function GoalFold({
  title,
  count,
  open,
  defaultOpen,
  onOpenChange,
  children,
}: {
  title: string;
  count?: number | string;
  open?: boolean;
  defaultOpen?: boolean;
  onOpenChange?: (open: boolean) => void;
  children: ReactNode;
}) {
  const t = useTranslations();
  return (
    <div className={css.fold}>
      <Disclosure
        open={open}
        defaultOpen={defaultOpen}
        onOpenChange={onOpenChange}
      >
        <DisclosureTrigger variant="detail" className={css.foldTrigger}>
          <span className={css.foldLabel}>
            {title}
            {count !== undefined && (
              <span className={css.foldCount}>
                {" "}
                {typeof count === "number"
                  ? t("web.goalPages.page.foldCount", { count })
                  : count}
              </span>
            )}
          </span>
        </DisclosureTrigger>
        <DisclosurePanel className={css.foldPanel}>{children}</DisclosurePanel>
      </Disclosure>
    </div>
  );
}
