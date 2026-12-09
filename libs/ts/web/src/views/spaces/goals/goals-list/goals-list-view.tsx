"use client";

import {
  NamedOrderMotion,
  sameFilters,
  useNamedOrderMotion,
} from "../../../../shell/list-motion";
import { FrameWebBase } from "../../../../shell/app-frame";
import {
  allowedSourceHref,
  viewStateKey,
  sceneRouteHref,
  sceneScopeKey,
  type SceneNavigation,
} from "../../../../shell/route-navigation";
import { isReleased } from "../../../../capabilities";
import { Skeleton } from "@lorebay/ui/skeleton";
import { OverlayPresence } from "../../../../shell/overlay-presence";
import { Button } from "@lorebay/ui/button";
import { CopyButton } from "@lorebay/ui/copy-button";
import { ManualCopy } from "@lorebay/ui/manual-copy";
import type { FilterSelections } from "@lorebay/ui/filter-bar";
import { Notice } from "@lorebay/ui/notice";
import { ReasonField } from "@lorebay/ui/reason-field";
import {
  SegmentedControl,
  SegmentedControlItem,
} from "@lorebay/ui/segmented-control";
import {
  Agent,
  Cancel,
  Dock,
  Face,
  Group,
  Header,
  ListToolbar,
  Modal,
  RecordLayout,
  RecordPane,
  Row,
  RowGroup,
} from "@lorebay/ui/space-list";
import type { WaitingAction } from "@lorebay/ui/waiting-card";
import { ChevronDown, Plus } from "lucide-react";
import {
  useContext,
  useId,
  useRef,
  useState,
  type ComponentProps,
  type ReactNode,
} from "react";
import { AddressStateView } from "../../../../shell/not-found/address-state-view";
import {
  PageListState,
  NoListMatches,
  OfflineNotice,
} from "../../../../shell/state-view";
import {
  CheckThisView,
  type CheckFinding,
} from "../check-this/check-this-view";
import {
  GoalSetupView,
  type GoalSetupDraft,
} from "../new-goal/goal-setup-view";
import { keepTogether } from "../../space-words";
import { goalDate } from "../goal-page/goal-model";
import { ChecksFigure, GoalListRecord, healthTone } from "./goal-list-record";
import {
  checkTally,
  goalGroup,
  goalGroups,
  goalHealthOrder,
  goalRank,
  hasAchievementBasis,
  reviewedGoalProposal,
  type GoalListGoal,
  type GoalListRequest,
} from "./goals-list-model";
import {
  ConfirmAchievedView,
  type GoalDecisionResult,
} from "../confirm-achieved/confirm-achieved-view";
import { needsStepUp } from "../../requests/request";
import { SelectedReview } from "../../requests/waiting-on-you/review-evidence";
import { GoalsTimeline } from "./goals-timeline";
import { PaymentReview } from "./payment-review";
import css from "./goals-list-view.module.css";

export type GoalListAddress = {
  query: string;
  filters: FilterSelections;
  sort: string;
  page: number;
  record?: string;
  mode?: "list" | "timeline";
};

export type GoalListDialog =
  { kind: "create" | "request" } | { kind: "check"; id: string };

export interface GoalsListViewProps extends SceneNavigation {
  phone: boolean;
  space: string;
  reader: string;
  readerId: string;
  goals: readonly GoalListGoal[];
  /** ISO day the Timeline draws as Today. */
  today?: string;
  address: GoalListAddress;
  state?:
    | "ready"
    | "loading"
    | "offline"
    | "offline-empty"
    | "error"
    | "unknown"
    | "no-access";
  blockedReason?: string;
  readOnlyNotice?: ReactNode;
  spaceBanner?: ReactNode;
  dialog?: GoalListDialog;
  notice?: string;
  create?: Pick<
    ComponentProps<typeof GoalSetupView>,
    "today" | "members" | "initialKind" | "repeats" | "showSettings"
  >;
  finishedOpen?: boolean;
  openWork?: boolean;
  openUpdates?: boolean;
  initialPaymentDecline?: boolean;
  initialCheck?: string;
  requesters?: Readonly<
    Record<string, { name: string; harness?: string; tint?: 1 | 2 | 3 }>
  >;
  onAddress: (address: GoalListAddress) => void;
  onDialog: (dialog?: GoalListDialog) => void;
  onOpenGoal: (goal: GoalListGoal) => void;
  onCreate: (draft: GoalSetupDraft) => void;
  onCheck: (goal: GoalListGoal, finding: CheckFinding) => void;
  onDecide: (
    goal: GoalListGoal,
    verb: string,
    reason?: string,
  ) => GoalDecisionResult | Promise<GoalDecisionResult>;
  onConfirm?: (
    goal: GoalListGoal,
    requestId: string,
    revision: number,
    passes: readonly string[],
  ) => GoalDecisionResult | Promise<GoalDecisionResult>;
  onRetry: () => void;
  onBack?: () => void;
}

const presets = ["Waiting on people", "Mine", "Repeating", "Finished"];
const states = ["Active", "Achieved", "Dropped"];
const sortOptions = ["Worst first", "Nearest deadline"].map((value) => ({
  value,
  label: value,
}));
const pageSize = 20;

function GoalListFold({
  label,
  goals,
  children,
  open,
  onToggle,
}: {
  label: string;
  goals: readonly GoalListGoal[];
  children: ReactNode;
  open?: boolean;
  onToggle?: (open: boolean) => void;
}) {
  const checks = goals.flatMap((goal) => goal.checks);
  return (
    <details
      open={open}
      onToggle={
        onToggle
          ? (event) => {
              onToggle(event.currentTarget.open);
            }
          : undefined
      }
      className={css.fold}
    >
      <summary>
        <strong>{keepTogether(label)}</strong>
        <span className={css.foldFigure}>
          <ChecksFigure checks={checks} trackOnly />
        </span>
        <ChevronDown className={css.foldChevron} size={16} aria-hidden="true" />
      </summary>
      <RowGroup>{children}</RowGroup>
    </details>
  );
}

function RequestDecision({
  goal,
  request,
  byline,
  phone,
  onClose,
  onDecide,
  navigation,
}: {
  goal: GoalListGoal;
  request: GoalListRequest;
  byline: ReactNode;
  phone: boolean;
  onClose: () => void;
  onDecide: (verb: string, reason?: string) => void;
  navigation: GoalsListViewProps["navigation"];
}) {
  const [writing, setWriting] = useState(false);
  const [reason, setReason] = useState("");
  const formId = useId();
  const decline = useRef<HTMLButtonElement>(null);
  const decided = useRef(false);
  const proposal = reviewedGoalProposal(goal, request);
  function decide(verb: string, reason?: string) {
    if (decided.current) return;
    decided.current = true;
    onDecide(verb, reason);
  }
  const confirm = request.kind === "confirm";
  const offer = request.kind === "offer";
  const size = phone ? "touch" : "lg";
  return (
    <Modal
      title={request.question}
      phone={phone}
      scrollBody
      onClose={onClose}
      action={
        writing ? (
          <>
            <Cancel
              onClick={() => {
                setWriting(false);
                setReason("");
                requestAnimationFrame(() => decline.current?.focus());
              }}
            />
            <Button
              size={size}
              variant="primary"
              disabled={confirm && !reason.trim()}
              type="submit"
              form={formId}
            >
              {confirm ? "Keep goal open" : "Decline proposal"}
            </Button>
          </>
        ) : (
          <>
            <Button
              size={size}
              ref={decline}
              onClick={() => {
                if (offer) decide("Declined");
                else setWriting(true);
              }}
            >
              {offer ? "Decline" : confirm ? "Not yet…" : "Decline…"}
            </Button>
            <Button
              size={size}
              variant="primary"
              onClick={() => {
                decide(offer ? "Accepted" : confirm ? "Confirmed" : "Approved");
              }}
            >
              {offer ? "Accept" : confirm ? "Confirm achieved" : "Approve"}
            </Button>
          </>
        )
      }
    >
      <div className={css.requestFacts}>
        {byline}
        <p>{keepTogether(`Waiting on you · ${request.age}`)}</p>
        {proposal ? (
          <SelectedReview
            request={proposal}
            navigation={navigation}
            phone={phone}
          />
        ) : (
          request.terms && <p>{keepTogether(request.terms)}</p>
        )}
        {confirm && (
          <p>
            {keepTogether(
              `All ${String(goal.checks.length)} checks pass · confirming closes the goal.`,
            )}
          </p>
        )}
        {writing && (
          <form
            id={formId}
            onSubmit={(event) => {
              event.preventDefault();
              const text = reason.trim();
              if (!confirm || text)
                decide(confirm ? "Not yet" : "Declined", text);
            }}
            onKeyDown={(event) => {
              if (event.defaultPrevented || event.nativeEvent.isComposing)
                return;
              if (
                event.key === "Enter" &&
                !event.shiftKey &&
                !event.altKey &&
                !event.ctrlKey &&
                !event.metaKey &&
                event.target instanceof HTMLTextAreaElement
              ) {
                event.preventDefault();
                event.currentTarget.requestSubmit();
              }
            }}
          >
            <ReasonField
              label={confirm ? "What remains?" : "Why decline?"}
              variant={confirm ? "required" : "optional"}
              options={[]}
              size={phone ? "phone" : "default"}
              hint={
                confirm
                  ? `${request.asker} gets your words at its next call.`
                  : undefined
              }
              value={{ selectedId: null, text: reason }}
              onValueChange={({ text }) => {
                setReason(text);
              }}
            />
          </form>
        )}
      </div>
    </Modal>
  );
}

export function GoalsListView(props: GoalsListViewProps) {
  const frameBase = useContext(FrameWebBase);
  const base = props.webBase ?? frameBase;
  const { spaceId } = props;
  const back = sceneRouteHref(base, props, "space") ? props.onBack : undefined;
  if (!sceneRouteHref(base, props, "goals"))
    return (
      <AddressStateView
        state="no-access"
        phone={props.phone}
        backLabel="Back to Spaces"
        onBack={back}
      />
    );
  const goals = props.goals.filter(
    (goal) => goal.id && goal.spaceId === spaceId,
  );
  return (
    <ScopedGoalsList
      key={sceneScopeKey(props)}
      {...props}
      webBase={base}
      goals={goals}
      onBack={back}
    />
  );
}

function ScopedGoalsList({
  namespace,
  spaceId,
  spaceSlug,
  webBase = "",
  navigation,
  phone,
  space,
  reader,
  readerId,
  goals,
  today,
  address,
  state = "ready",
  blockedReason,
  readOnlyNotice,
  spaceBanner,
  dialog,
  notice,
  create,
  finishedOpen,
  openWork,
  openUpdates,
  initialPaymentDecline,
  initialCheck,
  requesters,
  onAddress,
  onDialog,
  onOpenGoal,
  onCreate,
  onCheck,
  onDecide,
  onConfirm,
  onRetry,
  onBack,
}: GoalsListViewProps) {
  const [localFolded, setFoldedOpen] = useState(false);
  const [manualPrompt, setManualPrompt] = useState<{
    goal: string;
    value: string;
  }>();
  const foldedOpen = finishedOpen ?? localFolded;
  const [openedCheck, setOpenedCheck] = useState<{
    goal: string;
    id?: string;
  }>();
  const returnFocus = useRef<HTMLElement>(null);
  const {
    list: orderList,
    intent: orderIntent,
    select: selectOrder,
  } = useNamedOrderMotion(address.sort);
  if (state === "unknown" || state === "no-access") {
    return (
      <AddressStateView
        state={state}
        phone={phone}
        backLabel="Back to Spaces"
        onBack={onBack}
      />
    );
  }
  if (state === "offline-empty") {
    return <AddressStateView state="offline" phone={phone} onRetry={onRetry} />;
  }
  if (state === "loading") {
    return (
      <div className={css.page} data-space-phone={phone || undefined}>
        <Header title="Goals" />
        <div role="status" aria-busy="true" aria-label="Loading goals">
          {[1, 2, 3].map((row) => (
            <Skeleton key={row} shape="block" />
          ))}
        </div>
      </div>
    );
  }

  const offline = state === "offline";
  const write =
    navigation.permissions?.has("write_content") && state === "ready";
  const unavailable = offline
    ? "You’re offline."
    : (blockedReason ?? (!write ? "Read only." : undefined));
  const scope = { namespace, spaceId, spaceSlug, navigation };
  const allowedGoal = ({ key }: GoalListGoal) =>
    sceneRouteHref(webBase, scope, "goal", key);
  const checkForms = isReleased("goal_check_forms", navigation.released);
  const eligible = goals.map((goal) => {
    const mayCheck = Boolean(
      goal.mayCheck &&
      !goal.finished &&
      !unavailable &&
      checkForms &&
      allowedGoal(goal),
    );
    const request =
      goal.request?.spaceId === spaceId && goal.request.goalKey === goal.key
        ? goal.request
        : undefined;
    const proposal = request?.kind === "proposal" || request?.kind === "change";
    const review = proposal ? reviewedGoalProposal(goal, request) : undefined;
    return {
      ...goal,
      mayCheck,
      checks: goal.checks.map((check) => {
        const href = allowedSourceHref(
          webBase,
          navigation,
          check.proof?.href,
          undefined,
          { spaceId },
        );
        return {
          ...check,
          canCheck:
            mayCheck && !!check.canCheck && Boolean(check.wordingVersion),
          proof: href && check.proof ? { ...check.proof, href } : undefined,
        };
      }),
      request:
        request && proposal
          ? {
              ...request,
              approval: undefined,
              mayDecide:
                !!review && !needsStepUp(review) && !!request.mayDecide,
            }
          : request,
    };
  });
  const { query, sort, page, record, filters } = address;
  const timelineReleased = isReleased("goals_timeline", navigation.released);
  const timelineAvailable =
    timelineReleased && state !== "error" && goals.length > 0;
  const timeline = timelineAvailable && address.mode === "timeline";
  const selected = timeline
    ? undefined
    : eligible.find(
        ({ key }) =>
          key === record && sceneRouteHref(webBase, scope, "goal", key),
      );
  const pendingRequest = selected?.request;
  const approvedTarget = pendingRequest?.approval?.target;
  const request =
    pendingRequest &&
    (!approvedTarget ||
      (approvedTarget.spaceId === spaceId &&
        approvedTarget.objectKey === selected.key)) &&
    (pendingRequest.kind !== "confirm" ||
      (isReleased("achievement_requests", navigation.released) &&
        hasAchievementBasis(selected)))
      ? pendingRequest
      : undefined;
  const showCreate = !!create && !dialog && !unavailable;
  const desktopCreate = !phone && goals.length > 0 && showCreate;
  const decisionKey =
    request &&
    viewStateKey(
      request.id,
      request.kind,
      request.question,
      request.terms,
      request.approval?.submittedVersion,
      request.approval?.amount,
      request.approval?.payee,
      request.proposal?.goalId,
      request.proposal?.version,
    );
  const size = phone ? "touch" : "lg";
  const findCheck =
    selected && dialog?.kind === "check"
      ? selected.checks.find(({ id, canCheck }) => canCheck && id === dialog.id)
      : undefined;
  const checkId =
    selected && openedCheck?.goal === selected.key
      ? openedCheck.id
      : (initialCheck ??
        selected?.checks.find(
          ({ state, canCheck }) => canCheck && state === "failed",
        )?.id);
  function readCheck({ goalId, checkId }: { goalId: string; checkId: string }) {
    const goal = eligible.find(({ id }) => id === goalId);
    const check = goal?.checks.find(
      ({ id, canCheck }) => id === checkId && canCheck,
    );
    return goal && check?.wordingVersion
      ? { goal, check, wordingVersion: check.wordingVersion }
      : undefined;
  }
  const canCheckId = (id: string) =>
    selected?.checks.some((check) => check.id === id && check.canCheck);
  const queryString = query.trim().toLocaleLowerCase();
  const dateReference =
    create?.today ??
    goals.find(({ due }) => due && /^\d{4}-\d{2}-\d{2}/u.test(due))?.due ??
    "2000-01-01";
  const dateOrder = (date?: string) => {
    const canonical = goalDate(date, dateReference);
    return canonical ? Date.parse(canonical) : Infinity;
  };

  function matches(goal: GoalListGoal, selections: FilterSelections) {
    if (
      queryString &&
      ![goal.key, goal.title, goal.reason, goal.owner, goal.agent?.name].some(
        (value) => value?.toLocaleLowerCase().includes(queryString),
      )
    )
      return false;
    const view = selections.view?.at(-1);
    const recordState =
      goal.finished ?? (goal.health === "Proposed" ? "Proposed" : "Active");
    return (
      (!selections.owner?.length || selections.owner.includes(goal.owner)) &&
      (!selections.health?.length ||
        (!!goal.health && selections.health.includes(goal.health))) &&
      (!selections.state?.length || selections.state.includes(recordState)) &&
      (!view ||
        (view === "Mine" && goal.ownerId === readerId) ||
        (view === "Repeating" && !!goal.period) ||
        view === goalGroup(goal))
    );
  }
  const ordered = eligible
    .filter((goal) => matches(goal, filters))
    .sort((first, second) => {
      if (first.finished && second.finished)
        return (second.finishedOn ?? "").localeCompare(first.finishedOn ?? "");
      if (first.finished || second.finished) return first.finished ? 1 : -1;
      if (
        sort === "Nearest deadline" &&
        dateOrder(first.due) !== dateOrder(second.due)
      )
        return dateOrder(first.due) - dateOrder(second.due);
      return goalRank(first) - goalRank(second);
    });
  function filterField(id: string, label: string, values: readonly string[]) {
    return {
      id,
      label,
      options: values.map((value) => ({
        value,
        count: eligible.filter((goal) => matches(goal, { [id]: [value] }))
          .length,
      })),
    };
  }
  const filterFields = [
    filterField("view", "View", presets),
    filterField("state", "State", [...states, "Proposed"]),
    filterField("health", "Health", goalHealthOrder),
    filterField("owner", "Owner", [
      ...new Set(eligible.map(({ owner }) => owner)),
    ]),
  ];
  const toolbar = goals.length > 0 && (
    <ListToolbar
      phone={phone}
      compactFilters
      label="Search goals"
      query={query}
      onQueryChange={(query) => {
        onAddress({ ...address, query, page: 0 });
      }}
      fields={filterFields}
      filters={filters}
      onApply={({ filters, sort }) => {
        if (sort && sameFilters(filters, address.filters)) selectOrder(sort);
        onAddress({ ...address, page: 0, filters, sort: sort ?? address.sort });
      }}
      onFiltersChange={(filters) => {
        onAddress({ ...address, filters, page: 0 });
      }}
      sort={sort}
      onSortChange={(sort) => {
        selectOrder(sort);
        onAddress({ ...address, sort, page: 0 });
      }}
      sortOptions={sortOptions}
      getResultCount={(values) =>
        eligible.filter((goal) => matches(goal, values)).length
      }
    />
  );

  function closeRecord() {
    onAddress({ ...address, record: undefined });
    requestAnimationFrame(() =>
      returnFocus.current?.focus({ preventScroll: true }),
    );
  }

  function row(goal: GoalListGoal) {
    const status = goal.finished ?? goal.health;
    return (
      <Row
        key={goal.key}
        title={goal.title}
        reason={keepTogether(goal.reason)}
        wrapReason
        leading={<Face name={goal.owner} />}
        status={status}
        tone={healthTone(status)}
        figure={<ChecksFigure checks={goal.checks} />}
        selected={selected?.key === goal.key}
        onOpen={
          sceneRouteHref(webBase, scope, "goal", goal.key)
            ? () => {
                returnFocus.current =
                  document.activeElement instanceof HTMLElement
                    ? document.activeElement
                    : null;
                setOpenedCheck(undefined);
                onAddress({ ...address, record: goal.key });
              }
            : undefined
        }
      />
    );
  }

  function pageRows(items: readonly GoalListGoal[]) {
    const start =
      Math.min(page, Math.max(0, Math.ceil(items.length / pageSize) - 1)) *
      pageSize;
    return (
      <>
        {items.slice(start, start + pageSize).map(row)}
        {items.length > pageSize && (
          <nav className={css.pagination} aria-label="Goals pages">
            <Button
              disabled={!start}
              onClick={() => {
                onAddress({ ...address, page: page - 1 });
              }}
            >
              Previous
            </Button>
            <span>
              {start + 1}–{Math.min(start + pageSize, items.length)} of{" "}
              {items.length}
            </span>
            <Button
              disabled={start + pageSize >= items.length}
              onClick={() => {
                onAddress({ ...address, page: page + 1 });
              }}
            >
              Next
            </Button>
          </nav>
        )}
      </>
    );
  }

  const start = (
    <Button
      size={size}
      leadingIcon={Plus}
      variant={selected ? "secondary" : "primary"}
      disabled={!!unavailable}
      onClick={() => {
        onDialog({ kind: "create" });
      }}
    >
      New goal
    </Button>
  );
  const listBody = (
    <div ref={orderList} className={css.list}>
      {state === "error" ? (
        <PageListState
          title="Couldn’t load goals"
          line="Try again in a moment."
          action={{ label: "Try again", onClick: onRetry }}
          pose="error"
        />
      ) : !goals.length ? (
        <PageListState
          title="No goals yet"
          line="Goals that space members set will appear here."
          action={
            showCreate && !unavailable
              ? {
                  label: "New goal",
                  onClick: () => {
                    onDialog({ kind: "create" });
                  },
                }
              : undefined
          }
        />
      ) : !ordered.length ? (
        <NoListMatches
          message="No match"
          onClear={() => {
            onAddress({ query: "", filters: {}, sort, page: 0 });
          }}
        />
      ) : (
        goalGroups.map((group) => {
          const rows = ordered.filter((goal) => goalGroup(goal) === group);
          if (!rows.length) return null;
          if (group === "Finished") {
            const checks = rows.flatMap((goal) => [...goal.checks]);
            return (
              <GoalListFold
                key={group}
                label={`${String(rows.length)} finished · ${checkTally(checks)} checks`}
                goals={rows}
                open={foldedOpen}
                onToggle={setFoldedOpen}
              >
                {pageRows(rows)}
              </GoalListFold>
            );
          }
          if (group === "Waiting on people") {
            rows.sort(
              (first, second) =>
                Number(Boolean(second.request?.mayDecide)) -
                  Number(Boolean(first.request?.mayDecide)) ||
                (second.request?.minutes ?? 0) - (first.request?.minutes ?? 0),
            );
            const visible: GoalListGoal[] = [];
            const otherProposals: GoalListGoal[] = [];
            for (const goal of rows) {
              const fold =
                goal.health === "Proposed" && goal.ownerId !== readerId;
              (fold ? otherProposals : visible).push(goal);
            }
            const count = otherProposals.length;
            return (
              <Group key={group} title={group} count={rows.length}>
                {visible.map(row)}
                {count > 0 && (
                  <GoalListFold
                    goals={otherProposals}
                    label={
                      count === 1
                        ? "1 proposed goal waiting for its owner"
                        : `${String(count)} proposed goals waiting for their owners`
                    }
                  >
                    {otherProposals.map(row)}
                  </GoalListFold>
                )}
              </Group>
            );
          }
          return (
            <Group key={group} title={group} count={rows.length}>
              {group === "On track" ? pageRows(rows) : rows.map(row)}
            </Group>
          );
        })
      )}
    </div>
  );
  const list = (
    <NamedOrderMotion
      list={orderList}
      intent={orderIntent}
      order={sort}
      query={query}
      filters={address.filters}
      rowSelector="[data-space-list-row]"
    >
      {listBody}
    </NamedOrderMotion>
  );
  const byline =
    request &&
    (request.kind === "offer" ||
    (request.kind === "confirm" && !selected?.agent) ? (
      <span className={css.person}>
        <Face name={request.asker} />
        <span>{request.asker} asks</span>
      </span>
    ) : (
      <Agent
        name={request.asker}
        harness={requesters?.[request.asker]?.harness}
        tint={requesters?.[request.asker]?.tint}
        small
        label
        suffix="asks"
      />
    ));
  const mayDecide =
    !!request?.mayDecide &&
    !unavailable &&
    (!request.approval || !needsStepUp(request.approval)) &&
    (request.kind !== "confirm" || (!!request.confirmation && !!onConfirm));
  const openRequest = () => {
    onDialog({ kind: "request" });
  };
  const waiting: WaitingAction | undefined =
    request && mayDecide
      ? {
          id: request.id,
          lead: byline,
          title: request.question,
          short: request.question,
          detail: keepTogether(`Asked ${request.age} ago`),
          openLabel: "Review",
          openDirect: openRequest,
          actions: (
            <Button size={size} variant="primary" onClick={openRequest}>
              Review
            </Button>
          ),
        }
      : undefined;
  const openGoal = selected && allowedGoal(selected) && (
    <Button
      size={size}
      variant={waiting || selected.prompt ? "secondary" : "primary"}
      onClick={() => {
        onOpenGoal(selected);
      }}
    >
      Open the goal
    </Button>
  );
  const copyPrompt = selected?.prompt && (
    <>
      <CopyButton
        size={size}
        variant="primary"
        label={selected.prompt.label}
        text={selected.prompt.text}
        hideIcon
        disabled={!!unavailable}
        onResult={(result) => {
          const value = selected.prompt?.text;
          setManualPrompt(
            result === "failed" && value
              ? { goal: selected.id, value }
              : undefined,
          );
        }}
      />
      {!unavailable &&
        manualPrompt?.goal === selected.id &&
        manualPrompt.value === selected.prompt.text && (
          <ManualCopy
            label="Goal prompt to copy by hand"
            value={manualPrompt.value}
          />
        )}
    </>
  );
  const footer = phone ? (
    <div className={css.panelDock}>
      {waiting && (
        <>
          <div className={css.dockContext}>
            {byline}
            <div>
              <strong>{waiting.short}</strong>
              <small>Waiting on you</small>
            </div>
          </div>
          <Button variant="primary" size="touch" onClick={openRequest}>
            Review
          </Button>
        </>
      )}
      {copyPrompt}
      {openGoal}
      {selected?.mayCheck && !selected.finished && checkId && (
        <Button
          size="touch"
          disabled={!canCheckId(checkId)}
          onClick={() => {
            if (canCheckId(checkId)) onDialog({ kind: "check", id: checkId });
          }}
        >
          Check this
        </Button>
      )}
    </div>
  ) : (
    <div className={css.panelActions}>
      {openGoal}
      {copyPrompt}
    </div>
  );

  return (
    <section
      data-section-search=""
      className={css.page}
      data-space-phone={phone || undefined}
    >
      {blockedReason &&
        !offline &&
        (readOnlyNotice ? (
          <div className={css.readOnlyBanner}>{readOnlyNotice}</div>
        ) : (
          <p className={css.readOnlyLine} role="status">
            {blockedReason}
          </p>
        ))}
      <Header
        title="Goals"
        reflowTitle
        actions={
          (timelineAvailable || desktopCreate) && (
            <>
              {timelineAvailable && (
                <SegmentedControl
                  size="page-action"
                  aria-label="Goal view"
                  value={timeline ? "timeline" : "list"}
                  onValueChange={(value) => {
                    onAddress({
                      ...address,
                      mode: value === "timeline" ? "timeline" : undefined,
                      record: value === "timeline" ? undefined : address.record,
                    });
                  }}
                >
                  <SegmentedControlItem value="list">List</SegmentedControlItem>
                  <SegmentedControlItem value="timeline">
                    Timeline
                  </SegmentedControlItem>
                </SegmentedControl>
              )}
              {desktopCreate && start}
            </>
          )
        }
      />
      {state !== "error" && spaceBanner}
      {offline && <OfflineNotice onRetry={onRetry} />}
      {notice && (
        <Notice tone="success" role="status">
          {notice}
        </Notice>
      )}
      {timeline ? (
        <GoalsTimeline
          goals={eligible}
          today={
            today ?? create?.today ?? new Date().toISOString().slice(0, 10)
          }
          phone={phone}
        />
      ) : (
        <>
          {(!selected || phone) && toolbar}
          <RecordLayout
            list={list}
            toolbar={selected && !phone ? toolbar : undefined}
          >
            {selected && (
              <RecordPane
                phone={phone}
                pinned
                title={selected.title}
                onClose={closeRecord}
                returnFocus={returnFocus}
                footer={footer}
              >
                <GoalListRecord
                  key={selected.key}
                  goal={selected}
                  phone={phone}
                  reader={reader}
                  waiting={waiting}
                  unavailable={unavailable}
                  requester={byline}
                  openCheck={checkId}
                  openUpdates={openUpdates}
                  openWork={openWork}
                  onOpenCheck={(id) => {
                    setOpenedCheck({ goal: selected.key, id });
                  }}
                  onCheck={(id) => {
                    if (canCheckId(id)) onDialog({ kind: "check", id });
                  }}
                />
              </RecordPane>
            )}
          </RecordLayout>
        </>
      )}
      {phone && goals.length > 0 && showCreate && !selected && (
        <Dock>{start}</Dock>
      )}
      {dialog?.kind === "create" && create && !unavailable && (
        <GoalSetupView
          {...create}
          phone={phone}
          released={navigation.released}
          space={space}
          owner={reader}
          onClose={() => {
            onDialog();
          }}
          onAction={onCreate}
        />
      )}
      <OverlayPresence
        selection={
          selected && findCheck
            ? { goalId: selected.id, checkId: findCheck.id }
            : undefined
        }
        selectionKey={
          selected && findCheck && viewStateKey(selected.id, findCheck.id)
        }
        canShow={(shown) => !timeline && !!readCheck(shown)}
      >
        {(shown, lifecycle) => {
          const record = readCheck(shown);
          if (!record) return null;
          const { check, goal } = record;
          return (
            <CheckThisView
              {...scope}
              webBase={webBase}
              goalKey={goal.key}
              checkScope={{
                spaceId: goal.spaceId,
                goalKey: goal.key,
                checkId: check.id,
              }}
              lifecycle={lifecycle}
              phone={phone}
              check={check}
              goal={goal.title}
              wordingVersion={record.wordingVersion}
              canDecide={check.mayDecide}
              decider={check.decider}
              onClose={() => {
                onDialog();
              }}
              onSave={(finding) => {
                if (lifecycle.open) onCheck(goal, finding);
              }}
            />
          );
        }}
      </OverlayPresence>
      {dialog?.kind === "request" &&
        selected &&
        request &&
        mayDecide &&
        (request.kind === "confirm" && request.confirmation && onConfirm ? (
          <ConfirmAchievedView
            {...scope}
            webBase={webBase}
            goalKey={selected.key}
            goalId={selected.id}
            subject={{
              kind: "request",
              goalId: selected.id,
              spaceId,
              goalKey: selected.key,
              requestId: request.id,
              revision: request.confirmation.revision,
            }}
            preview={request.confirmation.preview}
            context={selected.title}
            agent={request.asker}
            phone={phone}
            authority={{ confirm: mayDecide, notYet: mayDecide }}
            onClose={() => {
              onDialog();
            }}
            onConfirm={({ subject, passes }) => {
              if (subject.kind === "request")
                return onConfirm(
                  selected,
                  subject.requestId,
                  subject.revision,
                  passes,
                );
            }}
            onNotYet={({ reason }) => onDecide(selected, "Not yet", reason)}
          />
        ) : request.approval ? (
          <PaymentReview
            key={decisionKey}
            request={request.approval}
            goalTitle={selected.title}
            byline={byline}
            phone={phone}
            initialDecline={Boolean(initialPaymentDecline)}
            onClose={() => {
              onDialog();
            }}
            onDecide={(verb, reason) => {
              void onDecide(selected, verb, reason);
            }}
          />
        ) : (
          <RequestDecision
            key={decisionKey}
            goal={selected}
            request={request}
            navigation={navigation}
            byline={byline}
            phone={phone}
            onClose={() => {
              onDialog();
            }}
            onDecide={(verb, reason) => {
              void onDecide(selected, verb, reason);
            }}
          />
        ))}
    </section>
  );
}
