"use client";

import {
  AgentDepartureEffects,
  RegistryAgentMark,
  RegistryList,
  RegistryListRow,
} from "@lorebay/ui/agent-registry";
import {
  AlertDialog,
  AlertDialogBackdrop,
  AlertDialogClose,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@lorebay/ui/alert-dialog";
import { Button } from "@lorebay/ui/button";
import { Checkbox, CheckboxIndicator } from "@lorebay/ui/checkbox";
import { DialogFooter } from "@lorebay/ui/dialog";
import { Link } from "@lorebay/ui/link";
import { SearchField } from "@lorebay/ui/search-field";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectList,
  SelectTrigger,
} from "@lorebay/ui/select";
import { SettingsHandoff } from "@lorebay/ui/settings-layout";
import { StatusLabel } from "@lorebay/ui/status-label";
import { Monitor } from "lucide-react";
import { useContext, useRef, useState, type ReactNode } from "react";
import { FrameWebBase } from "../../../shell/app-frame";
import {
  allowedRouteHref,
  basedRouteHref,
  followRouteLink,
  type RouteNavigation,
} from "../../../shell/route-navigation";
import {
  AgentRosterMore,
  uniqueAgentRows,
  type AgentRosterPage,
} from "../roster-page";
import {
  agentRegistryStatus,
  matchingRegistryAgents,
  registryAge,
  registryDate,
  registryLastSeen,
  registryNames,
  registrySpaces,
  registryStatus,
  registryVendor,
  withRegistryDisconnection,
  type RegistryAgentRecord,
  type RegistryDisconnection,
  type RegistryDisconnectPreview,
  type RegistryDisconnectResult,
  type RegistryFilters,
  type RegistryPastRequest,
  type RegistryStatusDetail,
  type RegistryTarget,
} from "./model";
import styles from "./agents-registry-view.module.css";

type RegistryChoices = Record<keyof RegistryFilters, readonly FilterChoice[]>;
type RegistryPage = AgentRosterPage & {
  /** Choices span the authorized registry, including choices absent from this slice. */
  choices: RegistryChoices;
  summary?: {
    sponsorCount?: number;
    liveVendors?: readonly { label: string; count: number }[];
    liveStatuses?: readonly { label: string; count: number }[];
  };
};
type RegistryQuery = {
  filters: RegistryFilters;
  onFiltersChange: (filters: RegistryFilters) => void;
  query: string;
  onQueryChange: (query: string) => void;
};
type RegistryResult = {
  /** With a page, the loaded records in server order for the current search and filters. */
  items: readonly RegistryAgentRecord[];
};

export type AgentsRegistryViewProps = {
  namespace: { id: string; name: string };
  viewerId: string;
  phone: boolean;
  /** Reference time for relative labels, in epoch milliseconds. */
  asOf: number;
  statusDetails?: Readonly<Record<string, RegistryStatusDetail>>;
  pastRequests?: readonly RegistryPastRequest[];
  offline?: boolean;
  disconnect?: {
    preview: (
      agents: readonly RegistryTarget[],
    ) => Promise<RegistryDisconnectPreview>;
    confirm: (
      agents: readonly RegistryTarget[],
    ) => Promise<readonly RegistryDisconnectResult[]>;
  };
  navigation: RouteNavigation;
  backHref?: string;
  onBack?: () => void;
  agentRegistryTop?: ReactNode;
  agentRegistryRowEnd?: Readonly<Record<string, ReactNode>>;
} & (
  | ({ result: RegistryResult & { page?: undefined } } & Partial<RegistryQuery>)
  | ({ result: RegistryResult & { page: RegistryPage } } & RegistryQuery)
);

type FilterChoice = { value: string; label: string };
type DisconnectIntent = {
  agents: readonly Pick<
    RegistryAgentRecord,
    "id" | "name" | "vendor" | "sponsor"
  >[];
  targets: readonly RegistryTarget[];
  namespace: string;
  confirm: NonNullable<AgentsRegistryViewProps["disconnect"]>["confirm"];
};

type DisconnectReview =
  | { kind: "pending" | "failed"; intent: DisconnectIntent }
  | {
      kind: "ready";
      intent: DisconnectIntent;
      effects: RegistryDisconnectPreview;
    };

type LocalDisconnection = {
  sponsorId: string;
  disconnected: RegistryDisconnection;
};

function sameTargets(
  intent: DisconnectIntent,
  selected: readonly RegistryAgentRecord[],
) {
  return (
    intent.agents.length === selected.length &&
    intent.agents.every((agent) =>
      selected.some(
        (current) =>
          current.id === agent.id &&
          current.sponsor.id === agent.sponsor.id &&
          current.name === agent.name,
      ),
    )
  );
}

const waitingOrder = [
  "waiting_on_you",
  "failed",
  "quiet",
  "working",
  "waiting_on",
  "blocked",
  "idle",
] as const;

function tally(counts: Map<string, number>, key: string) {
  counts.set(key, (counts.get(key) ?? 0) + 1);
}

function RegistrySummary({
  agents,
  statusDetails,
}: {
  agents: readonly RegistryAgentRecord[];
  statusDetails?: AgentsRegistryViewProps["statusDetails"];
}) {
  const sponsors = new Set(agents.map(({ sponsor }) => sponsor.id));
  const vendors = new Map<string, number>();
  const states = new Map<string, number>();
  for (const agent of agents) tally(vendors, agent.vendor.name);
  for (const status of waitingOrder) {
    const { label } = agentRegistryStatus(status);
    for (const agent of agents) {
      if (agent.disconnected || agent.status !== status) continue;
      const who = statusDetails?.[agent.id]?.who?.trim().split(/\s+/u)[0];
      tally(
        states,
        status === "waiting_on" && who ? `Waiting on ${who}` : label,
      );
    }
  }
  const disconnected = agents.filter((agent) => agent.disconnected).length;
  const summary =
    agents.length === 1 ? "1 agent" : `${String(agents.length)} agents`;
  const people =
    sponsors.size === 1 ? "1 person" : `${String(sponsors.size)} people`;
  return (
    <div className={styles.summary}>
      <p>
        {[
          `${summary} run by ${people}`,
          ...Array.from(
            vendors,
            ([vendor, count]) => `${vendor} ${String(count)}`,
          ),
        ].join(" · ")}
      </p>
      <p>
        {[
          ...Array.from(
            states,
            ([state, count]) =>
              `${String(count)} ${state.charAt(0).toLowerCase()}${state.slice(1)}`,
          ),
          ...(disconnected
            ? [`${String(disconnected)} disconnected in the last 30 days`]
            : []),
        ].join(" · ")}
      </p>
    </div>
  );
}

function PagedRegistrySummary({ total, summary }: RegistryPage) {
  const { sponsorCount, liveVendors, liveStatuses } = summary ?? {};
  return (
    <div className={styles.summary}>
      <p>
        {total} {total === 1 ? "agent" : "agents"}
        {sponsorCount !== undefined &&
          ` run by ${String(sponsorCount)} ${sponsorCount === 1 ? "person" : "people"}`}
      </p>
      {!!liveVendors?.length && (
        <p>
          Live agents by vendor:{" "}
          {liveVendors
            .map(({ label, count }) => `${label} ${String(count)}`)
            .join(" · ")}
        </p>
      )}
      {!!liveStatuses?.length && (
        <p>
          Live agents by status:{" "}
          {liveStatuses
            .map(
              ({ label, count }) =>
                `${String(count)} ${label.toLocaleLowerCase()}`,
            )
            .join(" · ")}
        </p>
      )}
    </div>
  );
}

function choices(agents: readonly RegistryAgentRecord[]): RegistryChoices {
  const unique = (entries: readonly (readonly [string, string])[]) =>
    Array.from(new Map(entries), ([value, label]) => ({ value, label })).sort(
      (a, b) => a.label.localeCompare(b.label),
    );
  const statuses = new Set(agents.map(registryStatus));
  return {
    sponsor: unique(agents.map(({ sponsor }) => [sponsor.id, sponsor.name])),
    vendor: unique(
      agents.map((agent) => [registryVendor(agent), agent.vendor.name]),
    ),
    space: unique(
      agents.flatMap(({ spaces }) =>
        spaces.map(({ id, name }) => [id, name] as const),
      ),
    ),
    status: [
      ...waitingOrder
        .filter((state) => statuses.has(state))
        .map((state) => ({
          value: state,
          label: agentRegistryStatus(state).label,
        })),
      ...(statuses.has("disconnected")
        ? [{ value: "disconnected", label: "Disconnected" }]
        : []),
    ],
  };
}

const menus = [
  { id: "sponsor", label: "Sponsor", empty: "Anyone" },
  { id: "vendor", label: "Vendor", empty: "Any" },
  { id: "space", label: "Space", empty: "Any" },
  { id: "status", label: "Status", empty: "Any" },
] as const;

function RegistryFiltersBar({
  options,
  filters,
  onChange,
  query,
  onQuery,
}: {
  options: RegistryChoices;
  filters: RegistryFilters;
  onChange: (filters: RegistryFilters) => void;
  query: string;
  onQuery: (query: string) => void;
}) {
  return (
    <div className={styles.filters}>
      <SearchField
        className={styles.search}
        label="Search agents"
        placeholder="Search agents"
        value={query}
        onValueChange={onQuery}
      />
      {menus.map(({ id, label, empty }) => {
        const current = filters[id];
        const choices = options[id];
        const selected =
          choices.find(({ value }) => value === current) ??
          (current ? { value: current, label: "Current filter" } : undefined);
        const words = `${label}: ${selected?.label ?? empty}`;
        return (
          <Select
            key={id}
            value={selected?.value ?? ""}
            onValueChange={(value) => {
              onChange({ ...filters, [id]: value || undefined });
            }}
          >
            <SelectTrigger className={styles.filter} aria-label={words}>
              {words}
            </SelectTrigger>
            <SelectContent sheetTitle={label}>
              <SelectList>
                <SelectItem value="">{empty}</SelectItem>
                {current && !choices.some(({ value }) => value === current) && (
                  <SelectItem value={current}>Current filter</SelectItem>
                )}
                {choices.map(({ value, label }) => (
                  <SelectItem key={value} value={value}>
                    {label}
                  </SelectItem>
                ))}
              </SelectList>
            </SelectContent>
          </Select>
        );
      })}
    </div>
  );
}

function RegistryRow({
  agent,
  detail,
  viewerId,
  asOf,
  selected,
  onSelect,
  agentRegistryRowEnd,
}: {
  agent: RegistryAgentRecord;
  detail?: RegistryStatusDetail;
  viewerId: string;
  asOf: number;
  selected: boolean;
  onSelect?: (checked: boolean) => void;
  agentRegistryRowEnd?: Readonly<Record<string, ReactNode>>;
}) {
  const { disconnected } = agent;
  const seen = registryLastSeen(agent, asOf);
  const date = disconnected && registryDate(disconnected.at);
  const disconnectedBy =
    disconnected?.by === viewerId
      ? "disconnected by you"
      : disconnected?.reason;
  const availableSpaces = registrySpaces(agent);
  const { object, state } = agentRegistryStatus(agent.status);
  const since =
    detail?.since ??
    (agent.status === "idle"
      ? registryAge(agent.last_task_at, asOf)
      : undefined);
  return (
    <RegistryListRow
      selection={
        onSelect && !disconnected ? (
          <Checkbox
            aria-label={`Select ${agent.name}`}
            checked={selected}
            onCheckedChange={(checked) => {
              onSelect(checked === true);
            }}
          >
            <CheckboxIndicator />
          </Checkbox>
        ) : undefined
      }
      end={agentRegistryRowEnd?.[agent.id]}
    >
      <div className={styles.row}>
        <span className={styles.mark} aria-hidden="true">
          <RegistryAgentMark
            agent={{
              letter: Array.from(agent.name)[0] ?? "",
              harness: agent.vendor.code ?? agent.vendor.name,
            }}
          />
        </span>
        <span className={styles.agent}>
          <strong dir="auto">{agent.name}</strong>
          <small> · {agent.vendor.name}</small>
        </span>
        <span className={styles.sponsor} dir="auto">
          {agent.sponsor.name}
        </span>
        <span className={styles.status} data-state={registryStatus(agent)}>
          {disconnected ? (
            <>
              {disconnectedBy}
              {date && ` · ${date}`}
            </>
          ) : agent.status === "idle" &&
            !agent.spaces.length &&
            !agent.private_spaces ? (
            "Idle · no space yet"
          ) : (
            <StatusLabel
              object={object}
              state={state}
              who={detail?.who}
              since={since === "now" ? undefined : since}
            />
          )}
        </span>
        <small className={styles.seen}>{seen && `seen ${seen}`}</small>
        {availableSpaces && (
          <small className={styles.spaces} dir="auto">
            {availableSpaces}
          </small>
        )}
      </div>
    </RegistryListRow>
  );
}

function RegistryConfirmation({
  intent,
  effects,
  disabled,
  onClose,
  onConfirm,
}: {
  intent: DisconnectIntent;
  effects: RegistryDisconnectPreview;
  disabled: boolean;
  onClose: () => void;
  onConfirm: () => void;
}) {
  const keep = useRef<HTMLButtonElement>(null);
  const { agents, namespace } = intent;
  const names = registryNames(agents);
  const noun = agents.length === 1 ? "agent" : "agents";
  const accesses =
    agents.length === 1
      ? `${names} leaves every space in ${namespace}. Each sign-in that carries no other agent ends.`
      : `${names} leave every space in ${namespace}. Each of their sign-ins that carries no other agent ends.`;
  return (
    <AlertDialog
      open
      onOpenChange={(open, { returnValue }) => {
        if (open) return;
        if (returnValue === "confirm") onConfirm();
        else onClose();
      }}
    >
      <AlertDialogBackdrop />
      <AlertDialogContent initialFocus={() => keep.current}>
        <AlertDialogHeader>
          <AlertDialogTitle>
            Disconnect {names} from {namespace}?
          </AlertDialogTitle>
        </AlertDialogHeader>
        <AgentDepartureEffects
          departure={{
            agents: agents.map((agent) => ({
              id: agent.id,
              name: agent.name,
              letter: Array.from(agent.name)[0] ?? "",
              harness: agent.vendor.code ?? agent.vendor.name,
            })),
            access: (
              <AlertDialogDescription>
                {[accesses, ...(effects.access ?? [])].join(" ")}
              </AlertDialogDescription>
            ),
            stops: effects.stops,
            stays: effects.stays ?? [
              "Every record they wrote, marked with the agent and its sponsor.",
            ],
            stopPrompt: effects.stopPrompt,
          }}
        />
        <DialogFooter>
          <AlertDialogClose ref={keep} render={<Button />}>
            Keep {names}
          </AlertDialogClose>
          <AlertDialogClose
            value="confirm"
            render={<Button variant="danger" disabled={disabled} />}
          >
            Disconnect {agents.length} {noun}
          </AlertDialogClose>
        </DialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}

export function AgentsRegistryView(props: AgentsRegistryViewProps) {
  const { namespace, viewerId, disconnect } = props;
  const scope = `${encodeURIComponent(namespace.id)}/${encodeURIComponent(viewerId)}/${disconnect ? "manage" : "read"}`;
  return <RegistryScope key={scope} {...props} />;
}

function RegistryScope({
  namespace,
  viewerId,
  phone,
  result,
  asOf,
  statusDetails,
  pastRequests,
  filters: suppliedFilters,
  query: suppliedQuery,
  onFiltersChange,
  onQueryChange,
  offline,
  disconnect,
  navigation,
  backHref: suppliedBackHref,
  onBack,
  agentRegistryTop,
  agentRegistryRowEnd,
}: AgentsRegistryViewProps) {
  const base = useContext(FrameWebBase);
  const [defaultFilters, setFilters] = useState<RegistryFilters>({});
  const [defaultQuery, setQuery] = useState("");
  const [selection, setSelection] = useState<readonly string[]>([]);
  const [review, setReview] = useState<DisconnectReview>();
  const [disconnecting, setDisconnecting] = useState(false);
  const [error, setError] = useState<string>();
  const [local, setLocal] = useState<ReadonlyMap<string, LocalDisconnection>>(
    () => new Map(),
  );
  const inFlight = useRef(false);
  const trigger = useRef<HTMLButtonElement>(null);
  const region = useRef<HTMLElement>(null);
  const page = result.page;
  const query = suppliedQuery ?? defaultQuery;
  const items = page ? uniqueAgentRows(result.items) : result.items;
  const agents = items.map((agent) => {
    const receipt = local.get(agent.id);
    return withRegistryDisconnection(
      agent,
      receipt?.sponsorId === agent.sponsor.id
        ? receipt.disconnected
        : undefined,
    );
  });
  const options = page?.choices ?? choices(agents);
  const rawFilters = suppliedFilters ?? defaultFilters;
  const filters = page
    ? rawFilters
    : {
        sponsor: options.sponsor.find(
          ({ value }) => value === rawFilters.sponsor,
        )?.value,
        vendor: options.vendor.find(({ value }) => value === rawFilters.vendor)
          ?.value,
        space: options.space.find(({ value }) => value === rawFilters.space)
          ?.value,
        status: options.status.find(({ value }) => value === rawFilters.status)
          ?.value,
      };
  const selected = agents.filter(
    (agent) => !agent.disconnected && selection.includes(agent.id),
  );
  const visible = page
    ? agents
    : matchingRegistryAgents(agents, query, filters);
  const noAgents =
    (page?.total ?? agents.length) === 0 &&
    (!page || page.continuation.kind === "end");
  const wholeResult =
    !page ||
    (page.continuation.kind === "end" &&
      !query.trim() &&
      !Object.values(filters).some(Boolean) &&
      agents.length === page.total);
  const past = pastRequests?.filter(
    ({ kind, state }) => kind === "approval" && state === "resolved",
  );

  const currentReview =
    review && sameTargets(review.intent, selected) ? review : undefined;
  if (review && !currentReview) setReview(undefined);

  function close() {
    setReview(undefined);
    requestAnimationFrame(() => (trigger.current ?? region.current)?.focus());
  }

  async function preview() {
    if (
      !disconnect ||
      offline ||
      inFlight.current ||
      !selected.length ||
      currentReview?.kind === "pending"
    )
      return;
    const intent = {
      agents: selected.map(({ id, name, vendor, sponsor }) => ({
        id,
        name,
        vendor,
        sponsor: { ...sponsor },
      })),
      targets: selected.map(({ id, sponsor }) => ({
        id,
        sponsorId: sponsor.id,
      })),
      confirm: disconnect.confirm,
      namespace: namespace.name,
    };
    setReview({ kind: "pending", intent });
    setError(undefined);
    try {
      const effects = await disconnect.preview(intent.targets);
      setReview((current) =>
        current?.intent === intent
          ? { kind: "ready", intent, effects }
          : current,
      );
    } catch {
      setReview((current) =>
        current?.intent === intent ? { kind: "failed", intent } : current,
      );
    }
  }

  async function confirm(intent: DisconnectIntent) {
    if (
      offline ||
      inFlight.current ||
      currentReview?.intent !== intent ||
      currentReview.kind !== "ready"
    )
      return;
    inFlight.current = true;
    setDisconnecting(true);
    setError(undefined);
    setReview(undefined);
    try {
      const receipts = await intent.confirm(intent.targets);
      const accepted = new Map(
        intent.targets.map(({ id, sponsorId }) => [id, sponsorId]),
      );
      const confirmed = new Map<string, LocalDisconnection>();
      for (const { id, disconnected } of receipts) {
        const sponsorId = accepted.get(id);
        if (sponsorId !== undefined)
          confirmed.set(id, { sponsorId, disconnected });
      }
      setLocal((previous) => new Map([...previous, ...confirmed]));
      setSelection((previous) => previous.filter((id) => !confirmed.has(id)));
      if (confirmed.size < accepted.size)
        setError("Some agents couldn't be disconnected. Try again.");
    } catch {
      setError("Couldn't disconnect the agents. Try again.");
    } finally {
      inFlight.current = false;
      setDisconnecting(false);
      requestAnimationFrame(() => (trigger.current ?? region.current)?.focus());
    }
  }

  if (phone) {
    const backHref =
      navigation.namespace &&
      allowedRouteHref(
        base,
        navigation,
        suppliedBackHref ??
          basedRouteHref(base, "namespace_settings", {
            namespace: navigation.namespace,
          }),
        "namespace_settings",
      );
    return (
      <SettingsHandoff
        icon={Monitor}
        message="Manage agents on a computer."
        backLabel={backHref ? `Back to ${namespace.name} settings` : undefined}
        backHref={backHref && !onBack ? backHref : undefined}
        onBack={(event) => {
          if (onBack) onBack();
          else if (backHref)
            followRouteLink(event, backHref, navigation.onNavigate);
        }}
      />
    );
  }

  return (
    <section
      className={styles.stage}
      aria-label="Agents"
      ref={region}
      tabIndex={-1}
    >
      {agentRegistryTop}
      {noAgents ? (
        <p className={styles.empty}>
          No agents have joined {namespace.name} yet.
        </p>
      ) : (
        <>
          {wholeResult ? (
            <RegistrySummary agents={agents} statusDetails={statusDetails} />
          ) : (
            <PagedRegistrySummary {...page} />
          )}
          <RegistryFiltersBar
            options={options}
            filters={filters}
            query={query}
            onQuery={(next) => {
              if (suppliedQuery === undefined) setQuery(next);
              onQueryChange?.(next);
            }}
            onChange={(next) => {
              if (suppliedFilters === undefined) setFilters(next);
              onFiltersChange?.(next);
            }}
          />
          {disconnect && selected.length > 0 && (
            <div className={styles.selectionBar}>
              <span role="status">{selected.length} selected</span>
              <Button
                ref={trigger}
                disabled={offline}
                loading={disconnecting || currentReview?.kind === "pending"}
                loadingLabel={disconnecting ? "Disconnecting…" : "Reviewing…"}
                onClick={() => void preview()}
              >
                Disconnect
              </Button>
            </div>
          )}
          {(error || currentReview?.kind === "failed") && (
            <p className={styles.error} role="alert">
              {error ?? "Couldn't review the disconnection. Try again."}
            </p>
          )}
          <RegistryList>
            {visible.map((agent) => (
              <RegistryRow
                key={agent.id}
                agent={agent}
                detail={statusDetails?.[agent.id]}
                viewerId={viewerId}
                asOf={asOf}
                selected={selection.includes(agent.id)}
                agentRegistryRowEnd={agentRegistryRowEnd}
                onSelect={
                  disconnect
                    ? (checked) => {
                        if (inFlight.current) return;
                        setSelection((previous) =>
                          checked
                            ? [...previous, agent.id]
                            : previous.filter((id) => id !== agent.id),
                        );
                      }
                    : undefined
                }
              />
            ))}
            {visible.length === 0 && (
              <p className={styles.noMatches} role="status">
                {page && page.continuation.kind !== "end"
                  ? "No agents on this page."
                  : "No matching agents."}
              </p>
            )}
          </RegistryList>
          {page && (
            <AgentRosterMore
              page={page}
              shown={visible.length}
              offline={offline}
            />
          )}
        </>
      )}
      {!noAgents && past && past.length > 0 && (
        <section className={styles.history} aria-label="Past requests and OKs">
          <h2>Past requests and OKs</h2>
          <ul>
            {past.map(({ id, title, decision, href, spaceId }) => {
              const destination = allowedRouteHref(
                base,
                navigation,
                href,
                [
                  "inbox",
                  "request",
                  "request_link",
                  "space_settings",
                  "step_up_link",
                ],
                { spaceId },
              );
              return (
                <li key={id}>
                  {destination ? (
                    <Link
                      href={destination}
                      onClick={(event) => {
                        followRouteLink(
                          event,
                          destination,
                          navigation.onNavigate,
                        );
                      }}
                    >
                      {title}
                    </Link>
                  ) : (
                    title
                  )}{" "}
                  <span> · {decision}</span>
                </li>
              );
            })}
          </ul>
        </section>
      )}
      {currentReview?.kind === "ready" && (
        <RegistryConfirmation
          intent={currentReview.intent}
          effects={currentReview.effects}
          disabled={Boolean(offline)}
          onClose={close}
          onConfirm={() => void confirm(currentReview.intent)}
        />
      )}
    </section>
  );
}
