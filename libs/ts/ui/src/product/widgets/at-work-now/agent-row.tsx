import { useTranslations } from "#translator";
import { ChevronRight } from "lucide-react";
import { useId, type CSSProperties, type ReactNode } from "react";
import type { BarSeriesPoint } from "../../../patterns/bar-series";
import { useFormats } from "../../../format";
import { Icon } from "../../../icon";
import { IconButton } from "../../../primitives/icon-button";
import { Tile, type TileProps } from "../../../primitives/tile";
import { HarnessLogo, harnessNamedBy } from "../../agents/harness-logo";
import home from "../widget-content/records.module.css";
import styles from "./agent-row.module.css";

export interface AgentIdentity {
  name: string;
  harness?: string;
  tone?: Exclude<TileProps["tone"], "inverse">;
}

export interface AgentActivity {
  points: readonly BarSeriesPoint[];
  max: number;
}

export type AgentStatusTone = "waiting" | "working" | "failed" | "neutral";

export function AgentFace({
  agent,
  size = "roster",
}: {
  agent: AgentIdentity;
  size?: "roster" | "home" | "feed" | "compact";
}) {
  return (
    <span className={styles.face} data-size={size} aria-hidden="true">
      <Tile
        className={styles.tile}
        size={
          size === "roster"
            ? "md"
            : size === "home" || size === "feed"
              ? "lg"
              : "sm"
        }
        tone={agent.tone}
        letter={Array.from(agent.name)[0] ?? "?"}
      />
      {agent.harness && size !== "compact" && (
        <span className={styles.harness}>
          <HarnessLogo
            harness={agent.harness}
            namedBy={agent.name}
            presentation="nested"
          />
        </span>
      )}
    </span>
  );
}

export function AgentStatus({
  label,
  tone = "neutral",
  variant = "roster",
}: {
  label: ReactNode;
  tone?: AgentStatusTone;
  variant?: "roster" | "home";
}) {
  return (
    <span className={styles.status} data-tone={tone} data-variant={variant}>
      <i aria-hidden="true" />
      {label}
    </span>
  );
}

function Writes({ points, max }: AgentActivity) {
  const t = useTranslations();
  const format = useFormats();
  const values = points
    .map(({ value, label }) =>
      t("ui.widgets.atWorkNow.writePoint", {
        label,
        count: format.number(value),
      }),
    )
    .join("; ");
  return (
    <span
      className={styles.todayFigure}
      role="img"
      aria-label={t("ui.widgets.atWorkNow.todayWrites", { values })}
      style={{ "--write-buckets": points.length } as CSSProperties}
    >
      {points.map(({ value, id }) => (
        <i
          key={id}
          aria-hidden="true"
          data-zero={value === 0 || undefined}
          style={{ "--write-share": value / Math.max(max, 1) } as CSSProperties}
        />
      ))}
    </span>
  );
}

type AgentRowProps = {
  agent: AgentIdentity;
  status?: { label: string; tone?: AgentStatusTone };
  onOpen?: () => void;
} & (
  | { variant: "home"; work?: ReactNode }
  | { variant: "work-summary"; work?: ReactNode }
  | {
      variant: "roster";
      line?: string;
      meta?: ReactNode;
      sponsor?: string;
      vendor?: string;
      activity?: AgentActivity;
      phone?: boolean;
      wrapLine?: boolean;
      selected?: boolean;
      requestOpen?: boolean;
      openerId?: string;
      onDetails?: (trigger: HTMLElement) => void;
      action?: ReactNode;
      linkedStatus?: ReactNode;
    }
);

export function AgentRow(props: AgentRowProps) {
  const t = useTranslations();
  const { agent, status, onOpen, variant } = props;
  const nameId = useId();
  const name = <strong dir="auto">{agent.name}</strong>;
  const faceSize = variant === "work-summary" ? "home" : variant;
  const statusLabel = status && <AgentStatus {...status} variant={faceSize} />;
  const face = (
    <AgentFace
      agent={agent}
      size={variant === "work-summary" ? "roster" : faceSize}
    />
  );

  if (variant === "work-summary") {
    const body = (
      <span className={home.workContent}>
        <span className={home.workIdentity}>
          <span className={styles.workFace}>{face}</span>
          {name}
        </span>
        <span className={home.workCaption}>{props.work}</span>
        <span className={home.workStatus}>{statusLabel}</span>
      </span>
    );
    return onOpen ? (
      <button
        type="button"
        className={home.agentRow}
        data-variant={variant}
        onClick={onOpen}
      >
        {body}
      </button>
    ) : (
      <div className={home.agentRow} data-variant={variant}>
        {body}
      </div>
    );
  }

  if (variant === "home") {
    const body = (
      <>
        <span className={home.agentHeading}>
          {face}
          <span>
            {name}
            {statusLabel}
          </span>
        </span>
        {props.work}
      </>
    );
    return onOpen ? (
      <button type="button" className={home.agentRow} onClick={onOpen}>
        {body}
      </button>
    ) : (
      <div className={home.agentRow}>{body}</div>
    );
  }

  const {
    line,
    meta,
    sponsor,
    vendor,
    activity,
    phone,
    selected,
    requestOpen,
    openerId,
    onDetails,
    action,
    linkedStatus,
  } = props;
  const body = (
    <>
      <span className={styles.rosterFace}>{face}</span>
      <span className={styles.agentTitle}>
        {linkedStatus ? <span id={nameId}>{name}</span> : name}
        {sponsor && (
          <span className={styles.attribution}>
            {t.rich("ui.widgets.atWorkNow.forSponsor", {
              sponsor,
              v: (chunks) => <bdi>{chunks}</bdi>,
            })}
          </span>
        )}
      </span>
      {(linkedStatus || statusLabel) && (
        <span className={styles.rosterMark}>{linkedStatus ?? statusLabel}</span>
      )}
      {line && (
        <span className={styles.rosterLine} title={line}>
          {line}
        </span>
      )}
      {meta && <span className={styles.rosterMeta}>{meta}</span>}
      {activity && <Writes {...activity} />}
      {onOpen && !onDetails && (
        <Icon icon={ChevronRight} className={styles.rosterChevron} />
      )}
    </>
  );
  const attributes = {
    className: styles.agentRow,
    "data-phone": phone || undefined,
    "data-selected": (!onDetails && selected) || undefined,
    "data-split": Boolean(onDetails) || undefined,
    "data-figure": Boolean(activity?.points.length) || undefined,
    "data-meta": Boolean(meta) || undefined,
    "data-plain": status == null || undefined,
    "data-wrap-line": props.wrapLine || undefined,
    "data-history": action != null || undefined,
  };

  if (!onOpen) {
    return (
      <div {...attributes}>
        {body}
        {action && <span className={styles.historyAction}>{action}</span>}
      </div>
    );
  }

  const opener = {
    type: "button" as const,
    id: openerId,
    "aria-description":
      vendor && !harnessNamedBy(agent.name, agent.harness ?? vendor)
        ? vendor
        : undefined,
    "aria-expanded": requestOpen ?? selected ?? false,
    onClick: onOpen,
  };

  return (
    <div
      className={onDetails ? styles.splitRow : undefined}
      data-selected={(onDetails && selected) || undefined}
    >
      {linkedStatus ? (
        <div {...attributes} data-linked-status>
          {body}
          <button
            {...opener}
            className={styles.rowOpener}
            aria-labelledby={nameId}
            title={line}
          />
        </div>
      ) : (
        <button {...attributes} {...opener}>
          {body}
        </button>
      )}
      {onDetails && (
        <IconButton
          className={styles.details}
          icon={ChevronRight}
          label={t("ui.widgets.atWorkNow.openDetails", {
            name: `\u2068${agent.name}\u2069`,
          })}
          aria-expanded={Boolean(selected && !requestOpen)}
          onClick={(event) => {
            onDetails(event.currentTarget);
          }}
        />
      )}
    </div>
  );
}
