import type { FilterSelections } from "@lorebay/ui/filter-bar";
import type { WriteOutcome } from "@lorebay/ui/outcome-line";
import { world } from "@lorebay/ui/story-data";
import { useState } from "react";
import { routePath } from "../routes";
import type {
  InboxOrder,
  InboxSelection,
  InboxStatus,
  InboxTab,
  InboxWriteReceipt,
  OlderStatus,
} from "../views/catch-up/notifications/inbox/inbox-model";
import { InboxView } from "../views/catch-up/notifications/inbox/inbox-view";
import { TakeBackDialog } from "../views/spaces/requests/take-back-dialog";
import type { ClosedQuestion, Outcome } from "../views/spaces/requests/request";
import { useStoryRevision } from "./story-revision";
import { SampleAppFrame } from "./frame-search";
import { sampleCounts, sampleNavigation, sharedFrame } from "./frame";
import {
  activityTime,
  decisionActions,
  requests,
  spaceHref,
  spaceNames,
  updateKinds,
  updates,
} from "./inbox";
import { inboxStoryIdentity } from "./inbox-identity";

const { actors, provenance } = inboxStoryIdentity(requests);

const spaces = Object.fromEntries(
  Object.entries(spaceNames).map(([id, name]) => [
    id,
    { name, href: spaceHref(id) },
  ]),
);
const longSpace = {
  value: "field-operations",
  label: "Field Operations and Customer Enablement",
};
const manySpaces = [
  longSpace,
  ...world.spaces.map(({ id, name }) => ({ value: id, label: name })),
  ...[
    "Annual plans",
    "Brand refresh",
    "Finance close",
    "Hiring",
    "Packaging",
    "Partner program",
    "Retail pilots",
    "Security reviews",
    "Support playbooks",
    "Website",
  ].map((label) => ({
    value: label.toLowerCase().replaceAll(" ", "-"),
    label,
  })),
];
const noAnswer = "Lorebay couldn’t get the result of this change.";
const failures = [
  { id: "R-31", action: "Your decision" },
  { id: "R-32", action: "Your decision" },
  { id: "mark-all", action: "Mark all read" },
];
const effects = [
  "Returns G-7 to Proposed",
  "Cancels 4 planned tasks",
  "Reopens R-31",
  "Removes 2 Knowledge entries: Crew plan limits and Phone support hours for teams in several time zones",
  "Ends Harbor’s work on T-41",
  "Withdraws the note to Dana Brooks",
  "Marks Q4 customer stories as not started",
  "Reopens T-89 for another review",
];

export type InboxStatesStoryProps = {
  phone?: boolean;
  tab?: InboxTab;
  filters?: FilterSelections;
  count?: number;
  blocking?: number;
  older?: OlderStatus;
  /** Presses that fail before a page loads. */
  olderFailures?: number;
  status?: InboxStatus;
  readError?: string;
  receipt?: InboxWriteReceipt;
  failedWrites?: number;
  /** Opens the take-back dialog with this many effects. */
  takeBack?: number;
  takeBackEnds?: WriteOutcome["kind"];
  staleAddress?: boolean;
  /** Closes the first question once the story types an answer. */
  closeFirstQuestion?: ClosedQuestion;
  closedOutcome?: Outcome;
};

const firstPage = 4;
const longFilterRequests = requests.map((request) =>
  request.id === "R-31" || request.id === "R-32"
    ? {
        ...request,
        target: {
          ...request.target,
          spaceId: longSpace.value,
          href: routePath("task", {
            namespace: world.org.slug,
            space: longSpace.value,
            key: request.target.objectKey,
          }),
        },
      }
    : request,
);
const decisions = Object.fromEntries(
  requests.map((request) => [request.id, decisionActions(request)]),
);

function orderRows<T>(
  rows: readonly T[],
  order: InboxOrder,
  fields: (row: T) => { minutes: number; space?: string; kind?: string },
) {
  if (order === "default") return rows;
  return rows.toSorted((a, b) => {
    const first = fields(a);
    const second = fields(b);
    if (order === "oldest") return second.minutes - first.minutes;
    return (first[order] ?? "").localeCompare(second[order] ?? "");
  });
}

/** The Inbox's filter, paging and notice states, over a fixed window. */
export function InboxStatesStory({
  phone = false,
  tab: initialTab = "waiting",
  filters: initialFilters = {},
  count = requests.length,
  blocking = 2,
  older: initialOlder,
  olderFailures = 0,
  status: initialStatus,
  readError: initialReadError,
  receipt,
  failedWrites = 0,
  takeBack,
  takeBackEnds,
  staleAddress,
  closeFirstQuestion,
  closedOutcome,
}: InboxStatesStoryProps) {
  const revised = useStoryRevision();
  const [tab, setTab] = useState(initialTab);
  const [filters, setFilters] = useState(initialFilters);
  const [order, setOrder] = useState<InboxOrder>("default");
  const [selected, setSelected] = useState<InboxSelection>();
  const [leftClosedAddress, setLeftClosedAddress] = useState(false);
  const [unread, setUnread] = useState(
    () => new Set(updates.filter((item) => item.unread).map(({ id }) => id)),
  );
  const [older, setOlder] = useState(initialOlder);
  const [left, setLeft] = useState(olderFailures);
  const [whole, setWhole] = useState(initialOlder === "done");
  const [status, setStatus] = useState(initialStatus);
  const [readError, setReadError] = useState(initialReadError);
  const [failed, setFailed] = useState(failures.slice(0, failedWrites));
  const [sending, setSending] = useState<string>();
  const [dialog, setDialog] = useState(takeBack !== undefined);
  const [outcome, setOutcome] = useState<WriteOutcome>();
  const frame = {
    ...sharedFrame,
    area: "inbox" as const,
    spaceId: undefined,
    section: undefined,
    breadcrumb: undefined,
    counts: sampleCounts(count, sharedFrame.spaces),
  };
  const spaceFilter = filters.space?.at(-1);
  const kindFilter = filters.kind?.at(-1);
  const sampleRequests = initialFilters.space?.includes(longSpace.value)
    ? longFilterRequests
    : requests;
  const storyRequests =
    blocking === 0
      ? sampleRequests.map((request) => ({ ...request, blocking: false }))
      : sampleRequests;
  const matchingRequests = storyRequests.filter(
    ({ target, kind }) =>
      (!spaceFilter || target.spaceId === spaceFilter) &&
      (!kindFilter || kind === kindFilter),
  );
  const shown =
    older && !whole ? matchingRequests.slice(0, firstPage) : matchingRequests;
  const recent = updates.filter(({ earlier }) => whole || !earlier);
  const visibleUpdates = recent.filter(
    ({ id, space, group }) =>
      (!spaceFilter || space === spaceFilter) &&
      (!kindFilter || group === kindFilter) &&
      (!filters.unread?.length || unread.has(id)),
  );
  const firstQuestion = shown[0];
  const closingNoAccess = Boolean(
    revised && closeFirstQuestion?.reason === "no-access" && firstQuestion,
  );
  const visibleRequests = closingNoAccess ? shown.slice(1) : shown;
  const closedState =
    revised && closeFirstQuestion && firstQuestion
      ? { id: firstQuestion.id, ...closeFirstQuestion }
      : undefined;
  const closedActivity =
    closingNoAccess && firstQuestion
      ? {
          id: firstQuestion.id,
          actor: firstQuestion.asker,
          space: firstQuestion.target.spaceId,
          note: "",
          minutes: firstQuestion.minutes,
          request: firstQuestion,
        }
      : undefined;
  return (
    <SampleAppFrame
      {...frame}
      singleKeyShortcuts={false}
      onNavigate={() => undefined}
      onSignOut={() => undefined}
    >
      <InboxView
        namespaceId={world.org.slug}
        navigation={sampleNavigation(sharedFrame)}
        phone={phone}
        tab={tab}
        status={status}
        readError={readError}
        receipt={receipt}
        closed={closedState}
        focusedActivity={closedActivity}
        writeRetries={failed.map(({ id, action }) => ({
          id,
          key: id,
          action,
          detail: noAnswer,
          disabled: sending !== undefined,
          sending: sending === id,
          run: () => {
            setSending(id);
            setTimeout(() => {
              setSending(undefined);
              setFailed((before) => before.filter((item) => item.id !== id));
              if (id === "mark-all") setUnread(new Set());
            }, 800);
          },
        }))}
        recordDialog={
          dialog
            ? {
                id: "R-31",
                content: (
                  <TakeBackDialog
                    effects={effects.slice(0, takeBack)}
                    phone={phone}
                    pending={sending !== undefined}
                    outcome={outcome}
                    onClose={() => {
                      setDialog(false);
                    }}
                    onConfirm={() => {
                      setSending("take-back");
                      setOutcome(undefined);
                      setTimeout(() => {
                        setSending(undefined);
                        if (takeBackEnds)
                          setOutcome({
                            kind: takeBackEnds,
                            message:
                              takeBackEnds === "failed"
                                ? noAnswer
                                : "What this undoes changed. Review it and take it back again.",
                          });
                        else setDialog(false);
                      }, 800);
                    }}
                  />
                ),
              }
            : undefined
        }
        requests={orderRows(
          visibleRequests,
          order,
          ({ minutes, target, kind }) => ({
            minutes,
            space: spaceNames[target.spaceId],
            kind,
          }),
        )}
        updates={orderRows(
          visibleUpdates,
          order,
          ({ minutes, space, group }) => ({
            minutes,
            space: space && spaceNames[space],
            kind: group,
          }),
        )}
        resolved={[]}
        outcomes={
          closedState && closedOutcome
            ? { [closedState.id]: closedOutcome }
            : {}
        }
        heldPicks={{}}
        recentOutcomes={new Set()}
        settledChanges={{}}
        unread={unread}
        spaces={spaces}
        actors={actors}
        org={{
          name: frame.namespace.name,
          type: "org",
          logo: frame.namespace.logo,
        }}
        provenance={provenance}
        decisions={decisions}
        readTime={activityTime}
        count={count}
        filters={filters}
        filterChoices={[
          { id: "space", label: "Space", options: manySpaces },
          {
            id: "kind",
            label: "Kind",
            options: (tab === "all"
              ? updateKinds
              : ["Question", "Approval", "Review"]
            ).map((value) => ({ value, label: value })),
          },
          {
            id: "unread",
            label: "Unread",
            options: tab === "all" ? [{ value: "yes", label: "Unread" }] : [],
          },
        ]}
        order={order}
        selected={
          selected ??
          (closeFirstQuestion && firstQuestion
            ? { id: firstQuestion.id, section: "queue" }
            : undefined)
        }
        initiallyOpen={Boolean(closeFirstQuestion)}
        linkedClosed={
          staleAddress && !leftClosedAddress && !selected ? "stale" : undefined
        }
        onLeaveLinkedClosed={() => {
          setLeftClosedAddress(true);
        }}
        markThrough={recent.find(({ updateId }) => updateId)?.updateId}
        older={older}
        onTabChange={(next) => {
          setTab(next);
          setFilters(spaceFilter ? { space: [spaceFilter] } : {});
          setOrder("default");
          setSelected(undefined);
        }}
        onFiltersChange={(next) => {
          setFilters(next);
          setSelected(undefined);
        }}
        onOrderChange={setOrder}
        onSelect={setSelected}
        onDecision={({ id }, binding, answer, details) => {
          const actions = decisions[id];
          const verb = Object.entries(actions?.inline ?? {}).find(
            ([, action]) => action.operation === binding.operation,
          )?.[0];
          if (!verb) return;
          return {
            outcome: { verb, answer, message: details?.message },
            held: details?.pickedOptionId
              ? { until: Date.now() + 10_000 }
              : undefined,
            undo: actions?.undo,
          };
        }}
        onUndo={() => undefined}
        onLeaveOutcome={() => undefined}
        onReadChange={({ id }, read) => {
          const item = updates.find(({ updateId }) => updateId === id);
          if (!item) return;
          setUnread((before) => {
            const next = new Set(before);
            if (read) next.delete(item.id);
            else next.add(item.id);
            return next;
          });
        }}
        onMarkAllRead={() => {
          setUnread(new Set());
        }}
        onLoadOlder={() => {
          setOlder("loading");
          setTimeout(() => {
            setLeft((before) => before - 1);
            setOlder(left > 0 ? "error" : "done");
            setWhole(left <= 0);
          }, 800);
        }}
        onRetry={() => {
          setStatus("loading");
          setTimeout(() => {
            setReadError(undefined);
            setStatus("ready");
          }, 800);
        }}
      />
    </SampleAppFrame>
  );
}
