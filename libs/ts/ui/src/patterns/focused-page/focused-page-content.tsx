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
  id,
  className,
  children,
  lines,
  variant = "lead",
}: {
  id?: string;
  className?: string;
  children?: ReactNode;
  lines?: readonly ReactNode[];
  variant?: "lead" | "aside";
}) {
  return (
    <p id={id} className={cx(styles.lead, className)} data-variant={variant}>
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

function Party({
  name,
  mark,
  markLabel,
  supplement,
  showName = true,
}: FocusedPageParty & { showName?: boolean }) {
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
      {showName && <span>{name}</span>}
    </div>
  );
}

export function FocusedPageParties({
  from,
  to,
  direction = "both",
  showNames = true,
  caption,
}: {
  from: FocusedPageParty;
  to?: FocusedPageParty;
  direction?: "both" | "forward";
  showNames?: boolean;
  caption?: ReactNode;
}) {
  return (
    <div className={styles.partiesGroup}>
      <div className={styles.parties} data-single={to ? undefined : ""}>
        <Party {...from} showName={showNames} />
        {to && (
          <>
            <Icon
              icon={direction === "forward" ? ArrowRight : ArrowLeftRight}
              className={styles.partyArrow}
            />
            <Party {...to} showName={showNames} />
          </>
        )}
      </div>
      {caption != null && <div className={styles.partyCaption}>{caption}</div>}
    </div>
  );
}

export function FocusedPagePermissions({
  rows,
  divided = false,
  borderTop = true,
}: {
  rows: readonly {
    id: string;
    icon: LucideIcon;
    content: ReactNode;
    action?: ReactNode;
  }[];
  divided?: boolean;
  borderTop?: boolean;
}) {
  return (
    <ul
      className={styles.permissions}
      data-divided={divided || undefined}
      data-no-top-border={divided && !borderTop ? "" : undefined}
      role="list"
    >
      {rows.map(({ id, icon, content, action }) => (
        <li key={id} data-has-action={action != null || undefined}>
          <Icon icon={icon} size="md" />
          <span>{content}</span>
          {action != null && <span className={styles.rowAction}>{action}</span>}
        </li>
      ))}
    </ul>
  );
}

export function FocusedPageFacts({
  className,
  rows,
  variant = "well",
}: {
  className?: string;
  rows: readonly (readonly [string, ReactNode])[];
  variant?: "well" | "rows";
}) {
  return (
    <dl className={cx(styles.facts, className)} data-variant={variant}>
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
