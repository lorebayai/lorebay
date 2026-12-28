import { useFormats } from "../../../format";
import { useTranslations } from "#translator";
import { ChevronRight } from "lucide-react";
import type { ComponentProps, CSSProperties, ReactNode } from "react";
import { Icon } from "../../../icon";
import { Card } from "../../../primitives/card";
import { Button } from "../../../primitives/button";
import { Tile } from "../../../primitives/tile";
import { AgentFace, type AgentIdentity } from "../../widgets/at-work-now";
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
  const t = useTranslations();
  const format = useFormats();
  return (
    <div
      className={css.vendors}
      role="group"
      aria-label={t("ui.agents.agentRegistry.filterByVendor")}
    >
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
              <HarnessLogo harness={id} namedBy={name} presentation="nested" />
              <span>
                <bdi>{name}</bdi> <strong>{format.number(count)}</strong>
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
  tone?: AgentIdentity["tone"];
  sponsor: string;
  /** Private spaces the reader cannot see contribute only a count. */
  spaces: string;
  status: string;
  seen: string;
  disconnected?: { by: string; on?: string };
};

export type RegistryAgentActivity = {
  state:
    | { kind: "working" | "approved" | "disconnected" }
    | { kind: "idle"; minutes: number }
    | { kind: "waiting"; person: string };
  seen: { minutes: number } | { day: string } | { yesterday: true };
  /** An absent actor means the reader disconnected the agent. */
  disconnected?: { by?: string; on?: string };
};

export function RegistryAgentMark({
  agent,
  variant,
}: {
  agent: Pick<RegistryAgent, "letter" | "harness" | "tone"> & {
    name?: string;
  };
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
        <HarnessLogo
          harness={agent.harness}
          namedBy={agent.name ?? null}
          presentation="nested"
        />
      </span>
    </span>
  );
}

export function RegistryAgentStatus({
  status,
  state,
}: {
  state?: string;
  status: ReactNode;
}) {
  return (
    <span className={css.status} data-state={state}>
      <span>{status}</span>
    </span>
  );
}

/** One agent's facts, laid out for the width of its settings page. */
export function RegistryAgentFacts({
  agent,
  vendor,
  sponsor,
  status,
  seen,
  spaces,
  compact,
}: {
  agent: AgentIdentity;
  vendor: string;
  sponsor: ReactNode;
  status: ReactNode;
  seen?: ReactNode;
  spaces?: ReactNode;
  compact?: boolean;
}) {
  return (
    <span className={css.rowLayout} data-compact={compact || undefined}>
      <span className={css.mark}>
        <AgentFace agent={agent} />
      </span>
      <span className={css.primary}>
        <strong dir="auto">{agent.name}</strong>
        <small>{`\u00a0· ${vendor}`}</small>
        {compact && (
          <small>
            {" · "}
            <bdi>{sponsor}</bdi>
          </small>
        )}
      </span>
      {!compact && (
        <span className={css.sponsor}>
          <bdi>{sponsor}</bdi>
        </span>
      )}
      <span className={css.state}>
        {status}
        {!compact && seen && <small className={css.seen}>{seen}</small>}
      </span>
      {!compact && spaces && <small className={css.spaces}>{spaces}</small>}
    </span>
  );
}

export function RegistryAgentRow({
  agent,
  open,
  onOpen,
  view,
}: {
  agent:
    | RegistryAgent
    | (Omit<RegistryAgent, keyof RegistryAgentActivity | "status"> &
        RegistryAgentActivity);
  open?: boolean;
  onOpen: () => void;
  view?: "history";
}) {
  const t = useTranslations();
  const format = useFormats();
  const { disconnected, seen } = agent;
  const status =
    "state" in agent
      ? t("ui.agents.agentRegistry.status", {
          state: agent.state.kind,
          age:
            agent.state.kind === "idle" ? format.age(agent.state.minutes) : "",
          person:
            agent.state.kind === "waiting"
              ? `\u2068${agent.state.person}\u2069`
              : "",
        })
      : agent.status;
  const state = disconnected
    ? "disconnected"
    : "state" in agent
      ? agent.state.kind
      : undefined;
  const disconnectedOn = disconnected?.on;
  const disconnectedDate =
    disconnectedOn && "state" in agent
      ? format.monthDay(disconnectedOn)
      : disconnectedOn;
  return (
    <Button
      className={css.row}
      data-view={view}
      variant="ghost"
      size="lg"
      aria-expanded={open}
      onClick={onOpen}
    >
      {view === "history" ? (
        <span className={css.rowLayout} data-view={view}>
          <span className={css.historyIdentity}>
            <RegistryAgentMark agent={agent} />
            <strong className={css.historyName}>{agent.name}</strong>
          </span>
          <span className={css.historyStatus}>{status}</span>
          <Icon icon={ChevronRight} />
        </span>
      ) : (
        <RegistryAgentFacts
          agent={agent}
          vendor={resolveHarness(agent.harness).name}
          sponsor={agent.sponsor}
          status={
            <RegistryAgentStatus
              state={state}
              status={
                disconnected
                  ? t("ui.agents.agentRegistry.disconnected", {
                      actor: disconnected.by ? "someone" : "you",
                      by: disconnected.by
                        ? `\u2068${disconnected.by}\u2069`
                        : "",
                      hasDate: disconnectedDate ? "yes" : "no",
                      date: disconnectedDate ?? "",
                    })
                  : status
              }
            />
          }
          seen={
            typeof seen !== "string" && "yesterday" in seen
              ? t("ui.agents.agentRegistry.seenYesterday")
              : t("ui.agents.agentRegistry.seen", {
                  time:
                    typeof seen === "string"
                      ? seen
                      : "day" in seen
                        ? format.monthDay(seen.day)
                        : format.ago(seen.minutes),
                })
          }
          spaces={agent.spaces}
        />
      )}
    </Button>
  );
}

export function RegistryList(
  props: Omit<ComponentProps<typeof Card>, "className">,
) {
  return <Card {...props} className={css.list} />;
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
  selected,
  end,
  children,
  ...props
}: Omit<ComponentProps<"div">, "className"> & {
  selection?: ReactNode;
  selected?: boolean;
  end?: ReactNode;
}) {
  return (
    <div
      {...props}
      className={css.rowBoundary}
      data-selected={selected || undefined}
    >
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
      <HarnessLogo harness={vendor} namedBy={label} presentation="nested" />{" "}
      {label}
    </Button>
  );
}
