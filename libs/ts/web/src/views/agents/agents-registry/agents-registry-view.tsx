"use client";

import { useTranslations } from "#translator";
import { useFormats } from "@lorebay/ui/format";
import { AgentDepartureDialog } from "@lorebay/ui/agent-registry";
import { AgentRow, AgentStatus } from "@lorebay/ui/at-work-now";
import { Card } from "@lorebay/ui/card";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "@lorebay/ui/disclosure";
import { DisplayMenu, useDisplayChoice } from "@lorebay/ui/display-menu";
import { FilterBar, type FilterField } from "@lorebay/ui/filter-bar";
import { IconButton } from "@lorebay/ui/icon-button";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@lorebay/ui/menu";
import {
  SegmentedControl,
  SegmentedControlIndicator,
  SegmentedControlItem,
} from "@lorebay/ui/segmented-control";
import { Ellipsis } from "lucide-react";
import { BulkAction, BulkActionBar } from "@lorebay/ui/bulk-action-bar";
import { FrameOfflineNotice } from "../../../shell/frame-offline-notice";
import { Button } from "@lorebay/ui/button";
import { Checkbox, CheckboxIndicator } from "@lorebay/ui/checkbox";
import { Delayed } from "@lorebay/ui/delayed";
import { Link } from "@lorebay/ui/link";
import { LoadMore } from "@lorebay/ui/load-more";
import type { WriteOutcome } from "@lorebay/ui/outcome-line";
import { SearchField } from "@lorebay/ui/search-field";
import { Skeleton } from "@lorebay/ui/skeleton";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import {
  Fragment,
  useContext,
  useId,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { FrameWebBase, PhoneWorkspaceFooter } from "../../../shell/app-frame";
import { useWebSettings } from "../../../shell/web-settings";
import { peopleHref } from "../../people/members/model";
import {
  allowedRouteHref,
  followRouteLink,
  type RouteNavigation,
} from "../../../shell/route-navigation";
import {
  NoListMatches,
  OfflineNotice,
  PageListState,
} from "../../../shell/state-view";
import {
  AgentRosterMore,
  uniqueAgentRows,
  type AgentRosterPage,
} from "../roster-page";
import { useBlockedTaskLabel } from "../my-agents/agent-status-task";
import {
  matchingRegistryAgents,
  registryChoices,
  registryDate,
  registryLastSeenInfo,
  registryStatusTone,
  withRegistryDisconnection,
  type RegistryAgentRecord,
  type RegistryAvailability,
  type RegistryChoices,
  type RegistryDisconnection,
  type RegistryDisconnectPreview,
  type RegistryDisconnectResult,
  type RegistryFilters,
  type RegistryPastRequest,
  type RegistryStatusDetail,
  type RegistryTarget,
} from "./model";
import styles from "./agents-registry-view.module.css";

type RegistryPage = AgentRosterPage & {
  /** Choices span the authorized registry, including those absent from this slice; empty only when the org has no agent. */
  choices: RegistryChoices;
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
  namespace: { id: string; slug: string; name: string };
  activePeopleCount?: number;
  renderFrame: (body: ReactNode, headerAction: ReactNode) => ReactNode;
  onOpenAgent?: (id: string) => void;
  viewerId: string;
  phone: boolean;
  /** Reference time for relative labels, in epoch milliseconds. */
  asOf: number;
  statusDetails?: Readonly<Record<string, RegistryStatusDetail>>;
  pastRequests?: readonly RegistryPastRequest[];
  pastRequestsContinuation?: AgentRosterPage["continuation"];
  /** Loading and failed replace the rows, so pass them only while none are at hand. */
  availability?: RegistryAvailability;
  /** Runs Try again after a failed load; without it the page reloads. */
  onRetry?: () => void;
  /** IDs of the agents picked when the page opens. */
  initialSelection?: readonly string[];
  disconnect?: {
    preview: (
      agents: readonly RegistryTarget[],
    ) => Promise<RegistryDisconnectPreview>;
    /** Resolves with every answer that came back, leaving out agents with none; a rejection means none for any agent. */
    confirm: (
      agents: readonly RegistryTarget[],
    ) => Promise<readonly RegistryDisconnectResult[]>;
  };
  navigation: RouteNavigation;
  agentRegistryTop?: ReactNode;
  membersAction?: ReactNode;
  membersWaiting?: ReactNode;
  /** Where "Add an agent" goes, to the join steps; without it the empty page offers no button. */
  bringInHref?: string;
  agentRegistryRowEnd?: Readonly<Record<string, ReactNode>>;
} & (
  | ({ result: RegistryResult & { page?: undefined } } & Partial<RegistryQuery>)
  | ({ result: RegistryResult & { page: RegistryPage } } & RegistryQuery)
);

type DisconnectReview = {
  agents: readonly RegistryAgentRecord[];
  confirm: NonNullable<AgentsRegistryViewProps["disconnect"]>["confirm"];
} & (
  | { kind: "pending" | "failed" }
  | {
      kind: "ready";
      effects: RegistryDisconnectPreview;
      running?: boolean;
      outcome?: WriteOutcome;
    }
);

type LocalDisconnection = {
  sponsorId: string;
  disconnected: RegistryDisconnection;
};

const harness = ({ vendor }: RegistryAgentRecord) =>
  vendor.harness ?? vendor.code ?? vendor.name;
const sharesName = (
  agent: RegistryAgentRecord,
  others: readonly RegistryAgentRecord[],
) =>
  others.some(
    ({ id, name }) =>
      id !== agent.id && name.toLowerCase() === agent.name.toLowerCase(),
  );
const targets = (agents: readonly RegistryAgentRecord[]) =>
  agents.map(({ id, sponsor }) => ({ id, sponsorId: sponsor.id }));

/** The review as the picks stand now, or nothing once they make it out of date. */
function reviewOf(
  review: DisconnectReview,
  selected: readonly RegistryAgentRecord[],
): DisconnectReview | undefined {
  const agents = review.agents.filter((agent) =>
    selected.some(
      ({ id, name, sponsor }) =>
        id === agent.id &&
        name === agent.name &&
        sponsor.id === agent.sponsor.id,
    ),
  );
  // The rows can turn disconnected before the run answers for every agent.
  if (review.kind === "ready" && review.running) return review;
  if (review.kind === "ready")
    return agents.length ? { ...review, agents } : undefined;
  return agents.length === review.agents.length &&
    agents.length === selected.length
    ? review
    : undefined;
}

/** Keeps each separator with the words before it, so no wrapped line starts with one. */
function Separated({ items }: { items: readonly ReactNode[] }) {
  return items.map((item, index) => (
    <Fragment key={index}>
      {index > 0 && "\u00a0· "}
      <bdi>{item}</bdi>
    </Fragment>
  ));
}

const displayDefaults = {
  facts: {
    work: false,
    tool: false,
    spaces: false,
    lastSeen: false,
    disconnected: false,
  },
};

function RegistryRow({
  agent,
  detail,
  navigation,
  asOf,
  phone,
  facts,
  called,
  id,
  selected,
  onSelect,
  onOpen,
  end,
}: {
  agent: RegistryAgentRecord;
  detail?: RegistryStatusDetail;
  navigation: RouteNavigation;
  asOf: number;
  phone: boolean;
  facts: Readonly<Record<string, boolean>>;
  called: string;
  id: string;
  selected: boolean;
  onSelect?: (checked: boolean) => void;
  onOpen?: () => void;
  end?: ReactNode;
}) {
  const t = useTranslations();
  const format = useFormats();
  const blocked = useBlockedTaskLabel(detail?.blockingTask, navigation);
  const { disconnected, status, sponsor, spaces, vendor, work } = agent;
  const tone = registryStatusTone(status);
  const since =
    typeof detail?.since === "number"
      ? detail.since > 0
        ? format.age(detail.since)
        : undefined
      : detail?.since;
  const label =
    status === "waiting_on" && detail?.who
      ? t("web.agents.myAgents.statusWaitingOnPerson", {
          name: `⁨${detail.who}⁩`,
        })
      : status === "quiet" && since
        ? t("web.agents.myAgents.statusQuietFor", { age: since })
        : t("web.agents.registry.statusLabel", { status });
  const lastSeen = facts.lastSeen && registryLastSeenInfo(agent, asOf);
  const seen =
    lastSeen &&
    ("yesterday" in lastSeen
      ? t("web.agents.registry.yesterday")
      : "day" in lastSeen
        ? registryDate(lastSeen.day, format)
        : format.ago(lastSeen.minutes));

  return (
    <li id={id} tabIndex={-1} className={styles.row}>
      <AgentRow
        variant="roster"
        quiet
        phone={phone}
        agent={{ name: agent.name, harness: harness(agent), tone: agent.tone }}
        sponsor={sponsor.name}
        vendor={vendor.name}
        onOpen={onSelect ? undefined : onOpen}
        selected={selected}
        status={
          disconnected
            ? undefined
            : { label: <span dir="auto">{label}</span>, tone }
        }
        linkedStatus={
          !disconnected && !phone && !onSelect && blocked ? (
            <AgentStatus label={blocked} tone={tone} />
          ) : undefined
        }
        trailing={
          disconnected ? registryDate(disconnected.at, format) : undefined
        }
        facts={
          disconnected
            ? undefined
            : [
                { id: "work", value: facts.work && work },
                { id: "tool", value: facts.tool && vendor.name },
                {
                  id: "spaces",
                  value:
                    facts.spaces &&
                    format.list(
                      spaces.map(({ name }) => name),
                      "and",
                    ),
                },
                { id: "lastSeen", value: seen },
              ].flatMap(({ id, value }) =>
                value ? [{ id, value: <bdi title={value}>{value}</bdi> }] : [],
              )
        }
        selection={
          onSelect && (
            <Checkbox
              className={styles.rowCheckbox}
              aria-label={t("web.agents.registry.selectAgent", {
                name: `⁨${called}⁩`,
              })}
              checked={selected}
              onCheckedChange={(checked) => {
                onSelect(checked === true);
              }}
            >
              <CheckboxIndicator />
            </Checkbox>
          )
        }
      />
      {end}
    </li>
  );
}

export function AgentsRegistryView(props: AgentsRegistryViewProps) {
  const { namespace, viewerId, disconnect } = props;
  const scope = `${encodeURIComponent(namespace.id)}/${encodeURIComponent(viewerId)}/${disconnect ? "manage" : "read"}`;
  return <RegistryScope key={scope} {...props} />;
}

function RowsLoading() {
  const t = useTranslations();
  return (
    <div role="status">
      <Delayed>
        <VisuallyHidden>
          {t("web.agents.registry.loadingAgents")}
        </VisuallyHidden>
        {[1, 2, 3].map((row) => (
          <div key={row} className={styles.loadingRow}>
            <Skeleton className={styles.loadingFace} />
            <Skeleton className={styles.loadingName} />
          </div>
        ))}
      </Delayed>
    </div>
  );
}

function PastRequestsMore({
  continuation,
  empty,
}: {
  continuation: AgentRosterPage["continuation"];
  empty: boolean;
}) {
  const t = useTranslations();
  const ended = continuation.kind === "end";
  const [grew, setGrew] = useState(!ended);
  if (!ended && !grew) setGrew(true);
  if (ended && (empty || !grew)) return null;
  return (
    <LoadMore
      state={continuation.kind}
      onLoad={() => {
        if (!ended) continuation.onLoadMore();
      }}
      label={t("web.agents.registry.loadMoreRequests")}
      loadingLabel={t("web.agents.registry.loadingMoreRequests")}
      failedLabel={t("web.agents.registry.loadMoreRequestsFailed")}
    />
  );
}

function RegistryScope({
  namespace,
  viewerId,
  phone,
  result,
  asOf,
  statusDetails,
  pastRequests,
  pastRequestsContinuation,
  filters: suppliedFilters,
  query: suppliedQuery,
  onFiltersChange,
  onQueryChange,
  availability = "ready",
  onRetry,
  initialSelection = [],
  disconnect,
  navigation,
  agentRegistryTop,
  membersAction,
  membersWaiting,
  activePeopleCount,
  renderFrame,
  onOpenAgent,
  bringInHref,
  agentRegistryRowEnd,
}: AgentsRegistryViewProps) {
  const t = useTranslations();
  const format = useFormats();
  const base = useContext(FrameWebBase);
  const rowId = useId();
  const [defaultFilters, setFilters] = useState<RegistryFilters>({});
  const [defaultQuery, setQuery] = useState("");
  const [picked, setPicked] = useState<readonly RegistryAgentRecord[]>(() =>
    result.items.filter(({ id }) => initialSelection.includes(id)),
  );
  // Once two agents have shared a name, both keep their sponsor in it while the view is open.
  const [shared, setShared] = useState<ReadonlySet<string>>(new Set());
  const [review, setReview] = useState<DisconnectReview>();
  const [disconnected, setDisconnected] = useState(0);
  const [local, setLocal] = useState<ReadonlyMap<string, LocalDisconnection>>(
    () => new Map(),
  );
  const trigger = useRef<HTMLButtonElement>(null);
  const search = useRef<HTMLInputElement>(null);
  const moreButton = useRef<HTMLButtonElement>(null);
  const cancelButton = useRef<HTMLButtonElement>(null);
  const [selecting, setSelecting] = useState(initialSelection.length > 0);
  const [displayOpen, setDisplayOpen] = useState(false);
  const [display, updateDisplay, resetDisplay] = useDisplayChoice({
    listKind: "registry",
    person: viewerId,
    defaults: displayDefaults,
  });
  const searchAfter = useWebSettings().lists.searchAfter;
  const { page } = result;
  const query = suppliedQuery ?? defaultQuery;
  const withReceipt = (agent: RegistryAgentRecord) => {
    const receipt = local.get(agent.id);
    return withRegistryDisconnection(
      agent,
      receipt?.sponsorId === agent.sponsor.id
        ? receipt.disconnected
        : undefined,
    );
  };
  const agents = (page ? uniqueAgentRows(result.items) : result.items).map(
    withReceipt,
  );
  const options = page?.choices ?? registryChoices(agents, format.compare, t);
  const shown = availability === "ready" || availability === "stale";
  const rawFilters = suppliedFilters ?? defaultFilters;
  const listedFilter = (id: keyof RegistryFilters) =>
    options[id].find(({ value }) => value === rawFilters[id])?.value;
  const filters =
    page || !shown
      ? rawFilters
      : {
          sponsor: listedFilter("sponsor"),
          vendor: listedFilter("vendor"),
          space: listedFilter("space"),
          status: listedFilter("status"),
          connection: listedFilter("connection"),
        };
  // A page holds only its matches, so an agent picked before a search keeps its own record.
  const selected = picked.flatMap((agent) => {
    const current =
      agents.find(({ id }) => id === agent.id) ??
      (page || !shown ? withReceipt(agent) : undefined);
    return current && !current.disconnected ? [current] : [];
  });
  const known = [...agents, ...picked];
  const twins = known.filter(
    (agent) => !shared.has(agent.id) && sharesName(agent, known),
  );
  if (twins.length > 0)
    setShared(new Set([...shared, ...twins.map(({ id }) => id)]));
  const visible = page
    ? agents
    : matchingRegistryAgents(agents, query, filters);
  const stale = availability === "stale";
  const narrowed = query.trim() !== "" || Object.values(filters).some(Boolean);
  const liveRows = visible.filter(({ disconnected }) => !disconnected);
  const recent = visible
    .filter(({ disconnected }) => disconnected)
    .sort(
      (one, other) =>
        Date.parse(other.disconnected?.at ?? "") -
        Date.parse(one.disconnected?.at ?? ""),
    );
  const showDisconnected =
    display.facts.disconnected ||
    filters.connection === "disconnected" ||
    liveRows.length === 0;
  const liveTotal =
    page?.total ?? agents.filter(({ disconnected }) => !disconnected).length;
  const showTools = shown && (liveTotal >= searchAfter || narrowed);
  const noAgents = shown && !narrowed && agents.length === 0;
  const membersHref = peopleHref(
    "members",
    { namespace: namespace.slug },
    {
      released: navigation.released,
      restrictedTo: navigation.restrictedTo,
      webBase: base,
    },
  );
  const past = pastRequests?.filter(
    ({ kind, state }) => kind === "approval" && state === "resolved",
  );

  const currentReview = review && reviewOf(review, selected);
  if (review && !currentReview) setReview(undefined);
  // `selected` holds the loaded rows' own records, so it equals `picked` again after one pass.
  if (
    selected.length !== picked.length ||
    selected.some((agent, index) => agent !== picked[index])
  )
    setPicked(selected);

  function listTarget(id: string | undefined) {
    const row = id && document.getElementById(`${rowId}${id}`);
    const target =
      (row && row.querySelector<HTMLElement>("button")) ||
      row ||
      search.current ||
      moreButton.current ||
      null;
    target?.scrollIntoView({ block: "nearest" });
    return target;
  }

  function focusFilters() {
    search.current?.focus();
  }

  function changeQuery(next: string) {
    if (suppliedQuery === undefined) setQuery(next);
    onQueryChange?.(next);
  }

  function changeFilters(next: RegistryFilters) {
    if (suppliedFilters === undefined) setFilters(next);
    onFiltersChange?.(next);
  }

  function clearPicks() {
    setSelecting(false);
    setPicked([]);
    requestAnimationFrame(() => moreButton.current?.focus());
    setDisconnected(0);
  }

  async function preview() {
    if (!disconnect || currentReview?.kind === "pending") return;
    const pending: DisconnectReview = {
      kind: "pending",
      agents: selected,
      confirm: disconnect.confirm,
    };
    const settle = (next: DisconnectReview) => {
      setReview((current) => (current === pending ? next : current));
    };
    setReview(pending);
    try {
      const effects = await disconnect.preview(targets(selected));
      settle({ ...pending, kind: "ready", effects });
    } catch {
      settle({ ...pending, kind: "failed" });
    }
  }

  async function confirm(ready: DisconnectReview & { kind: "ready" }) {
    let results: readonly RegistryDisconnectResult[] = [];
    setReview({ ...ready, running: true, outcome: undefined });
    try {
      results = await ready.confirm(targets(ready.agents));
    } catch {
      // No answer at all reads as one that leaves every agent out.
    }
    const gone = new Map<string, LocalDisconnection>();
    const refusals = new Set<string>();
    let unanswered = 0;
    for (const { id, sponsor } of ready.agents) {
      const answer = results.find((result) => result.id === id);
      if (!answer) unanswered++;
      else if ("disconnected" in answer)
        gone.set(id, {
          sponsorId: sponsor.id,
          disconnected: answer.disconnected,
        });
      else refusals.add(answer.refusal);
    }
    const left = ready.agents.filter(({ id }) => !gone.has(id));
    setLocal((previous) => new Map([...previous, ...gone]));
    setPicked((current) => current.filter(({ id }) => !gone.has(id)));
    setDisconnected((count) => count + gone.size);
    if (!left.length) {
      setSelecting(false);
      setReview(undefined);
      return true;
    }
    setReview({
      ...ready,
      agents: left,
      outcome: {
        kind: unanswered ? "failed" : "refused",
        message: [
          ...(gone.size
            ? [
                t("web.agents.registry.agentsDisconnectedSentence", {
                  count: gone.size,
                }),
              ]
            : []),
          ...refusals,
          ...(unanswered
            ? [
                unanswered === ready.agents.length
                  ? t("web.agents.registry.noAnswer")
                  : t("web.agents.registry.noAnswerFor", {
                      count: unanswered,
                    }),
              ]
            : []),
        ].join(" "),
      },
    });
    return false;
  }

  const selectionBar = disconnect ? (
    <BulkActionBar
      selectedCount={selected.length}
      completion={
        disconnected && !selecting
          ? t("web.agents.registry.agentsDisconnected", { count: disconnected })
          : undefined
      }
      labels={{ cleared: t("web.agents.registry.selectionCleared") }}
      outcome={
        currentReview?.kind === "failed"
          ? {
              kind: "failed",
              message: t("web.agents.registry.previewFailed"),
            }
          : undefined
      }
      actions={
        selected.length > 0 && (
          <BulkAction
            ref={trigger}
            disabled={stale}
            loading={currentReview?.kind === "pending"}
            loadingLabel={t("web.agents.registry.checking")}
            onClick={() => void preview()}
          >
            {t("web.agents.registry.disconnect")}
          </BulkAction>
        )
      }
    />
  ) : null;

  const filterFields: FilterField[] = [
    { id: "sponsor", label: t("web.agents.registry.filterSponsor") },
    { id: "vendor", label: t("web.agents.registry.filterVendor") },
    { id: "space", label: t("web.agents.registry.filterSpace") },
    { id: "status", label: t("web.agents.registry.filterStatus") },
    { id: "connection", label: t("web.agents.registry.filterConnection") },
  ].flatMap(({ id, label }) => {
    const key = id as keyof RegistryFilters;
    const choices = options[key].filter(
      ({ value, count }) => count !== 0 || filters[key] === value,
    );
    return choices.length
      ? [{ id, label, options: choices, single: true }]
      : [];
  });
  const displayFacts = [
    ...(!phone
      ? [
          { id: "work", label: t("web.agents.registry.factWork") },
          { id: "tool", label: t("web.agents.myAgents.factTool") },
          { id: "spaces", label: t("web.agents.myAgents.spaces") },
          { id: "lastSeen", label: t("web.agents.myAgents.factLastSeen") },
        ]
      : []),
    { id: "disconnected", label: t("web.agents.myAgents.factDisconnected") },
  ].map((fact) => ({ ...fact, shown: Boolean(display.facts[fact.id]) }));

  function renderRows(records: readonly RegistryAgentRecord[]) {
    const rows = (
      <ul className={styles.rows} role="list">
        {records.map((agent) => {
          const checked = selected.some(({ id }) => id === agent.id);
          const called = shared.has(agent.id)
            ? t("web.agents.registry.sponsorsAgent", {
                sponsor: `⁨${agent.sponsor.name}⁩`,
                agent: `⁨${agent.name}⁩`,
              })
            : agent.name;
          return (
            <RegistryRow
              key={agent.id}
              id={`${rowId}${agent.id}`}
              agent={agent}
              called={called}
              detail={statusDetails?.[agent.id]}
              navigation={navigation}
              asOf={asOf}
              phone={phone}
              facts={display.facts}
              selected={checked}
              end={agentRegistryRowEnd?.[agent.id]}
              onOpen={
                !selecting && onOpenAgent
                  ? () => {
                      onOpenAgent(agent.id);
                    }
                  : undefined
              }
              onSelect={
                selecting && !agent.disconnected
                  ? (checked) => {
                      setDisconnected(0);
                      setPicked(
                        checked
                          ? [...selected, agent]
                          : selected.filter(({ id }) => id !== agent.id),
                      );
                    }
                  : undefined
              }
            />
          );
        })}
      </ul>
    );
    return phone ? rows : <Card className={styles.card}>{rows}</Card>;
  }

  const canSelect = Boolean(disconnect && (liveTotal || selected.length));
  const headingActions = shown && !noAgents && (
    <div className={styles.headActions}>
      <DisplayMenu
        presentation={phone ? "sheet" : "popover"}
        open={displayOpen}
        onOpenChange={setDisplayOpen}
        finalFocus={phone ? () => moreButton.current : undefined}
        triggerLabel={t("web.agents.myAgents.display")}
        facts={displayFacts}
        changed={displayFacts.some(({ shown }) => shown)}
        onFactChange={(id, shown) => {
          updateDisplay({ facts: { [id]: shown } });
        }}
        onReset={resetDisplay}
      />
      {selecting ? (
        <Button
          ref={cancelButton}
          size={phone ? "touch" : "md"}
          onClick={clearPicks}
        >
          {t("web.agents.registry.cancel")}
        </Button>
      ) : (
        (canSelect || phone) && (
          <Menu presentation={phone ? "sheet" : "popover"}>
            <MenuTrigger
              render={
                <IconButton
                  ref={moreButton}
                  icon={Ellipsis}
                  label={t("web.agents.myAgents.moreAgentActions")}
                  size={phone ? "touch" : "md"}
                />
              }
            />
            <MenuContent align="end">
              {phone && (
                <MenuItem
                  onSelect={() => {
                    setDisplayOpen(true);
                  }}
                >
                  {t("web.agents.myAgents.display")}
                </MenuItem>
              )}
              {canSelect && (
                <MenuItem
                  onSelect={() => {
                    setDisconnected(0);
                    setSelecting(true);
                    requestAnimationFrame(() => cancelButton.current?.focus());
                  }}
                >
                  {t("web.agents.registry.select")}
                </MenuItem>
              )}
            </MenuContent>
          </Menu>
        )
      )}
      {membersAction}
    </div>
  );

  return renderFrame(
    <section
      className={styles.stage}
      aria-label={t("web.agents.registry.membersLabel")}
    >
      {agentRegistryTop}
      {membersWaiting}
      {stale ? <OfflineNotice onRetry={onRetry} /> : <FrameOfflineNotice />}
      {membersHref && (
        <SegmentedControl
          aria-label={t("web.agents.registry.membersLabel")}
          value="agents"
          className={styles.switch}
          onValueChange={(value) => {
            if (value === "people") {
              if (navigation.onNavigate) navigation.onNavigate(membersHref);
              else window.location.assign(membersHref);
            }
          }}
        >
          <SegmentedControlIndicator />
          <SegmentedControlItem value="people">
            {activePeopleCount === undefined
              ? t("web.agents.registry.people")
              : t("web.agents.registry.peopleCount", {
                  count: activePeopleCount,
                })}
          </SegmentedControlItem>
          <SegmentedControlItem value="agents">
            {t("web.agents.registry.agentsCount", { count: liveTotal })}
          </SegmentedControlItem>
        </SegmentedControl>
      )}
      {showTools && (
        <div className={styles.filters}>
          <SearchField
            className={styles.search}
            data-section-search
            inputRef={search}
            label={t("web.agents.registry.searchAgents")}
            placeholder={t("web.agents.registry.searchAgents")}
            value={query}
            onValueChange={changeQuery}
          />
          {filterFields.length > 0 && (
            <FilterBar
              variant={phone ? "staged" : "menu"}
              triggerLabel={t("web.agents.myAgents.filter")}
              {...(phone ? {} : { clearInMenu: true })}
              fields={filterFields}
              value={Object.fromEntries(
                Object.entries(filters).map(([key, value]) => [
                  key,
                  value ? [value] : [],
                ]),
              )}
              onValueChange={(value) => {
                changeFilters(
                  Object.fromEntries(
                    Object.entries(value).map(([key, values]) => [
                      key,
                      values[0],
                    ]),
                  ),
                );
              }}
            />
          )}
        </div>
      )}
      <div className={styles.list}>
        {availability === "loading" ? (
          <RowsLoading />
        ) : availability === "failed" ? (
          <PageListState
            pose="error"
            title={t("web.agents.registry.loadFailedTitle")}
            line={t("web.agents.registry.loadFailedLine")}
            action={{
              label: t("web.agents.registry.tryAgain"),
              onClick: () => {
                if (onRetry) onRetry();
                else window.location.reload();
              },
            }}
          />
        ) : noAgents ? (
          <PageListState
            title={t("web.agents.registry.noAgentsYet")}
            line={t("web.agents.registry.noAgentsYetLine")}
            action={
              bringInHref && !stale
                ? {
                    label: t("web.agents.myAgents.addAgent"),
                    onClick: () => navigation.onNavigate?.(bringInHref),
                  }
                : undefined
            }
          />
        ) : (
          <>
            {liveRows.length > 0 && renderRows(liveRows)}
            {showDisconnected && recent.length > 0 && (
              <section className={styles.disconnected}>
                <h2>{t("web.agents.myAgents.factDisconnected")}</h2>
                {renderRows(recent)}
              </section>
            )}
            {!visible.length &&
              (page && page.continuation.kind !== "end" ? (
                <p className={styles.empty} role="status">
                  {t("web.agents.registry.noneSoFar")}
                </p>
              ) : (
                <NoListMatches
                  message={t("web.agents.registry.noMatch")}
                  onClear={() => {
                    focusFilters();
                    changeQuery("");
                    changeFilters({});
                  }}
                />
              ))}
          </>
        )}
        {!phone && selectionBar}
      </div>
      {page && shown && (
        <AgentRosterMore
          key={JSON.stringify([query, filters])}
          continuation={page.continuation}
          narrowed={narrowed}
          empty={visible.length === 0}
          onNoMatch={focusFilters}
        />
      )}
      {shown &&
        ((past && past.length > 0) ||
          (pastRequestsContinuation &&
            pastRequestsContinuation.kind !== "end")) && (
          <Disclosure className={styles.history}>
            <DisclosureTrigger variant="row">
              {t("web.agents.registry.pastRequestsAndOks")}
              {past?.length ? (
                <span className={styles.historyCount}>
                  {format.number(past.length)}
                  {pastRequestsContinuation?.kind !== "end" &&
                  pastRequestsContinuation
                    ? "+"
                    : ""}
                </span>
              ) : null}
            </DisclosureTrigger>
            <DisclosurePanel>
              {past && past.length > 0 && (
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
                        <Separated
                          items={[
                            destination ? (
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
                            ),
                            decision,
                          ]}
                        />
                      </li>
                    );
                  })}
                </ul>
              )}
              {pastRequestsContinuation && (
                <PastRequestsMore
                  continuation={pastRequestsContinuation}
                  empty={!past?.length}
                />
              )}
            </DisclosurePanel>
          </Disclosure>
        )}
      {currentReview?.kind === "ready" && (
        <AgentDepartureDialog
          presentation={phone ? "full" : "dialog"}
          departure={{
            organization: namespace.name,
            agents: currentReview.agents.map((agent) => ({
              id: agent.id,
              name: agent.name,
              sponsor: shared.has(agent.id) ? agent.sponsor.name : undefined,
              harness: harness(agent),
              stops:
                currentReview.effects.agents.find(({ id }) => id === agent.id)
                  ?.stops ?? [],
            })),
            access: currentReview.effects.access,
            stays: currentReview.effects.stays ?? [
              t("web.agents.registry.sharedRecordsStays", {
                sponsors: format.list(
                  Array.from(
                    new Set(
                      currentReview.agents.map(
                        ({ sponsor }) => `\u2068${sponsor.name}\u2069`,
                      ),
                    ),
                  ),
                  "and",
                ),
              }),
            ],
            stopPrompt: currentReview.effects.stopPrompt,
          }}
          outcome={currentReview.outcome}
          disabled={stale}
          finalFocus={() => {
            const button = trigger.current;
            // The bar takes no focus once its last pick is gone.
            return button && !button.closest("[inert]")
              ? button
              : listTarget(currentReview.agents.at(-1)?.id);
          }}
          onClose={() => {
            setReview(undefined);
          }}
          onConfirm={() => confirm(currentReview)}
        />
      )}
      {phone && disconnect && (selected.length > 0 || disconnected > 0) && (
        <PhoneWorkspaceFooter>
          <div className={styles.workspaceDock}>{selectionBar}</div>
        </PhoneWorkspaceFooter>
      )}
    </section>,
    headingActions || membersAction,
  );
}
