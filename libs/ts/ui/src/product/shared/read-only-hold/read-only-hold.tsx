"use client";

import { useTranslations } from "#translator";
import { Archive } from "lucide-react";
import type { ReactNode } from "react";
import { Banner } from "../../../patterns/banner";
import { Button } from "../../../primitives/button";
import styles from "./read-only-hold.module.css";

type LineHoldProps = {
  variant?: "line";
  reason: string;
  lift?: { label: string; onLift: () => void | Promise<void> };
};

type ArchiveHoldProps = {
  variant: "archive";
  space: string;
  archivedOn: string;
  onUnarchive?: () => void;
  children?: ReactNode;
};

export type ReadOnlyHoldProps = LineHoldProps | ArchiveHoldProps;

function HoldLine({ reason, lift }: LineHoldProps) {
  return (
    <p className={styles.line} data-variant="line">
      {reason}
      {lift && (
        <>
          {" · "}
          <Button
            className={styles.action}
            variant="ghost"
            size="sm"
            onClick={lift.onLift}
          >
            {lift.label}
          </Button>
        </>
      )}
    </p>
  );
}

export function ReadOnlyHold(props: ReadOnlyHoldProps) {
  const t = useTranslations();
  if (props.variant !== "archive") return <HoldLine {...props} />;

  const { onUnarchive, space, archivedOn, children } = props;
  return (
    <div className={styles.archive} data-variant="archive">
      <Banner
        tone="neutral"
        placement="page-edge"
        icon={Archive}
        titleElement="span"
        title={t.rich("ui.compositions.readOnlyHold.archivedTitle", {
          space,
          date: archivedOn,
          v: (value) => <bdi>{value}</bdi>,
        })}
        actions={
          onUnarchive ? (
            <Button size="sm" onClick={onUnarchive}>
              {t("ui.compositions.readOnlyHold.unarchive")}
            </Button>
          ) : undefined
        }
      >
        {t("ui.compositions.readOnlyHold.archivedBody")}
      </Banner>
      {children}
    </div>
  );
}
