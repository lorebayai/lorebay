import { ArrowLeftRight, ArrowRight, type LucideIcon } from "lucide-react";
import { Fragment, type ReactNode } from "react";
import { Logo } from "../../brand/logo";
import { Icon } from "../../icon";
import { Skeleton } from "../../primitives/skeleton";
import {
  FullPageLoadingControl,
  FullPageLoadingTitle,
} from "../../primitives/skeleton/full-page-loading";
import { cx } from "../../styles/cx";
import { FocusedPage } from "./focused-page";
import styles from "./focused-page.module.css";

export function FocusedPageLead({
  className,
  children,
  lines,
  variant = "lead",
}: {
  className?: string;
  children?: ReactNode;
  lines?: readonly ReactNode[];
  variant?: "lead" | "aside";
}) {
  return (
    <p className={cx(styles.lead, className)} data-variant={variant}>
      {lines
        ? lines.map((line, index) => (
            <span key={index} className={styles.sentence}>
              {line}
            </span>
          ))
        : children}
    </p>
  );
}

type FocusedPageParty = {
  name: string;
  mark: ReactNode;
  markLabel?: string;
  supplement?: ReactNode;
};

function Party({ name, mark, markLabel, supplement }: FocusedPageParty) {
  return (
    <div className={styles.party}>
      <span
        className={styles.partyMark}
        role={markLabel ? "img" : undefined}
        aria-label={markLabel}
        aria-hidden={markLabel ? undefined : true}
      >
        {mark}
        {supplement && (
          <span className={styles.partySupplement}>{supplement}</span>
        )}
      </span>
      <span>{name}</span>
    </div>
  );
}

export function FocusedPageParties({
  from,
  to,
  direction = "both",
}: {
  from: FocusedPageParty;
  to: FocusedPageParty;
  direction?: "both" | "forward";
}) {
  return (
    <div className={styles.parties}>
      <Party {...from} />
      <Icon
        icon={direction === "forward" ? ArrowRight : ArrowLeftRight}
        className={styles.partyArrow}
      />
      <Party {...to} />
    </div>
  );
}

export function FocusedPagePermissions({
  rows,
}: {
  rows: readonly { id: string; icon: LucideIcon; content: ReactNode }[];
}) {
  return (
    <ul className={styles.permissions} role="list">
      {rows.map(({ id, icon, content }) => (
        <li key={id}>
          <Icon icon={icon} size="md" />
          <span>{content}</span>
        </li>
      ))}
    </ul>
  );
}

export function FocusedPageFacts({
  className,
  rows,
}: {
  className?: string;
  rows: readonly (readonly [string, ReactNode])[];
}) {
  return (
    <dl className={cx(styles.facts, className)}>
      {rows.map(([label, value]) => (
        <Fragment key={label}>
          <dt>{label}</dt>
          <dd>{value}</dd>
        </Fragment>
      ))}
    </dl>
  );
}

export function FocusedPageLoading({
  label,
  shape,
  formRows = 0,
}: { label: string } & (
  | { shape: "form"; formRows?: number }
  | { shape: "consent" | "moment" | "connector"; formRows?: never }
)) {
  const connector = shape === "connector";
  const consent = shape === "consent";
  const form = shape === "form";

  return (
    <FocusedPage
      aria-busy
      fullScreen
      width={connector ? "wide" : "standard"}
      brand={<Logo />}
      titleSize={consent || form ? "section" : "headline"}
      title={
        <h1>
          <FullPageLoadingTitle label={label} />
        </h1>
      }
      description={
        formRows === 0 && form ? (
          <Skeleton className={styles.loadingLine} />
        ) : undefined
      }
      trust={
        consent ? (
          <div className={styles.loadingParties}>
            <Skeleton shape="block" />
            <Skeleton shape="block" />
          </div>
        ) : shape === "moment" ? (
          <Skeleton shape="circle" className={styles.loadingMoment} />
        ) : undefined
      }
      status={label}
      actionLayout={form ? "row" : "stack"}
      primaryAction={connector ? undefined : <FullPageLoadingControl />}
      secondaryAction={form ? <FullPageLoadingControl /> : undefined}
    >
      {(!form || formRows > 0) && (
        <div className={styles.loadingRows}>
          {connector ? (
            <>
              <FullPageLoadingControl />
              <FullPageLoadingControl />
              <Skeleton shape="block" className={styles.loadingPictures} />
            </>
          ) : consent ? (
            [72, 94, 86].map((width) => (
              <div key={width} className={styles.loadingFact}>
                <Skeleton shape="circle" />
                <Skeleton style={{ inlineSize: `${String(width)}%` }} />
              </div>
            ))
          ) : form ? (
            Array.from({ length: formRows }, (_, row) => (
              <FullPageLoadingControl key={row} />
            ))
          ) : (
            <>
              <Skeleton className={styles.loadingLine} />
              <Skeleton shape="block" className={styles.loadingWell} />
            </>
          )}
        </div>
      )}
    </FocusedPage>
  );
}
