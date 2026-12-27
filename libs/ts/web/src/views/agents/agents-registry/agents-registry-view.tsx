"use client";

import { useTranslations } from "#translator";
import { useFormats } from "@lorebay/ui/format";
import type { Translate } from "@lorebay/ui/messages";
import {
  AgentDepartureDialog,
  RegistryAgentFacts,
  RegistryAgentStatus,
  RegistryList,
  RegistryListRow,
} from "@lorebay/ui/agent-registry";
import { BulkAction, BulkActionBar } from "@lorebay/ui/bulk-action-bar";
import { FrameOfflineNotice } from "../../../shell/frame-offline-notice";
import { Button } from "@lorebay/ui/button";
import { Checkbox, CheckboxIndicator } from "@lorebay/ui/checkbox";
import { Delayed } from "@lorebay/ui/delayed";
import { Link } from "@lorebay/ui/link";
import { LoadMore } from "@lorebay/ui/load-more";
import type { WriteOutcome } from "@lorebay/ui/outcome-line";
import {
  PhoneSheet,
  PhoneSheetAction,
  PhoneSheetContent,
} from "@lorebay/ui/phone-sheet";
import { SearchField } from "@lorebay/ui/search-field";
import { Skeleton } from "@lorebay/ui/skeleton";
import { StatusLabel } from "@lorebay/ui/status-label";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import {
  Fragment,
  useContext,
  useEffect,
  useId,
  useRef,
  useState,
  type ReactNode,
  type RefObject,
} from "react";
import { FrameWebBase, PhoneWorkspaceFooter } from "../../../shell/app-frame";
import { Choice } from "../../../shell/dialog-parts";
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
  agentRegistryStatus,
  matchingRegistryAgents,
  registryAgeMinutes,
  registryChoices,
  registryCounts,
  registryDate,
  registryLastSeenInfo,
  registryStatus,
  withRegistryDisconnection,
  type RegistryAgentRecord,
  type RegistryAvailability,
  type RegistryChoices,
  type RegistryCounts,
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
  counts?: RegistryCounts;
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
  backHref?: string;
  onBack?: () => void;
  agentRegistryTop?: ReactNode;
  /** Where "Bring an agent in" goes, to the join steps; without it the empty page offers no button. */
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

const harness = ({ vendor }: RegistryAgentRecord) => vendor.code ?? vendor.name;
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

function RegistrySummary({
  total,
  sponsors,
  vendors = [],
  statuses = [],
  disconnected,
}: RegistryCounts & { total: number }) {
  const t = useTranslations();
  const format = useFormats();
  const states = [
    ...statuses.map(({ count, status, who }) => {
      const stateLabel = t("web.agents.registry.statusSummaryLabel", {
        status,
        hasWho: who ? "yes" : "no",
        who: who ?? "",
      });
      return t("web.agents.registry.statusSummary", {
        count: format.number(count),
        label: stateLabel,
      });
    }),
    ...(disconnected
      ? [
          t("web.agents.registry.disconnectedLast30Days", {
            count: disconnected,
          }),
        ]
      : []),
  ];
  return (
    <div className={styles.summary}>
      <p>
        <Separated
          items={[
            sponsors
              ? t("web.agents.registry.agentsRunByPeople", {
                  agents: total,
                  sponsors,
                })
              : t("web.agents.registry.agentCount", { count: total }),
            ...vendors.map(({ label, count }) =>
              t("web.agents.registry.vendorCount", {
                label,
                count: format.number(count),
              }),
            ),
          ]}
        />
      </p>
      {states.length > 0 && (
        <p>
          <Separated items={states} />
        </p>
      )}
    </div>
  );
}

function RegistryFiltersBar({
  options,
  filters,
  onChange,
  query,
  searchRef,
  onQuery,
  phone,
  filterButton,
  activeFilterCount,
}: {
  options: RegistryChoices;
  filters: RegistryFilters;
  onChange: (filters: RegistryFilters) => void;
  query: string;
  searchRef: RefObject<HTMLInputElement | null>;
  onQuery: (query: string) => void;
  phone: boolean;
  filterButton: RefObject<HTMLButtonElement | null>;
  activeFilterCount: number;
}) {
  const t = useTranslations();
  const [open, setOpen] = useState(false);
  const menus = [
    {
      id: "sponsor",
      label: t("web.agents.registry.filterSponsor"),
      any: t("web.agents.registry.filterSponsorAny"),
      search: t("web.agents.registry.filterSponsorSearch"),
    },
    {
      id: "vendor",
      label: t("web.agents.registry.filterVendor"),
      any: t("web.agents.registry.filterVendorAny"),
      search: undefined,
    },
    {
      id: "space",
      label: t("web.agents.registry.filterSpace"),
      any: t("web.agents.registry.filterSpaceAny"),
      search: t("web.agents.registry.filterSpaceSearch"),
    },
    {
      id: "status",
      label: t("web.agents.registry.filterStatus"),
      any: t("web.agents.registry.filterStatusAny"),
      search: undefined,
    },
    {
      id: "connection",
      label: t("web.agents.registry.filterConnection"),
      any: t("web.agents.registry.filterConnectionAny"),
      search: undefined,
    },
  ] as const;
  function filterFields(inSheet: boolean) {
    return (
      <>
        <SearchField
          data-section-search=""
          inputRef={searchRef}
          className={inSheet ? styles.sheetField : styles.search}
          label={t("web.agents.registry.searchAgents")}
          placeholder={t("web.agents.registry.searchAgents")}
          value={query}
          onValueChange={onQuery}
        />
        {menus.map(({ id, label, any, search }) => {
          const value = filters[id] ?? "";
          const listed = [{ value: "", label: any }, ...options[id]];
          return (
            <div
              className={inSheet ? styles.sheetField : styles.filter}
              key={id}
            >
              <Choice
                named
                label={label}
                phone={phone}
                search={search}
                value={value}
                choices={
                  listed.some((choice) => choice.value === value)
                    ? listed
                    : [
                        ...listed,
                        {
                          value,
                          label: t("web.agents.registry.currentFilter"),
                        },
                      ]
                }
                onChange={(next) => {
                  onChange({ ...filters, [id]: next || undefined });
                }}
              />
            </div>
          );
        })}
      </>
    );
  }
  if (phone) {
    return (
      <div
        className={styles.filters}
        role="group"
        aria-label={t("web.agents.registry.agentFilters")}
      >
        <Button
          ref={filterButton}
          className={styles.filterButton}
          type="button"
          variant="secondary"
          size="touch"
          onClick={() => {
            setOpen(true);
          }}
        >
          {activeFilterCount > 0
            ? t("web.agents.registry.filtersWithCount", {
                count: activeFilterCount,
              })
            : t("web.agents.registry.filters")}
        </Button>
        <PhoneSheet open={open} onOpenChange={setOpen}>
          <PhoneSheetContent
            title={t("web.agents.registry.searchAndFilterAgents")}
            finalFocus={() => filterButton.current}
          >
            <div className={styles.sheetBody}>
              <div className={styles.sheetFields}>{filterFields(true)}</div>
              <PhoneSheetAction variant="primary">
                {t("web.agents.registry.done")}
              </PhoneSheetAction>
            </div>
          </PhoneSheetContent>
        </PhoneSheet>
      </div>
    );
  }
  return (
    <div
      className={styles.filters}
      role="group"
      aria-label={t("web.agents.registry.agentFilters")}
    >
      {filterFields(false)}
    </div>
  );
}

const shownSpaces = 3;

function RegistrySpaces({
  spaces,
  private_spaces,
}: Pick<RegistryAgentRecord, "spaces" | "private_spaces">) {
  const t = useTranslations();
  const [all, setAll] = useState(false);
  const rest = spaces.length - shownSpaces;
  const names = (all ? spaces : spaces.slice(0, shownSpaces)).map(
    ({ name }) => name,
  );
  return (
    <>
      <Separated items={names} />
      {private_spaces > 0 && (
        <>
          {names.length > 0 && ", "}
          <bdi>
            {t("web.agents.registry.privateSpacesMore", {
              count: private_spaces,
            })}
          </bdi>
        </>
      )}
      {rest > 0 && (
        <>
          {" "}
          <Link
            render={<button type="button" />}
            aria-expanded={all}
            onClick={() => {
              setAll(!all);
            }}
          >
            {all
              ? t("web.agents.registry.showLess")
              : t("web.agents.registry.showMore", {
                  count: rest,
                })}
          </Link>
        </>
      )}
    </>
  );
}

function registryStatusWords({
  agent,
  disconnectedText,
  placed,
  t,
}: {
  agent: RegistryAgentRecord;
  disconnectedText: string | undefined;
  placed: boolean;
  t: Translate;
}) {
  if (disconnectedText !== undefined) return disconnectedText;
  if (agent.status === "idle" && !placed)
    return t("web.agents.registry.idleNoSpace");
  return t("web.agents.registry.statusLabel", { status: agent.status });
}

function useRegistryFactsModel({
  agent,
  detail,
  navigation,
  viewerId,
  asOf,
}: {
  agent: RegistryAgentRecord;
  detail?: RegistryStatusDetail;
  navigation: RouteNavigation;
  viewerId: string;
  asOf: number;
}) {
  const t = useTranslations();
  const blocked = useBlockedTaskLabel(detail?.blockingTask, navigation);
  const format = useFormats();
  const { disconnected, spaces, private_spaces } = agent;
  const lastSeen = registryLastSeenInfo(agent, asOf);
  const seen = !lastSeen
    ? undefined
    : "yesterday" in lastSeen
      ? t("web.agents.registry.seen", { yesterday: "yes", time: "" })
      : t("web.agents.registry.seen", {
          yesterday: "no",
          time:
            "day" in lastSeen
              ? registryDate(lastSeen.day, format)
              : format.ago(lastSeen.minutes),
        });
  const date = disconnected ? registryDate(disconnected.at, format) : undefined;
  const { object, state } = agentRegistryStatus(agent.status);
  const placed = spaces.length > 0 || private_spaces > 0;
  const since =
    typeof detail?.since === "string"
      ? detail.since
      : typeof detail?.since === "number"
        ? detail.since === 0
          ? undefined
          : format.age(detail.since)
        : agent.status === "idle"
          ? (() => {
              const minutes = registryAgeMinutes(agent.last_task_at, asOf);
              return minutes === undefined || minutes === 0
                ? undefined
                : format.age(minutes);
            })()
          : undefined;
  const disconnectedText = disconnected
    ? t("web.agents.registry.disconnected", {
        actor: disconnected.by === viewerId ? "you" : disconnected.actor.kind,
        name:
          disconnected.actor.kind === "person"
            ? `\u2068${disconnected.actor.name}\u2069`
            : "",
        brand: t("brand"),
        hasDate: date ? "yes" : "no",
        date: date ?? "",
      })
    : undefined;
  const plainStatus =
    disconnectedText !== undefined ? (
      disconnectedText
    ) : agent.status === "idle" && !placed ? (
      t("web.agents.registry.idleNoSpace")
    ) : (
      <StatusLabel
        object={object}
        state={state}
        who={detail?.who}
        since={since}
      />
    );
  const statusText = registryStatusWords({
    agent,
    disconnectedText,
    placed,
    t,
  });
  return {
    seen,
    placed,
    spaces,
    private_spaces,
    blocked,
    plainStatus,
    statusText,
  };
}

function RegistryAgentSheet({
  agent,
  called,
  detail,
  navigation,
  viewerId,
  asOf,
  rowId,
  onClose,
}: {
  agent: RegistryAgentRecord;
  called: string;
  detail?: RegistryStatusDetail;
  navigation: RouteNavigation;
  viewerId: string;
  asOf: number;
  rowId: string;
  onClose: () => void;
}) {
  const t = useTranslations();
  const { seen, placed, spaces, private_spaces, blocked, plainStatus } =
    useRegistryFactsModel({ agent, detail, navigation, viewerId, asOf });
  return (
    <PhoneSheet
      open
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
    >
      <PhoneSheetContent
        title={called}
        finalFocus={() =>
          document
            .getElementById(`${rowId}${agent.id}`)
            ?.querySelector<HTMLElement>("[data-registry-open]") ?? null
        }
      >
        <div className={styles.sheetFacts}>
          <RegistryAgentFacts
            agent={{ name: agent.name, harness: harness(agent) }}
            vendor={agent.vendor.name}
            sponsor={agent.sponsor.name}
            status={
              <RegistryAgentStatus
                state={registryStatus(agent)}
                status={blocked ?? plainStatus}
              />
            }
            seen={seen}
            spaces={
              placed && (
                <RegistrySpaces
                  spaces={spaces}
                  private_spaces={private_spaces}
                />
              )
            }
          />
          <PhoneSheetAction variant="primary">
            {t("web.agents.registry.done")}
          </PhoneSheetAction>
        </div>
      </PhoneSheetContent>
    </PhoneSheet>
  );
}

function RegistryRow({
  agent,
  detail,
  navigation,
  viewerId,
  asOf,
  id,
  selected,
  onSelect,
  onOpenDetails,
  end,
  called,
  phone,
}: {
  agent: RegistryAgentRecord;
  called: string;
  detail?: RegistryStatusDetail;
  navigation: RouteNavigation;
  viewerId: string;
  asOf: number;
  id: string;
  selected: boolean;
  onSelect?: (checked: boolean) => void;
  onOpenDetails?: () => void;
  end?: ReactNode;
  phone: boolean;
}) {
  const t = useTranslations();
  const {
    seen,
    placed,
    spaces,
    private_spaces,
    blocked,
    plainStatus,
    statusText,
  } = useRegistryFactsModel({ agent, detail, navigation, viewerId, asOf });
  const { disconnected } = agent;
  const facts = (
    <RegistryAgentFacts
      compact={phone && Boolean(onOpenDetails)}
      agent={{ name: agent.name, harness: harness(agent) }}
      vendor={agent.vendor.name}
      sponsor={agent.sponsor.name}
      status={
        <RegistryAgentStatus
          state={registryStatus(agent)}
          status={
            phone && onOpenDetails ? plainStatus : (blocked ?? plainStatus)
          }
        />
      }
      seen={seen}
      spaces={
        placed && (
          <RegistrySpaces spaces={spaces} private_spaces={private_spaces} />
        )
      }
    />
  );
  return (
    <RegistryListRow
      role="listitem"
      id={id}
      tabIndex={-1}
      selected={selected}
      selection={
        onSelect ? (
          disconnected ? (
            <span className={styles.selectionSpacer} aria-hidden="true" />
          ) : (
            <Checkbox
              className={phone ? styles.touchCheckbox : undefined}
              aria-label={t("web.agents.registry.selectAgent", {
                name: `\u2068${called}\u2069`,
              })}
              checked={selected}
              onCheckedChange={(checked) => {
                onSelect(checked === true);
              }}
            >
              <CheckboxIndicator />
            </Checkbox>
          )
        ) : undefined
      }
      end={end}
    >
      {phone && onOpenDetails ? (
        <button
          type="button"
          data-registry-open=""
          className={styles.phoneRowButton}
          aria-label={`${called}, ${statusText}`}
          onClick={onOpenDetails}
        >
          {facts}
        </button>
      ) : (
        facts
      )}
    </RegistryListRow>
  );
}

export function AgentsRegistryView(props: AgentsRegistryViewProps) {
  const { namespace, viewerId, disconnect } = props;
  const scope = `${encodeURIComponent(namespace.id)}/${encodeURIComponent(viewerId)}/${disconnect ? "manage" : "read"}`;
  return <RegistryScope key={scope} {...props} />;
}

function SummaryLoading() {
  return (
    <div className={styles.summary} aria-hidden="true">
      {[1, 2].map((line) => (
        <div className={styles.loadingLine} key={line}>
          <Delayed className={styles.loadingBar}>
            <Skeleton />
          </Delayed>
        </div>
      ))}
    </div>
  );
}

function RowsLoading({ selectable }: { selectable: boolean }) {
  const t = useTranslations();
  return (
    <div role="status">
      <Delayed>
        <VisuallyHidden>
          {t("web.agents.registry.loadingAgents")}
        </VisuallyHidden>
        <RegistryList>
          {[1, 2, 3].map((row) => (
            <RegistryListRow
              key={row}
              selection={
                selectable ? (
                  <Skeleton className={styles.loadingCheckbox} />
                ) : undefined
              }
            >
              <span className={styles.loadingRow}>
                <Skeleton className={styles.loadingFace} />
                <Skeleton className={styles.loadingName} />
                <Skeleton className={styles.loadingName} />
                <Skeleton className={styles.loadingName} />
              </span>
            </RegistryListRow>
          ))}
        </RegistryList>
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
  const filterButton = useRef<HTMLButtonElement>(null);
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
  const [detailAgentId, setDetailAgentId] = useState<string>();
  const detailAgent =
    phone && detailAgentId
      ? visible.find(({ id }) => id === detailAgentId)
      : undefined;
  if (detailAgentId && !detailAgent) setDetailAgentId(undefined);
  const lastDetailId = useRef<string | undefined>(undefined);
  useEffect(() => {
    const previous = lastDetailId.current;
    lastDetailId.current = detailAgent?.id;
    if (
      previous &&
      !detailAgent &&
      !visible.some(({ id }) => id === previous)
    ) {
      if (phone) filterButton.current?.focus();
      else search.current?.focus();
    }
  }, [detailAgent, visible, phone]);
  const counts = page ? page.counts : registryCounts(agents, statusDetails);
  const stale = availability === "stale";
  const narrowed =
    query.trim() !== "" || Object.values(filters).some((value) => value);
  const activeFilterCount =
    Object.values(filters).filter((value) => Boolean(value)).length +
    (query.trim() !== "" ? 1 : 0);
  // Unpaged sample lists treat missing sponsors as empty; paged lists trust the query.
  const noAgents = page
    ? shown && !narrowed && agents.length === 0
    : shown && agents.length === 0 && options.sponsor.length === 0;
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
      (row && row.querySelector<HTMLElement>('[role="checkbox"]')) ||
      row ||
      search.current ||
      filterButton.current ||
      null;
    target?.scrollIntoView({ block: "nearest" });
    return target;
  }

  function focusFilters() {
    if (phone) filterButton.current?.focus();
    else search.current?.focus();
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
    listTarget(picked.at(-1)?.id)?.focus();
    setPicked([]);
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
      labels={{
        cleared: disconnected
          ? t("web.agents.registry.agentsDisconnected", {
              count: disconnected,
            })
          : t("web.agents.registry.selectionCleared"),
      }}
      outcome={
        currentReview?.kind === "failed"
          ? {
              kind: "failed",
              message: t("web.agents.registry.previewFailed"),
            }
          : undefined
      }
      actions={
        <>
          <BulkAction variant="ghost" onClick={clearPicks}>
            {t("web.agents.registry.cancel")}
          </BulkAction>
          <BulkAction
            ref={trigger}
            disabled={stale}
            loading={currentReview?.kind === "pending"}
            loadingLabel={t("web.agents.registry.checking")}
            onClick={() => void preview()}
          >
            {t("web.agents.registry.disconnect")}
          </BulkAction>
        </>
      }
    />
  ) : null;

  return (
    <section
      className={styles.stage}
      aria-label={t("web.agents.registry.sectionTitle")}
      data-page-empty={(noAgents && !agentRegistryTop) || undefined}
    >
      {agentRegistryTop}
      {stale ? <OfflineNotice onRetry={onRetry} /> : <FrameOfflineNotice />}
      {noAgents ? (
        <PageListState
          title={t("web.agents.registry.noAgentsYet")}
          line={t("web.agents.registry.noAgentsYetLine", {
            namespace: `\u2068${namespace.name}\u2069`,
          })}
          action={
            bringInHref && !stale
              ? {
                  label: t("web.agents.registry.bringAnAgentIn"),
                  onClick: () => {
                    navigation.onNavigate?.(bringInHref);
                  },
                }
              : undefined
          }
        />
      ) : (
        <>
          {shown || page?.counts ? (
            <RegistrySummary
              total={
                page?.total ??
                agents.filter((agent) => !agent.disconnected).length
              }
              {...counts}
            />
          ) : (
            availability === "loading" && <SummaryLoading />
          )}
          <RegistryFiltersBar
            options={options}
            filters={filters}
            query={query}
            searchRef={search}
            onQuery={changeQuery}
            onChange={changeFilters}
            phone={phone}
            filterButton={filterButton}
            activeFilterCount={activeFilterCount}
          />
          <div className={styles.list}>
            {availability === "loading" ? (
              <RowsLoading selectable={Boolean(disconnect)} />
            ) : availability === "failed" ? (
              <PageListState
                pose="error"
                title={t("web.agents.registry.loadFailedTitle")}
                line={t("web.agents.registry.loadFailedLine")}
                action={{
                  label: t("web.agents.registry.tryAgain"),
                  onClick: () => {
                    focusFilters();
                    if (onRetry) onRetry();
                    else window.location.reload();
                  },
                }}
              />
            ) : visible.length ? (
              <RegistryList role="list">
                {visible.map((agent) => (
                  <RegistryRow
                    key={agent.id}
                    id={`${rowId}${agent.id}`}
                    agent={agent}
                    called={
                      shared.has(agent.id)
                        ? t("web.agents.registry.sponsorsAgent", {
                            sponsor: `\u2068${agent.sponsor.name}\u2069`,
                            agent: `\u2068${agent.name}\u2069`,
                          })
                        : agent.name
                    }
                    detail={statusDetails?.[agent.id]}
                    navigation={navigation}
                    viewerId={viewerId}
                    asOf={asOf}
                    selected={selected.some(({ id }) => id === agent.id)}
                    phone={phone}
                    end={agentRegistryRowEnd?.[agent.id]}
                    onOpenDetails={
                      phone
                        ? () => {
                            setDetailAgentId(agent.id);
                          }
                        : undefined
                    }
                    onSelect={
                      disconnect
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
                ))}
              </RegistryList>
            ) : page && page.continuation.kind !== "end" ? (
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
        </>
      )}
      {shown &&
        !noAgents &&
        ((past && past.length > 0) ||
          (pastRequestsContinuation &&
            pastRequestsContinuation.kind !== "end")) && (
          <section
            className={styles.history}
            aria-label={t("web.agents.registry.pastRequestsAndOks")}
          >
            <h2>{t("web.agents.registry.pastRequestsAndOks")}</h2>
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
          </section>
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
            setDisconnected(0);
          }}
          onConfirm={() => confirm(currentReview)}
        />
      )}
      {phone && detailAgent && (
        <RegistryAgentSheet
          agent={detailAgent}
          called={
            shared.has(detailAgent.id)
              ? t("web.agents.registry.sponsorsAgent", {
                  sponsor: `\u2068${detailAgent.sponsor.name}\u2069`,
                  agent: `\u2068${detailAgent.name}\u2069`,
                })
              : detailAgent.name
          }
          detail={statusDetails?.[detailAgent.id]}
          navigation={navigation}
          viewerId={viewerId}
          asOf={asOf}
          rowId={rowId}
          onClose={() => {
            setDetailAgentId(undefined);
          }}
        />
      )}
      {phone && disconnect && (selected.length > 0 || disconnected > 0) && (
        <PhoneWorkspaceFooter>
          <div className={styles.workspaceDock}>{selectionBar}</div>
        </PhoneWorkspaceFooter>
      )}
    </section>
  );
}
