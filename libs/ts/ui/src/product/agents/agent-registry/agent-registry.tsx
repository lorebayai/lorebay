import { ChevronRight } from "lucide-react";
import type { CSSProperties, ReactNode } from "react";
import { Icon } from "../../../icon";
import { Card } from "../../../primitives/card";
import { Button } from "../../../primitives/button";
import { Tile, type TileProps } from "../../../primitives/tile";
import { HarnessLogo } from "../harness-logo";
import { resolveHarness } from "../harness-logo/harness-logo";
import css from "./agent-registry.module.css";

export type RegistryVendor = {
  id: string;
  name: string;
  count: number;
  selected: boolean;
};

export function RegistryVendorBar({
  vendors,
  onToggle,
}: {
  vendors: readonly RegistryVendor[];
  onToggle: (id: string) => void;
}) {
  return (
    <div className={css.vendors} role="group" aria-label="Filter by vendor">
      {vendors.map(({ id, name, count, selected }) => (
        <div
          className={css.vendor}
          key={id}
          style={{ "--vendor-weight": count } as CSSProperties}
        >
          <Button
            size="lg"
            variant="ghost"
            aria-pressed={selected}
            onClick={() => {
              onToggle(id);
            }}
          >
            <span className={css.vendorLabel}>
              <HarnessLogo harness={id} presentation="nested" />
              <span>
                {name} <strong>{count}</strong>
              </span>
            </span>
          </Button>
          <span
            className={css.segment}
            aria-hidden="true"
            data-selected={selected || undefined}
          />
        </div>
      ))}
    </div>
  );
}

export type RegistryAgent = {
  id: string;
  name: string;
  harness: string;
  letter: string;
  tone?: TileProps["tone"];
  sponsor: string;
  /** Private spaces the reader cannot see contribute only a count. */
  spaces: string;
  /** A status word such as "Working", "Idle 3 h", or "Waiting on Dana". */
  status: string;
  seen: string;
  /** Who disconnected the agent, with an optional date. */
  disconnected?: { by: string; on?: string };
};

export function RegistryAgentMark({
  agent,
  variant,
}: {
  agent: Pick<RegistryAgent, "letter" | "harness" | "tone">;
  variant?: "pane";
}) {
  return (
    <span className={css.badgedTile} data-form={variant}>
      <Tile
        letter={agent.letter}
        className={css.badgedFace}
        tone={agent.tone}
        aria-hidden="true"
      />
      <span className={css.tileBadge}>
        <HarnessLogo harness={agent.harness} presentation="nested" />
      </span>
    </span>
  );
}

export function RegistryAgentStatus({ status }: Pick<RegistryAgent, "status">) {
  return (
    <span className={css.status} data-state={status}>
      {status}
    </span>
  );
}

export function RegistryAgentRow({
  agent,
  open,
  onOpen,
  view,
}: {
  agent: RegistryAgent;
  open?: boolean;
  onOpen: () => void;
  view?: "history";
}) {
  const { disconnected } = agent;
  const status = disconnected
    ? `disconnected by ${disconnected.by}${disconnected.on ? ` · ${disconnected.on}` : ""}`
    : agent.status;
  return (
    <Button
      className={css.row}
      data-view={view}
      variant="ghost"
      size="lg"
      aria-expanded={open}
      onClick={onOpen}
    >
      <span className={css.rowLayout} data-view={view}>
        {view === "history" ? (
          <>
            <span className={css.historyIdentity}>
              <RegistryAgentMark agent={agent} />
              <strong className={css.historyName}>{agent.name}</strong>
            </span>
            <span className={css.historyStatus}>{agent.status}</span>
            <Icon icon={ChevronRight} />
          </>
        ) : (
          <>
            <span className={css.mark} aria-hidden="true">
              <RegistryAgentMark agent={agent} />
            </span>
            <span className={css.primary}>
              <strong>{agent.name}</strong>
              <small> · {resolveHarness(agent.harness).name}</small>
            </span>
            <span className={css.sponsor}>{agent.sponsor}</span>
            <RegistryAgentStatus status={status} />
            <small className={css.seen}>seen {agent.seen}</small>
            <small className={css.spaces}>{agent.spaces}</small>
          </>
        )}
      </span>
    </Button>
  );
}

export function RegistryList({ children }: { children: ReactNode }) {
  return <Card className={css.list}>{children}</Card>;
}

export function RegistryGroup({
  title,
  children,
}: {
  title: ReactNode;
  children: ReactNode;
}) {
  return (
    <section className={css.group}>
      <h3 className={css.groupTitle}>{title}</h3>
      {children}
    </section>
  );
}

export function RegistryListRow({
  selection,
  end,
  children,
}: {
  selection?: ReactNode;
  end?: ReactNode;
  children: ReactNode;
}) {
  return (
    <div className={css.rowBoundary}>
      {selection != null && <div className={css.rowSelection}>{selection}</div>}
      {children}
      {end != null && <div className={css.rowEnd}>{end}</div>}
    </div>
  );
}

export function RegistryVendorChoice({
  vendor,
  label,
  selected,
  onToggle,
}: {
  vendor: string;
  label: string;
  selected: boolean;
  onToggle: () => void;
}) {
  return (
    <Button
      className={css.vendorChoice}
      variant="secondary"
      aria-pressed={selected}
      onClick={onToggle}
    >
      <HarnessLogo harness={vendor} presentation="nested" /> {label}
    </Button>
  );
}
