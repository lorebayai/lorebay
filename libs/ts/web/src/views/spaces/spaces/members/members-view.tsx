"use client";

import { useTranslations } from "#translator";
import { DisplayMenu, useDisplayChoice } from "@lorebay/ui/display-menu";
import { matchesFoldedText, useFormats } from "@lorebay/ui/format";
import { harnessNamedBy, resolveHarness } from "@lorebay/ui/harness-logo";
import type { Translate } from "@lorebay/ui/messages";
import {
  SegmentedControl,
  SegmentedControlIndicator,
  SegmentedControlItem,
} from "@lorebay/ui/segmented-control";
import {
  SpaceMemberRow,
  SpaceMemberRowGroup,
} from "@lorebay/ui/space-member-row";
import { ConfirmDialogPresence } from "../../../../shell/confirm-dialog-presence";
import { ConfirmDialog } from "@lorebay/ui/confirm-dialog";
import { useWebSettings } from "../../../../shell/web-settings";

import { ManualCopy } from "@lorebay/ui/manual-copy";
import { Button } from "@lorebay/ui/button";
import { usePhonePreference } from "@lorebay/ui/popover";
import { FactList, type Fact } from "@lorebay/ui/fact-list";
import type { FilterSelections } from "@lorebay/ui/filter-bar";
import { IconButton } from "@lorebay/ui/icon-button";
import { Icon } from "@lorebay/ui/icon";
import { RequestPane } from "@lorebay/ui/request-pane";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { Link } from "@lorebay/ui/link";
import {
  Menu,
  MenuContent,
  MenuItem,
  MenuSeparator,
  MenuTrigger,
} from "@lorebay/ui/menu";
import { Notice } from "@lorebay/ui/notice";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectList,
  SelectTrigger,
  SelectValue,
} from "@lorebay/ui/select";
import {
  Agent,
  Dock,
  Dot,
  Face,
  Header,
  ListToolbar,
  Modal,
  RecordLayout,
  RecordPane,
  SpacePageLoading,
} from "@lorebay/ui/space-list";
import { WaitingCard, type DecisionReceipt } from "@lorebay/ui/waiting-card";
import { AddressStateView } from "../../../../shell/not-found/address-state-view";
import {
  PageListState,
  NoListMatches,
  OfflineNotice,
} from "../../../../shell/state-view";
import { FrameOfflineNotice } from "../../../../shell/frame-offline-notice";
import { ChevronRight, Ellipsis, Plus, UserPlus } from "lucide-react";
import {
  useContext,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ComponentProps,
  type ReactNode,
} from "react";
import { filled } from "../../../../slots";
import { keepTogether } from "../../space-words";
import {
  RemoveSomeoneView,
  type RemovalData,
} from "../remove-someone/remove-someone-view";
import {
  AddPeople,
  spaceRoleDescription,
  type AddPeopleFill,
} from "./add-people";
import {
  agentAsMember,
  roles,
  spaceRoleName,
  type AddPersonCandidate,
  type MemberChange,
  type MemberDialog,
  type MemberTaskState,
  type RoleChoice,
  type RosterAgent,
  type RosterPerson,
  type SpaceRole,
  type WaitingMemberItem,
} from "./members-model";
import { isReleased } from "../../../../capabilities";
import { routePath, type RouteId } from "../../../../routes";
import {
  FrameWebBase,
  PhoneHeaderEnd,
  useAppFrameCompact,
} from "../../../../shell/app-frame";
import { copyText } from "../../../../shell/copy-text";
import {
  allowedRouteHref,
  followRouteLink,
  routeIsVisible,
  viewStateKey,
  type RouteNavigation,
} from "../../../../shell/route-navigation";
import { needsStepUp, requestHref, type Decide } from "../../requests/request";
import { requestTargetHref } from "../../requests/request-target";
import { InlineDecision } from "../../requests/waiting-on-you/inline-decision";
import css from "./members-view.module.css";

export interface MembersAddress {
  query: string;
  filters: FilterSelections;
  show?: "people" | "agents";
  sort?: "name" | "role";
  former?: boolean;
  page: number;
  record?: string;
}

export interface MembersViewProps {
  phone: boolean;
  navigation: RouteNavigation;
  webBase?: string;
  namespace: string;
  spaceId: string;
  spaceSlug: string;
  revision?: string | number;
  shortcuts?: boolean;
  space: string;
  organization: string;
  personal?: { holderId: string };
  readerId?: string;
  state?:
    | "ready"
    | "loading"
    | "error"
    | "offline"
    | "offline-empty"
    | "unknown"
    | "no-access";
  unavailableReason?: string;
  spaceBanner?: ReactNode;
  personalSpaceLineEnd?: ReactNode;
  /** A host's own rows after the members. */
  spaceMembersEnd?: ReactNode;
  addPeopleOutside?: AddPeopleFill;
  recordUnavailableReason?: string;
  spaceHeld?: boolean;
  spaceArchived?: boolean;
  workspaceDock?: boolean;
  rows: readonly RosterPerson[];
  waiting?: readonly WaitingMemberItem[];
  waitingInbox?: string;
  waitingIncomplete?: boolean;
  address: MembersAddress;
  dialog?: MemberDialog;
  removal?: RemovalData;
  add?: { initialName?: string } & Pick<
    ComponentProps<typeof AddPeople>,
    | "candidates"
    | "availableRoles"
    | "defaultRole"
    | "initialId"
    | "searchLabel"
  >;
  onAddAgent?: () => void;
  leaveId?: string;
  joinPrompt?: string;
  receipt?: ReactNode;
  refusal?: string;
  confirmPending?: boolean;
  confirmError?: string;
  previewPending?: boolean;
  previewError?: string;
  previewReset?: {
    id: number;
    recipients: Readonly<Record<string, string>>;
  };
  answer?: {
    requestId: string;
    submittedVersion?: number;
    held?: string;
    receipt?: DecisionReceipt;
    undo?: () => void;
  };
  onAddress: (address: MembersAddress) => void;
  onDialog: (dialog?: MemberDialog) => void;
  onRole: (record: RosterPerson | RosterAgent, role: SpaceRole) => void;
  onAdd: (person: AddPersonCandidate, role?: SpaceRole) => void;
  onChange: (
    change: MemberChange,
    recipients: Readonly<Record<string, string>>,
  ) => void;
  onRefreshPreview?: (recipients: Readonly<Record<string, string>>) => void;
  onRetryPreview?: () => void;
  onRestorePreview?: () => void;
  onDecideJoin: (id: string, approve: boolean) => void;
  onAnswer: (id: string, ...decision: Parameters<Decide>) => ReturnType<Decide>;
  onCopyPrompt?: (text: string) => void;
  onRetry: () => void;
}

const roleActionKeys = [
  {
    id: "read",
    action: "web.spaceManage.members.roleActionsRead",
    allowed: "web.spaceManage.members.roleActionsReadAllowed",
  },
  {
    id: "agents",
    action: "web.spaceManage.members.roleActionsAgents",
    allowed: "web.spaceManage.members.roleActionsAgentsAllowed",
  },
  {
    id: "write",
    action: "web.spaceManage.members.roleActionsWrite",
    allowed: "web.spaceManage.members.roleActionsWriteAllowed",
  },
  {
    id: "decide",
    action: "web.spaceManage.members.roleActionsDecide",
    allowed: "web.spaceManage.members.roleActionsDecideAllowed",
  },
  {
    id: "knowledge",
    action: "web.spaceManage.members.roleActionsKnowledge",
    allowed: "web.spaceManage.members.roleActionsKnowledgeAllowed",
  },
  {
    id: "add",
    action: "web.spaceManage.members.roleActionsAdd",
    allowed: "web.spaceManage.members.roleActionsAddAllowed",
  },
  {
    id: "roles",
    action: "web.spaceManage.members.roleActionsRoles",
    allowed: "web.spaceManage.members.roleActionsRolesAllowed",
  },
  {
    id: "remove",
    action: "web.spaceManage.members.roleActionsRemove",
    allowed: "web.spaceManage.members.roleActionsRemoveAllowed",
  },
  {
    id: "settings",
    action: "web.spaceManage.members.roleActionsSettings",
    allowed: "web.spaceManage.members.roleActionsSettingsAllowed",
  },
  {
    id: "archive",
    action: "web.spaceManage.members.roleActionsArchive",
    allowed: "web.spaceManage.members.roleActionsArchiveAllowed",
  },
] as const;

const statusKeys: Readonly<
  Record<
    string,
    | "web.spaceManage.members.statusActive"
    | "web.spaceManage.members.statusFailed"
    | "web.spaceManage.members.statusFormer"
    | "web.spaceManage.members.statusReadsOnly"
    | "web.spaceManage.members.statusWaitingForOk"
  >
> = {
  Active: "web.spaceManage.members.statusActive",
  Failed: "web.spaceManage.members.statusFailed",
  Former: "web.spaceManage.members.statusFormer",
  "Reads only": "web.spaceManage.members.statusReadsOnly",
  "Waiting for an OK": "web.spaceManage.members.statusWaitingForOk",
};

const displayDefaults = {
  sort: "name",
  facts: { work: false, former: false },
} as const;

const allowedSorts = ["name", "role"] as const;

function agentTaskLabel(t: Translate, state?: MemberTaskState): string {
  switch (state) {
    case "failed":
      return t("web.spaceManage.members.statusFailed");
    case "done":
      return t("web.spaceManage.members.statusDone");
    case "canceled":
      return t("web.spaceManage.members.statusCanceled");
    case "planned":
      return t("web.spaceManage.members.statusPlanned");
    default:
      return t("web.spaceManage.members.workingOn");
  }
}

function agentStatusLabel(t: Translate, status: string) {
  const key = Object.hasOwn(statusKeys, status)
    ? statusKeys[status]
    : undefined;
  return key ? t(key) : status;
}

function formatLeftMonth(
  t: Translate,
  format: ReturnType<typeof useFormats>,
  leftMonth: string | undefined,
  leftAt: string | undefined,
  fallback: string | undefined,
): string {
  if (leftMonth) {
    return t("web.spaceManage.members.leftInMonth", { month: leftMonth });
  }
  if (!leftAt) {
    return fallback ?? t("web.spaceManage.members.former");
  }
  const date = new Date(leftAt);
  if (Number.isNaN(date.getTime())) {
    return fallback
      ? t("web.spaceManage.members.leftInMonth", { month: fallback })
      : t("web.spaceManage.members.former");
  }
  const sameYear =
    format.isoDay(date).slice(0, 4) === format.isoDay(new Date()).slice(0, 4);
  const month = format.dateTime(date, {
    month: "long",
    ...(sameYear ? {} : { year: "numeric" }),
  });
  return t("web.spaceManage.members.leftInMonth", { month });
}

function RoleControl({
  role,
  choices,
  name,
  phone,
  note,
  onChange,
}: {
  role: SpaceRole;
  choices: readonly RoleChoice[];
  name: string;
  phone: boolean;
  note?: string;
  onChange: (role: SpaceRole) => void;
}) {
  const t = useTranslations();
  const label = t("web.spaceManage.members.roleFor", {
    name: `\u2068${name}\u2069`,
  });
  return (
    <Select<SpaceRole>
      value={role}
      presentation={phone ? "sheet" : "popover"}
      onValueChange={(value) => {
        if (
          value &&
          choices.some((choice) => choice.role === value && !choice.disabled)
        )
          onChange(value);
      }}
    >
      <span className={css.roleControl}>
        <SelectTrigger variant="row" aria-label={label}>
          <SelectValue>{spaceRoleName(t, role.toLowerCase())}</SelectValue>
        </SelectTrigger>
      </span>
      <SelectContent align="end" collisionPadding={16} sheetTitle={label}>
        <SelectList>
          {choices.map(({ role: choiceRole, disabled }) => (
            <SelectItem
              key={choiceRole}
              value={choiceRole}
              description={spaceRoleDescription(t, choiceRole)}
              disabled={disabled}
            >
              {spaceRoleName(t, choiceRole.toLowerCase())}
            </SelectItem>
          ))}
        </SelectList>
        {note && <p className={css.roleNote}>{note}</p>}
      </SelectContent>
    </Select>
  );
}

function toolScreenReaderNote(
  name: string,
  harness?: string,
): string | undefined {
  if (!harness || harnessNamedBy(name, harness)) return undefined;
  return resolveHarness(harness).name;
}

function MembersPrimaryButton({
  phone,
  agent,
  label,
  onClick,
}: {
  phone: boolean;
  agent?: boolean;
  label: string;
  onClick: () => void;
}) {
  return (
    <Button
      size={phone ? "page-action" : "md"}
      leadingIcon={agent ? Plus : UserPlus}
      variant="primary"
      onClick={onClick}
    >
      {label}
    </Button>
  );
}

export function MembersAddDock({
  agent,
  label,
  onAdd,
}: {
  agent?: boolean;
  label?: string;
  onAdd: () => void;
}) {
  const t = useTranslations();
  return (
    <div className={css.workspaceDock}>
      <Dock>
        <MembersPrimaryButton
          phone
          agent={agent}
          label={label ?? t("web.spaceManage.members.addPeople")}
          onClick={onAdd}
        />
      </Dock>
    </div>
  );
}

function MembersHeading() {
  const t = useTranslations();
  return (
    <VisuallyHidden render={<h1 />}>
      {t("web.spaceManage.members.title")}
    </VisuallyHidden>
  );
}

export function MembersView(props: MembersViewProps) {
  const t = useTranslations();
  const inheritedBase = useContext(FrameWebBase);
  const compact = useAppFrameCompact();
  const base = props.webBase ?? inheritedBase;
  const { navigation, namespace, spaceId, spaceSlug, state, phone } = props;
  if (
    !routeIsVisible(navigation, "space_members") ||
    navigation.namespace !== namespace
  )
    return null;
  const params = { namespace, space: spaceSlug };
  const allowed = allowedRouteHref(
    base,
    navigation,
    routePath("space_members", params),
    "space_members",
    { spaceId, params },
  );
  const backHref = allowedRouteHref(
    base,
    navigation,
    routePath("namespace", { namespace }),
    "namespace",
    { params: { namespace } },
  );
  if (!allowed || state === "unknown" || state === "no-access")
    return (
      <AddressStateView
        state={state === "unknown" ? "unknown" : "no-access"}
        phone={phone}
        backLabel={t("web.spaceManage.members.backToSpaces")}
        backHref={backHref}
        onNavigate={navigation.onNavigate}
      />
    );
  if (state === "offline-empty")
    return (
      <AddressStateView state="offline" phone={phone} onRetry={props.onRetry} />
    );
  if (state === "loading")
    return (
      <section className={css.page} data-space-phone={phone || undefined}>
        <SpacePageLoading
          page="members"
          release={1}
          phone={phone}
          hideTitleVisually={compact}
        />
      </section>
    );
  if (state === "error")
    return (
      <section className={css.page} data-space-phone={phone || undefined}>
        {compact ? (
          <MembersHeading />
        ) : phone ? (
          <div data-space-tab-heading="">
            <Header title={t("web.spaceManage.members.title")} />
          </div>
        ) : (
          <Header title={t("web.spaceManage.members.title")} />
        )}
        <PageListState
          title={t("web.spaceManage.members.loadErrorTitle")}
          line={t("web.spaceManage.members.loadErrorLine")}
          action={{
            label: t("web.spaceManage.members.tryAgain"),
            onClick: props.onRetry,
          }}
          pose="error"
        />
      </section>
    );
  return (
    <Roster
      key={viewStateKey(namespace, spaceId, props.personal?.holderId)}
      {...props}
      webBase={base}
    />
  );
}

type FlatAgent = {
  agent: RosterAgent;
  sponsor: RosterPerson;
};

function Roster({
  phone,
  navigation,
  namespace,
  spaceId,
  spaceSlug,
  webBase = "",
  shortcuts = false,
  space,
  organization,
  state = "ready",
  unavailableReason,
  spaceHeld,
  spaceArchived,
  spaceBanner,
  personalSpaceLineEnd,
  spaceMembersEnd,
  addPeopleOutside,
  recordUnavailableReason,
  workspaceDock,
  rows: suppliedRows,
  waiting: waitingList = [],
  waitingInbox,
  waitingIncomplete = false,
  address,
  dialog,
  removal,
  add,
  onAddAgent,
  leaveId,
  joinPrompt,
  receipt,
  refusal,
  confirmPending,
  confirmError,
  previewPending,
  previewError,
  previewReset,
  answer,
  personal,
  readerId,
  onAddress,
  onDialog,
  onRole,
  onAdd,
  onChange,
  onRefreshPreview,
  onRetryPreview,
  onRestorePreview,
  onDecideJoin,
  onAnswer,
  onCopyPrompt,
  onRetry,
}: MembersViewProps) {
  const t = useTranslations();
  const compact = useAppFrameCompact();
  const questionPhone = usePhonePreference() === true;
  const format = useFormats();
  const webSettings = useWebSettings();
  const pageSize = webSettings.lists.rows;
  const searchAfter = webSettings.lists.searchAfter;
  const origin = useRef<HTMLElement>(null);
  const moreRef = useRef<HTMLButtonElement>(null);
  const section = useRef<HTMLElement>(null);
  const ownerChoice = useRef(false);
  const [displaySheetOpen, setDisplaySheetOpen] = useState(false);
  const [displayPopoverOpen, setDisplayPopoverOpen] = useState(false);
  const restoreFormerFocusRef = useRef(false);

  const [storedChoice, setStoredChoice, resetStoredChoice] = useDisplayChoice({
    listKind: "space-members",
    person: readerId,
    defaults: displayDefaults,
    allowedSorts,
  });

  const effectiveSort: "name" | "role" =
    address.sort ?? (storedChoice.sort === "role" ? "role" : "name");
  const effectiveFormer =
    !personal && (address.former ?? Boolean(storedChoice.facts.former));
  const effectiveWork = !phone && Boolean(storedChoice.facts.work);
  const displayChanged =
    effectiveSort !== "name" ||
    (!personal && effectiveFormer) ||
    (!phone && effectiveWork);

  const activeTab: "people" | "agents" =
    address.show === "agents" ? "agents" : "people";

  const prompt = joinPrompt;
  const promptScope =
    prompt &&
    [namespace, spaceId, spaceSlug, leaveId, state, prompt].join("\n");
  const [copyState, setCopyState] = useState<{
    scope?: string;
    fallback?: string;
  }>({ scope: promptScope });
  const [manualAttempt, setManualAttempt] = useState(0);
  if (copyState.scope !== promptScope) setCopyState({ scope: promptScope });
  const activeCopy = useRef<object | undefined>(undefined);
  useLayoutEffect(
    () => () => {
      activeCopy.current = undefined;
    },
    [promptScope],
  );
  function copyPrompt(value: string) {
    const attempt = {};
    activeCopy.current = attempt;
    void copyText(value).then(
      () => {
        if (activeCopy.current === attempt)
          setCopyState({ scope: promptScope });
        onCopyPrompt?.(value);
      },
      () => {
        if (activeCopy.current !== attempt) return;
        setCopyState({ scope: promptScope, fallback: value });
        setManualAttempt((current) => current + 1);
      },
    );
  }

  const taskHref = (
    href?: string,
    expected: RouteId | readonly RouteId[] = ["task", "goal", "request"],
  ) =>
    allowedRouteHref(webBase, navigation, href, expected, {
      spaceId,
      params: { namespace, space: spaceSlug },
    });

  const offline = state === "offline";
  const held = offline
    ? t("web.spaceManage.members.offline")
    : unavailableReason;
  const waitingRestriction = offline ? held : (recordUnavailableReason ?? held);
  const canRemove = Boolean(
    !offline && !spaceArchived && navigation.permissions?.has("write_content"),
  );
  const canWrite = Boolean(
    !held && !spaceArchived && navigation.permissions?.has("write_content"),
  );
  const canAdd = Boolean(add && canWrite);
  const canAddAgent = Boolean(
    !personal && !held && !spaceArchived && onAddAgent,
  );
  const addKey = viewStateKey(add?.initialId, add?.initialName);
  const [addDraft, setAddDraft] = useState<{ key: string; name: string }>();
  if (addDraft && dialog?.kind !== "add") setAddDraft(undefined);
  const keptAdd = !canAdd && Boolean(addDraft?.name);
  const size = phone ? "touch" : "lg";

  const rows = useMemo(
    () =>
      personal
        ? suppliedRows
            .filter(({ id, left }) => id === personal.holderId && !left)
            .map((person) => ({
              ...person,
              agents: person.agents.filter(({ join }) => !join),
            }))
        : suppliedRows,
    [personal, suppliedRows],
  );

  const currentPeople = useMemo(() => rows.filter(({ left }) => !left), [rows]);
  const allPeoplePool = useMemo(
    () => (effectiveFormer ? rows : currentPeople),
    [currentPeople, effectiveFormer, rows],
  );

  const currentAgentsList = useMemo<FlatAgent[]>(
    () =>
      currentPeople.flatMap((sponsor) =>
        sponsor.agents
          .filter(({ left }) => !left)
          .map((agent) => ({ agent, sponsor })),
      ),
    [currentPeople],
  );
  const currentActiveAgentCount = useMemo(
    () => currentAgentsList.filter(({ agent }) => !agent.pending).length,
    [currentAgentsList],
  );
  const allAgentsPool = useMemo<FlatAgent[]>(() => {
    if (!effectiveFormer) return currentAgentsList;
    return rows.flatMap((sponsor) => {
      const agents = sponsor.left
        ? sponsor.agents
        : [...sponsor.agents, ...(sponsor.formerAgents ?? [])];
      return agents.map((agent) => ({ agent, sponsor }));
    });
  }, [currentAgentsList, effectiveFormer, rows]);

  const roleFilter = address.filters.role ?? [];
  const matchesRole = (role: SpaceRole) =>
    !roleFilter.length || roleFilter.includes(role);
  const isMatch = (name: string) => matchesFoldedText(name, address.query);

  const filteredPeople = allPeoplePool
    .filter((person) => matchesRole(person.role) && isMatch(person.name))
    .sort(
      (a, b) =>
        (effectiveSort === "role"
          ? roles.indexOf(a.role) - roles.indexOf(b.role)
          : 0) ||
        format.compare(a.name, b.name) ||
        format.compare(a.id, b.id),
    );

  const filteredAgents = allAgentsPool
    .filter(
      ({ agent, sponsor }) =>
        matchesRole(agent.role) &&
        (isMatch(agent.name) || isMatch(sponsor.name)),
    )
    .sort(
      (a, b) =>
        (effectiveSort === "role"
          ? roles.indexOf(a.agent.role) - roles.indexOf(b.agent.role)
          : 0) ||
        format.compare(a.agent.name, b.agent.name) ||
        format.compare(a.agent.id, b.agent.id),
    );

  const activeTotal =
    activeTab === "people" ? filteredPeople.length : filteredAgents.length;
  const tabPoolSize =
    activeTab === "people" ? allPeoplePool.length : allAgentsPool.length;
  const showToolbar =
    tabPoolSize > searchAfter ||
    address.query.length > 0 ||
    roleFilter.length > 0;
  const prevShowToolbarRef = useRef(showToolbar);

  useLayoutEffect(() => {
    const moved = prevShowToolbarRef.current !== showToolbar;
    prevShowToolbarRef.current = showToolbar;
    if (
      !moved ||
      phone ||
      !displayPopoverOpen ||
      !restoreFormerFocusRef.current
    )
      return;
    restoreFormerFocusRef.current = false;
    const formerLabel = t("web.spaceManage.members.showFormer");
    const items = document.body.querySelectorAll<HTMLElement>(
      '[role="menuitemcheckbox"]',
    );
    for (const item of items) {
      if (item.textContent.trim() === formerLabel) {
        item.focus();
        break;
      }
    }
  }, [displayPopoverOpen, phone, showToolbar, t]);

  const page = Math.min(
    Math.max(0, address.page),
    Math.max(0, Math.ceil(activeTotal / pageSize) - 1),
  );

  const roleFilterFields = [
    {
      id: "role",
      label: t("web.spaceManage.members.filterRole"),
      options: roles.map((role) => ({
        value: role,
        label: spaceRoleName(t, role.toLowerCase()),
        count:
          activeTab === "people"
            ? allPeoplePool.filter(
                (person) => person.role === role && isMatch(person.name),
              ).length
            : allAgentsPool.filter(
                ({ agent, sponsor }) =>
                  agent.role === role &&
                  (isMatch(agent.name) || isMatch(sponsor.name)),
              ).length,
      })),
    },
  ];

  const allAgentsOf = (person: RosterPerson) =>
    person.formerAgents
      ? [...person.agents, ...person.formerAgents]
      : person.agents;
  const selectedPerson = rows.find(({ id }) => id === address.record);
  const sponsor = rows.find((person) =>
    allAgentsOf(person).some(({ id }) => id === address.record),
  );
  const selectedAgent = sponsor
    ? allAgentsOf(sponsor).find(({ id }) => id === address.record)
    : undefined;
  const changingAgent =
    dialog && "id" in dialog
      ? rows.flatMap(({ agents }) => agents).find(({ id }) => id === dialog.id)
      : undefined;
  const changingPerson = changingAgent
    ? agentAsMember(changingAgent)
    : dialog && "id" in dialog
      ? rows.find(({ id }) => id === dialog.id)
      : undefined;

  function open(id: string) {
    origin.current =
      document.activeElement instanceof HTMLElement
        ? document.activeElement
        : null;
    onAddress({ ...address, record: id });
  }
  function close() {
    onAddress({ ...address, record: undefined });
  }

  function displaySortOptions() {
    return {
      options: [
        { id: "name", label: t("web.spaceManage.members.sortByName") },
        { id: "role", label: t("web.spaceManage.members.sortByRole") },
      ],
      value: effectiveSort,
      onChange: (id: string) => {
        const nextSort: "name" | "role" = id === "role" ? "role" : "name";
        setStoredChoice({ sort: nextSort });
        onAddress({ ...address, sort: undefined, page: 0 });
      },
    };
  }

  const displayFacts = [
    ...(!phone
      ? [
          {
            id: "work",
            label: t("web.spaceManage.members.showWork"),
            shown: effectiveWork,
          },
        ]
      : []),
    ...(!personal
      ? [
          {
            id: "former",
            label: t("web.spaceManage.members.showFormer"),
            shown: effectiveFormer,
          },
        ]
      : []),
  ];

  function handleDisplayFactChange(id: string, shown: boolean) {
    if (id === "work") {
      setStoredChoice({ facts: { work: shown } });
      if (address.page !== 0) onAddress({ ...address, page: 0 });
    } else if (id === "former") {
      if (!phone && displayPopoverOpen) restoreFormerFocusRef.current = true;
      setStoredChoice({ facts: { former: shown } });
      onAddress({ ...address, former: undefined, page: 0 });
    }
  }

  function handleDisplayReset() {
    resetStoredChoice();
    onAddress({
      ...address,
      sort: undefined,
      former: undefined,
      page: 0,
    });
  }

  const displayControl = (
    <DisplayMenu
      presentation={phone ? "sheet" : "popover"}
      open={phone ? displaySheetOpen : displayPopoverOpen}
      onOpenChange={phone ? setDisplaySheetOpen : setDisplayPopoverOpen}
      finalFocus={phone ? () => moreRef.current : undefined}
      sorts={displaySortOptions()}
      facts={displayFacts.length ? displayFacts : undefined}
      onFactChange={handleDisplayFactChange}
      changed={displayChanged}
      onReset={handleDisplayReset}
      triggerLabel={t("web.spaceManage.members.display")}
      className={showToolbar && !phone ? css.toolbarDisplay : undefined}
    />
  );

  function roleFact(record: RosterPerson | RosterAgent): Fact {
    return {
      label: t("web.spaceManage.members.filterRole"),
      value:
        canWrite &&
        record.roleChoices?.length &&
        record.id !== personal?.holderId ? (
          <RoleControl
            role={record.role}
            choices={record.roleChoices}
            name={record.name}
            phone={phone}
            note={
              "agents" in record
                ? (record.lockReason ?? record.capNote ?? record.capReason)
                : undefined
            }
            onChange={(role) => {
              onRole(record, role);
            }}
          />
        ) : (
          spaceRoleName(t, record.role.toLowerCase())
        ),
      detail: "capReason" in record ? record.capReason : undefined,
    };
  }

  const ownedGoals =
    selectedPerson?.tasks?.filter(({ id }) => id.startsWith("G-")) ?? [];
  const personWork = ownedGoals.length
    ? ownedGoals
    : (selectedPerson?.tasks ?? []);
  function workLinks(
    items: NonNullable<RosterPerson["tasks"]>,
    plainTitle = false,
  ) {
    return (
      <ul className={plainTitle ? css.goalEntries : css.workLinks}>
        {items.map((task) => {
          const href = taskHref(task.href);
          const title = plainTitle ? (task.name ?? task.title) : task.title;
          return (
            <li key={task.id}>
              {href ? (
                <Link
                  variant="ink"
                  href={href}
                  onClick={(event) => {
                    followRouteLink(event, href, navigation.onNavigate);
                  }}
                >
                  {title}
                </Link>
              ) : (
                title
              )}
            </li>
          );
        })}
      </ul>
    );
  }
  const personFacts: Fact[] = selectedPerson
    ? [
        roleFact(selectedPerson),
        {
          label: t("web.spaceManage.members.joined"),
          value: keepTogether(selectedPerson.joined),
          detail: selectedPerson.throughReach
            ? t("web.spaceManage.members.joinedThroughReach")
            : undefined,
        },
        ...(selectedPerson.left
          ? [
              {
                label: t("web.spaceManage.members.left"),
                value: keepTogether(selectedPerson.left),
              },
            ]
          : []),
        ...(selectedPerson.tasks !== undefined
          ? [
              {
                label: ownedGoals.length
                  ? t("web.spaceManage.members.owns")
                  : t("web.spaceManage.members.work"),
                value: personWork.length
                  ? workLinks(personWork, Boolean(ownedGoals.length))
                  : t("web.spaceManage.members.noCurrentWork"),
              },
            ]
          : []),
        ...(selectedPerson.passedRequests?.length
          ? [
              {
                label: t("web.spaceManage.members.requestsPassedTo"),
                value: workLinks(selectedPerson.passedRequests),
              },
            ]
          : []),
        ...(selectedPerson.agents.length
          ? [
              {
                label: t("web.spaceManage.members.agents"),
                value: (
                  <ul className={css.factEntries}>
                    {selectedPerson.agents.map((agent) => (
                      <li key={agent.id}>
                        <Link
                          render={<button type="button" />}
                          onClick={() => {
                            onAddress({ ...address, record: agent.id });
                          }}
                        >
                          <Agent {...agent} label />
                        </Link>
                      </li>
                    ))}
                  </ul>
                ),
              },
            ]
          : []),
      ]
    : [];

  const agentTaskHref = taskHref(selectedAgent?.task?.href, "task");
  const agentFacts: Fact[] =
    selectedAgent && sponsor
      ? [
          {
            label: t("web.spaceManage.members.agentOf"),
            value: (
              <span className={css.identity}>
                <Face name={sponsor.name} />
                <span>{sponsor.name}</span>
              </span>
            ),
          },
          ...(selectedAgent.task
            ? [
                {
                  label: agentTaskLabel(t, selectedAgent.task.state),
                  value: agentTaskHref ? (
                    <Link
                      href={agentTaskHref}
                      onClick={(event) => {
                        followRouteLink(
                          event,
                          agentTaskHref,
                          navigation.onNavigate,
                        );
                      }}
                    >
                      {selectedAgent.task.title}
                    </Link>
                  ) : (
                    selectedAgent.task.title
                  ),
                },
              ]
            : []),
          roleFact(selectedAgent),
          ...(selectedAgent.joined
            ? [
                {
                  label: t("web.spaceManage.members.joined"),
                  value: keepTogether(selectedAgent.joined),
                },
              ]
            : []),
          ...(selectedAgent.left
            ? [
                {
                  label: t("web.spaceManage.members.left"),
                  value: keepTogether(selectedAgent.left),
                },
              ]
            : []),
        ]
      : [];

  const agentPageHref =
    selectedAgent?.href &&
    allowedRouteHref(webBase, navigation, selectedAgent.href, "agent");

  const showCopyPrompt = Boolean(prompt || canAddAgent);
  const hasDesktopMore = !personal;
  const showMoreMenu = phone || hasDesktopMore;
  const menu = showMoreMenu && (
    <Menu presentation={phone ? "sheet" : "popover"}>
      <MenuTrigger
        ref={moreRef}
        render={
          <IconButton
            className={css.more}
            icon={Ellipsis}
            label={t("web.spaceManage.members.membershipActions")}
          />
        }
      />
      <MenuContent aria-label={t("web.spaceManage.members.membershipActions")}>
        {phone && (
          <MenuItem
            onSelect={() => {
              setDisplaySheetOpen(true);
            }}
          >
            {t("web.spaceManage.members.display")}
          </MenuItem>
        )}
        {phone && !personal && <MenuSeparator />}
        {!personal && (
          <MenuItem
            onSelect={() => {
              onDialog({ kind: "roles" });
            }}
          >
            {t("web.spaceManage.members.whatRolesCanDo")}
          </MenuItem>
        )}
        {showCopyPrompt && (
          <MenuItem
            onSelect={() => {
              if (prompt) copyPrompt(prompt);
              else onAddAgent?.();
            }}
          >
            {t("web.spaceManage.members.copyJoinPrompt")}
          </MenuItem>
        )}
        {!personal && leaveId && (
          <MenuItem
            disabled={!!held}
            onSelect={() => {
              onDialog({ kind: "leave", id: leaveId });
            }}
          >
            <span>
              {t.rich("web.spaceManage.members.leaveSpace", {
                space,
                bdi: (chunks) => <bdi>{chunks}</bdi>,
              })}
            </span>
          </MenuItem>
        )}
      </MenuContent>
    </Menu>
  );

  const hasFilters = address.query.length > 0 || roleFilter.length > 0;
  const emptyAgentsTab =
    activeTab === "agents" && !hasFilters && allAgentsPool.length === 0;
  const primaryButton =
    activeTab === "agents"
      ? canAddAgent &&
        (phone || (!dialog && !emptyAgentsTab)) && (
          <MembersPrimaryButton
            phone={phone}
            agent
            label={t("web.spaceManage.members.addAgent")}
            onClick={() => {
              onAddAgent?.();
            }}
          />
        )
      : !personal &&
        add &&
        (phone || !dialog) &&
        canWrite && (
          <MembersPrimaryButton
            phone={phone}
            label={t("web.spaceManage.members.addPeople")}
            onClick={() => {
              onDialog({ kind: "add" });
            }}
          />
        );

  const personalLine = personal && (
    <p className={css.personalLine}>
      {t("web.spaceManage.members.justYouHere")}
      {filled(personalSpaceLineEnd) && " "}
      {personalSpaceLineEnd}
    </p>
  );

  const refusalNotice = refusal && (
    <Notice role="alert" tone="warning" className={css.notice}>
      {refusal}
    </Notice>
  );
  const refusalInRecord = phone && Boolean(selectedPerson || selectedAgent);

  const pagePeople = filteredPeople.slice(
    page * pageSize,
    (page + 1) * pageSize,
  );
  const pageAgents = filteredAgents.slice(
    page * pageSize,
    (page + 1) * pageSize,
  );

  const firstWait = waitingList[0];
  const waitHref =
    firstWait && allowedRouteHref(webBase, navigation, firstWait.href, "inbox");
  const moreWaitHref =
    waitingInbox &&
    allowedRouteHref(webBase, navigation, waitingInbox, "inbox");
  const waitingGroup = (waitingIncomplete || firstWait) && (
    <div className={css.waitingSection}>
      {firstWait && (
        <RequestPane
          compact
          aria-label={t("web.spaceManage.members.waitingOnYou")}
        >
          <div className={css.waitingCard}>
            {firstWait.askerKind === "agent" ? (
              <Agent
                name={firstWait.name}
                tileSize={phone ? "lg" : "md"}
                harness={firstWait.harness}
                tint={firstWait.tint}
              />
            ) : (
              <Face name={firstWait.name} />
            )}
            <div>
              <div className={css.waitingByline}>
                {t.rich(
                  firstWait.blocking
                    ? "web.spaceManage.members.asksHoldsUp"
                    : "web.spaceManage.members.asks",
                  {
                    name: firstWait.name,
                    phone: phone ? "yes" : "no",
                    hold: (chunks) => <div>{chunks}</div>,
                    bdi: (chunks) => <bdi>{chunks}</bdi>,
                  },
                )}
              </div>
              {firstWait.question && <p dir="auto">{firstWait.question}</p>}
            </div>
            {waitHref && (
              <Button
                variant="primary"
                size={phone ? "page-action" : "lg"}
                aria-label={t("web.spaceManage.members.answerAsker", {
                  name: firstWait.name,
                })}
                render={
                  <a
                    href={waitHref}
                    onClick={(event) => {
                      followRouteLink(event, waitHref, navigation.onNavigate);
                    }}
                  />
                }
              >
                {t("web.spaceManage.members.answer")}
              </Button>
            )}
          </div>
        </RequestPane>
      )}
      {moreWaitHref && (waitingIncomplete || waitingList.length > 1) && (
        <Link
          variant="quiet"
          className={css.moreWaiting}
          href={moreWaitHref}
          onClick={(event) => {
            followRouteLink(event, moreWaitHref, navigation.onNavigate);
          }}
        >
          {waitingIncomplete
            ? t("web.spaceManage.members.openWaiting")
            : t("web.spaceManage.members.moreWaiting", {
                count: waitingList.length - 1,
              })}
          <Icon icon={ChevronRight} />
        </Link>
      )}
      {waitingIncomplete && (
        <Notice role="alert" tone="warning" className={css.waitingNotice}>
          <span>{t("web.spaceManage.members.waitingLoadError")}</span>
          <Button variant="ghost" size="sm" onClick={onRetry}>
            {t("web.spaceManage.members.tryAgain")}
          </Button>
        </Notice>
      )}
    </div>
  );

  const list = (
    <div className={css.roster}>
      {activeTab === "people" ? (
        pagePeople.length > 0 ? (
          <SpaceMemberRowGroup phone={phone} inset>
            {pagePeople.map((person) => (
              <SpaceMemberRow
                key={person.left ? `${person.id}:${person.left}` : person.id}
                data-member={person.id}
                phone={phone}
                mark={
                  <span aria-hidden="true">
                    <Face name={person.name} pale={Boolean(person.left)} />
                  </span>
                }
                name={person.name}
                you={readerId !== undefined && person.id === readerId}
                former={Boolean(person.left)}
                work={
                  effectiveWork && !person.left ? person.workSummary : undefined
                }
                end={
                  person.left
                    ? formatLeftMonth(
                        t,
                        format,
                        person.leftMonth,
                        person.leftAt,
                        person.left,
                      )
                    : spaceRoleName(t, person.role.toLowerCase())
                }
                selected={person.id === address.record}
                onOpen={() => {
                  open(person.id);
                }}
              />
            ))}
          </SpaceMemberRowGroup>
        ) : !rows.length ? (
          <PageListState
            title={t("web.spaceManage.members.emptyTitle")}
            line={t("web.spaceManage.members.emptyLine")}
            action={
              !personal && add && canWrite
                ? {
                    label: t("web.spaceManage.members.addPeople"),
                    onClick: () => {
                      onDialog({ kind: "add" });
                    },
                  }
                : undefined
            }
          />
        ) : (
          <NoListMatches
            message={t("web.spaceManage.members.noMatch")}
            onClear={() => {
              onAddress({ ...address, query: "", filters: {}, page: 0 });
              section.current?.querySelector("input")?.focus();
            }}
          />
        )
      ) : pageAgents.length > 0 ? (
        <SpaceMemberRowGroup phone={phone} inset>
          {pageAgents.map(({ agent }) => {
            const visibleState =
              agent.spaceState &&
              (!agent.spaceState.requiresWork || effectiveWork)
                ? agent.spaceState
                : undefined;
            return (
              <SpaceMemberRow
                key={agent.left ? `${agent.id}:${agent.left}` : agent.id}
                phone={phone}
                mark={
                  <Agent
                    name={agent.name}
                    harness={agent.harness}
                    tint={agent.tint}
                  />
                }
                name={agent.name}
                screenReaderNote={toolScreenReaderNote(
                  agent.name,
                  agent.harness,
                )}
                former={Boolean(agent.left)}
                work={effectiveWork ? agent.task?.title : undefined}
                end={
                  agent.left
                    ? formatLeftMonth(
                        t,
                        format,
                        agent.leftMonth,
                        agent.leftAt,
                        agent.left,
                      )
                    : visibleState?.label
                }
                tone={agent.left ? undefined : visibleState?.tone}
                since={agent.left ? undefined : visibleState?.since}
                selected={agent.id === address.record}
                onOpen={() => {
                  const ok = allowedRouteHref(
                    webBase,
                    navigation,
                    agent.okHref,
                    "inbox",
                  );
                  if (!ok) open(agent.id);
                  else if (navigation.onNavigate) navigation.onNavigate(ok);
                  else window.location.assign(ok);
                }}
              />
            );
          })}
        </SpaceMemberRowGroup>
      ) : hasFilters ? (
        <NoListMatches
          message={t("web.spaceManage.members.noMatch")}
          onClear={() => {
            onAddress({ ...address, query: "", filters: {}, page: 0 });
            section.current?.querySelector("input")?.focus();
          }}
        />
      ) : (
        <PageListState
          title={t("web.spaceManage.members.noAgentsTitle")}
          line={
            canAddAgent ? t("web.spaceManage.members.noAgentsLine") : undefined
          }
          action={
            !phone && canAddAgent
              ? {
                  label: t("web.spaceManage.members.addAgent"),
                  onClick: () => {
                    onAddAgent?.();
                  },
                }
              : undefined
          }
        />
      )}
      {activeTotal > pageSize && (
        <nav
          className={css.rosterFoot}
          aria-label={t("web.spaceManage.members.membersPages")}
        >
          <Button
            size={size}
            disabled={page === 0}
            onClick={() => {
              onAddress({ ...address, page: page - 1 });
            }}
          >
            {t("web.spaceManage.members.previous")}
          </Button>
          <Button
            size={size}
            disabled={(page + 1) * pageSize >= activeTotal}
            onClick={() => {
              onAddress({ ...address, page: page + 1 });
            }}
          >
            {t("web.spaceManage.members.next")}
          </Button>
        </nav>
      )}
      {spaceMembersEnd}
    </div>
  );

  const candidate = selectedAgent?.waiting;
  const waiting = candidate?.target.spaceId === spaceId ? candidate : undefined;
  const join = selectedAgent?.join;
  const waitingTarget =
    waiting && requestTargetHref(webBase, navigation, waiting.target);
  const focused =
    waitingTarget &&
    !needsStepUp(waiting) &&
    isReleased("focused_view", navigation.released)
      ? requestHref({
          ...waiting,
          target: { ...waiting.target, href: waitingTarget },
        })
      : undefined;
  const stepUpHref =
    waitingTarget &&
    needsStepUp(waiting) &&
    isReleased("step_up", navigation.released)
      ? allowedRouteHref(
          webBase,
          navigation,
          waiting.stepUpHref,
          ["request_link", "goal_link", "step_up_link"],
          { spaceId },
        )
      : undefined;
  const mayAnswer = Boolean(
    waitingTarget &&
    selectedAgent?.mayAnswer &&
    canWrite &&
    !waitingRestriction,
  );
  const showAgeInByline = mayAnswer;
  const decisionHref = mayAnswer ? stepUpHref : undefined;
  const requestLink = decisionHref ?? focused;
  const currentAnswer =
    waiting &&
    answer?.requestId === waiting.id &&
    answer.submittedVersion === waiting.submittedVersion
      ? answer
      : undefined;
  const answerKey =
    waiting &&
    viewStateKey(
      waiting.id,
      waiting.targetRequestId,
      waiting.assignedTo,
      waiting.kind,
      waiting.submittedVersion,
      waiting.target.section,
      waiting.target.objectKey,
      waitingTarget,
      mayAnswer,
      waiting.question,
      waiting.options &&
        viewStateKey(
          ...waiting.options.map(({ id, label }) => viewStateKey(id, label)),
        ),
    );
  const receiptForAnswer = currentAnswer?.receipt && {
    ...currentAnswer.receipt,
    onUndo: mayAnswer ? currentAnswer.receipt.onUndo : undefined,
  };
  const permittedChange =
    changingPerson &&
    dialog &&
    "id" in dialog &&
    (dialog.kind === "leave"
      ? leaveId === changingPerson.id
      : dialog.kind === "remove"
        ? (spaceHeld ? canRemove : canWrite) && changingPerson.mayRemove
        : canWrite &&
          changingPerson.role !== "Viewer" &&
          changingPerson.roleChoices?.some(
            ({ role, disabled }) => role === "Viewer" && !disabled,
          ));

  return (
    <section
      ref={section}
      tabIndex={-1}
      data-section-search=""
      className={css.page}
      data-space-phone={phone || undefined}
    >
      <div className={css.column}>
        {unavailableReason && !offline && (
          <p className={css.readOnlyLine} role="status">
            {unavailableReason}
          </p>
        )}
        {compact ? (
          <>
            <MembersHeading />
            <PhoneHeaderEnd>{menu}</PhoneHeaderEnd>
          </>
        ) : phone ? (
          <>
            <div data-space-tab-heading="">
              <Header title={t("web.spaceManage.members.title")} />
            </div>
            <PhoneHeaderEnd>{menu}</PhoneHeaderEnd>
          </>
        ) : (
          <Header
            title={t("web.spaceManage.members.title")}
            actions={
              <>
                {!showToolbar && displayControl}
                {personalLine ?? primaryButton}
                {menu}
              </>
            }
          />
        )}
        {phone && displayControl}
        {spaceBanner}
        {copyState.scope === promptScope && copyState.fallback && (
          <ManualCopy
            key={manualAttempt}
            value={copyState.fallback}
            label={t("web.spaceManage.members.manualPromptLabel")}
          />
        )}
        {offline ? <OfflineNotice onRetry={onRetry} /> : <FrameOfflineNotice />}
        {receipt && (
          <Notice role="status" tone="success" className={css.notice}>
            {receipt}
          </Notice>
        )}
        {!refusalInRecord && refusalNotice}
        {waitingGroup}
        <div className={css.tabsRow}>
          <SegmentedControl
            aria-label={t("web.spaceManage.members.membersTabs")}
            value={activeTab}
            onValueChange={(value) => {
              if (value !== "people" && value !== "agents") return;
              onAddress({ ...address, show: value, page: 0 });
            }}
          >
            <SegmentedControlIndicator />
            <SegmentedControlItem value="people">
              {t("web.spaceManage.members.peopleCount", {
                count: currentPeople.length,
              })}
            </SegmentedControlItem>
            <SegmentedControlItem value="agents">
              {t("web.spaceManage.members.agentsCount", {
                count: currentActiveAgentCount,
              })}
            </SegmentedControlItem>
          </SegmentedControl>
        </div>
        {showToolbar && (
          <ListToolbar
            phone={phone}
            immediatePhone
            label={t("web.spaceManage.members.searchMembers")}
            query={address.query}
            onQueryChange={(query) => {
              onAddress({ ...address, query, page: 0 });
            }}
            fields={roleFilterFields}
            filters={address.filters}
            onFiltersChange={(filters) => {
              onAddress({ ...address, filters, page: 0 });
            }}
            sortControl={!phone ? displayControl : undefined}
          />
        )}
        <div className={css.overlayLayout}>
          <RecordLayout list={list}>
            {(selectedPerson || selectedAgent) && (
              <RecordPane
                key={address.record}
                phone={phone}
                reflowTitle
                compact={!selectedPerson}
                title={
                  selectedPerson ? (
                    <span className={css.identity}>
                      <Face name={selectedPerson.name} />
                      <span>{selectedPerson.name}</span>
                    </span>
                  ) : (
                    selectedAgent && (
                      <Agent
                        {...selectedAgent}
                        label
                        labelContent={
                          agentPageHref ? (
                            <Link
                              variant="ink"
                              href={agentPageHref}
                              onClick={(event) => {
                                followRouteLink(
                                  event,
                                  agentPageHref,
                                  navigation.onNavigate,
                                );
                              }}
                            >
                              {selectedAgent.name}
                            </Link>
                          ) : (
                            selectedAgent.name
                          )
                        }
                      />
                    )
                  )
                }
                onClose={close}
                returnFocus={origin}
                actions={
                  !personal &&
                  (spaceHeld ? canRemove : canWrite) &&
                  selectedPerson?.mayRemove && (
                    <Menu presentation={phone ? "sheet" : "popover"}>
                      <MenuTrigger
                        render={
                          <IconButton
                            className={css.more}
                            icon={Ellipsis}
                            label={t("web.spaceManage.members.actionsFor", {
                              name: `\u2068${selectedPerson.name}\u2069`,
                            })}
                          />
                        }
                      />
                      <MenuContent
                        aria-label={t("web.spaceManage.members.actionsFor", {
                          name: `\u2068${selectedPerson.name}\u2069`,
                        })}
                      >
                        <MenuItem
                          onSelect={() => {
                            onDialog({ kind: "remove", id: selectedPerson.id });
                          }}
                        >
                          <span>
                            {t.rich("web.spaceManage.members.removeFromSpace", {
                              space,
                              bdi: (chunks) => <bdi>{chunks}</bdi>,
                            })}
                          </span>
                        </MenuItem>
                      </MenuContent>
                    </Menu>
                  )
                }
              >
                <div
                  className={css.recordContent}
                  data-phone={phone || undefined}
                >
                  {selectedAgent &&
                    !waiting &&
                    !join &&
                    selectedAgent.task?.state !== "failed" && (
                      <Dot
                        word={
                          selectedAgent.spaceState?.kind === "failed"
                            ? t("web.spaceManage.members.statusFailed")
                            : agentStatusLabel(t, selectedAgent.status)
                        }
                        tone={
                          selectedAgent.spaceState?.kind === "failed"
                            ? "off"
                            : selectedAgent.tone
                        }
                      />
                    )}
                  {selectedAgent && join && (
                    <WaitingCard
                      action={{
                        id: join.id,
                        heading: t("web.spaceManage.members.waitingOnYou"),
                        lead: (
                          <Agent
                            {...selectedAgent}
                            label
                            suffix={t(
                              "web.spaceManage.members.waitingForOkSuffix",
                            )}
                          />
                        ),
                        title: join.title,
                        short: join.title,
                        openLabel: t("web.spaceManage.members.review"),
                        detail: join.description,
                        actions:
                          selectedAgent.mayAnswer && canWrite ? (
                            <div
                              className={css.waitingActions}
                              data-phone={phone || undefined}
                            >
                              <Button
                                size={size}
                                variant="primary"
                                onClick={() => {
                                  onDecideJoin(join.id, true);
                                }}
                              >
                                {t("web.spaceManage.members.approve")}
                              </Button>
                              <Button
                                size={size}
                                onClick={() => {
                                  onDecideJoin(join.id, false);
                                }}
                              >
                                {t("web.spaceManage.members.decline")}
                              </Button>
                            </div>
                          ) : (
                            held && <p>{held}</p>
                          ),
                      }}
                    />
                  )}
                  {selectedAgent && waiting && (
                    <WaitingCard
                      key={answerKey}
                      action={
                        receiptForAnswer
                          ? undefined
                          : {
                              id: waiting.id,
                              heading: selectedAgent.waitingFor
                                ? t("web.spaceManage.members.waitingOnWho", {
                                    who: `\u2068${selectedAgent.waitingFor}\u2069`,
                                  })
                                : t("web.spaceManage.members.waitingOnYou"),
                              lead: (
                                <Agent
                                  {...selectedAgent}
                                  label
                                  suffix={
                                    showAgeInByline
                                      ? keepTogether(
                                          t(
                                            "web.spaceManage.members.asksAgeSuffix",
                                            {
                                              age: waiting.age,
                                            },
                                          ),
                                        )
                                      : t("web.spaceManage.members.asksSuffix")
                                  }
                                />
                              ),
                              title: keepTogether(waiting.question),
                              short: t(
                                "web.spaceManage.members.answerQuestion",
                              ),
                              openLabel: t("web.spaceManage.members.answer"),
                              detail: !showAgeInByline && (
                                <>
                                  {keepTogether(
                                    t("web.spaceManage.members.askedAgo", {
                                      age: waiting.age,
                                    }),
                                  )}
                                  {waitingRestriction && (
                                    <p>{waitingRestriction}</p>
                                  )}
                                </>
                              ),
                              actions: currentAnswer?.held ? (
                                <div className={css.heldAnswer}>
                                  <p role="status">
                                    {t("web.spaceManage.members.answerHeld", {
                                      held: currentAnswer.held,
                                    })}
                                  </p>
                                  {mayAnswer && currentAnswer.undo && (
                                    <Button
                                      variant="ghost"
                                      size={size}
                                      onClick={currentAnswer.undo}
                                    >
                                      {t("web.spaceManage.members.undo")}
                                    </Button>
                                  )}
                                </div>
                              ) : mayAnswer &&
                                waiting.kind === "Question" &&
                                !needsStepUp(waiting) ? (
                                <InlineDecision
                                  request={waiting}
                                  phone={phone}
                                  shortcuts={shortcuts}
                                  navigation={navigation}
                                  askerTint={selectedAgent.tint}
                                  onDecision={(...decision) =>
                                    onAnswer(waiting.id, ...decision)
                                  }
                                />
                              ) : requestLink ? (
                                <Link
                                  href={requestLink}
                                  onClick={(event) => {
                                    followRouteLink(
                                      event,
                                      requestLink,
                                      navigation.onNavigate,
                                    );
                                  }}
                                >
                                  {decisionHref
                                    ? t(
                                        "web.spaceManage.members.continueToApproval",
                                      )
                                    : t("web.spaceManage.members.openRequest")}
                                </Link>
                              ) : undefined,
                            }
                      }
                      receipt={receiptForAnswer}
                    />
                  )}
                  {refusalInRecord && refusalNotice}
                  <FactList
                    variant="detail"
                    valueStyle="plain"
                    facts={selectedPerson ? personFacts : agentFacts}
                  />
                </div>
              </RecordPane>
            )}
          </RecordLayout>
        </div>
        {phone &&
          !workspaceDock &&
          !!rows.length &&
          !selectedPerson &&
          !selectedAgent &&
          primaryButton && <Dock>{primaryButton}</Dock>}
        {phone && !selectedPerson && !selectedAgent && personalLine && (
          <Dock>{personalLine}</Dock>
        )}
        {!personal && dialog?.kind === "roles" && (
          <Modal
            title={t("web.spaceManage.members.whatRolesCanDo")}
            phone={phone}
            scrollBody
            onClose={() => {
              onDialog();
            }}
          >
            <table className={css.roleTable}>
              <thead>
                <tr>
                  <th scope="col">
                    {t("web.spaceManage.members.roleTableMay")}
                  </th>
                  <th scope="col">
                    {t("web.spaceManage.members.roleTableRoles")}
                  </th>
                </tr>
              </thead>
              <tbody>
                {roleActionKeys.map(({ id, action, allowed }) => (
                  <tr key={id}>
                    <th scope="row">{t(action)}</th>
                    <td>{t(allowed)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </Modal>
        )}
        {!personal && dialog?.kind === "add" && (keptAdd || canAdd) && (
          <AddPeople
            key={keptAdd ? addDraft?.key : addKey}
            {...(add ?? {})}
            candidates={canAdd ? (add?.candidates ?? []) : []}
            availableRoles={canAdd ? (add?.availableRoles ?? []) : []}
            name={
              keptAdd || addDraft?.key === addKey
                ? (addDraft?.name ?? "")
                : (add?.initialName ?? "")
            }
            onNameChange={(name) => {
              setAddDraft({ key: addKey, name });
            }}
            readOnly={!canAdd}
            current={currentPeople}
            phone={phone}
            space={space}
            spaceId={spaceId}
            addPeopleOutside={canAdd ? addPeopleOutside : undefined}
            org={organization}
            onClose={() => {
              onDialog();
            }}
            onAdd={onAdd}
          />
        )}
        <ConfirmDialogPresence
          presentation={({ data, dialog }) =>
            questionPhone &&
            (!data.refusal ||
              (dialog.kind === "leave" &&
                data.refusalCode === "space.last_owner"))
              ? "sheet"
              : "dialog"
          }
          selection={
            (!personal || changingAgent) &&
            dialog &&
            "id" in dialog &&
            changingPerson &&
            removal &&
            (permittedChange || Boolean(removal.refusal)) &&
            (!held ||
              dialog.kind === "leave" ||
              (Boolean(spaceHeld) && !offline && dialog.kind === "remove"))
              ? {
                  dialog,
                  person: changingPerson,
                  data:
                    held &&
                    !(
                      Boolean(spaceHeld) &&
                      !offline &&
                      dialog.kind === "remove"
                    )
                      ? { ...removal, refusal: held }
                      : removal,
                  confirm: onChange,
                }
              : undefined
          }
        >
          {({ dialog, person, data, confirm }, presence) =>
            dialog.kind === "leave" &&
            data.refusalCode === "space.last_owner" ? (
              <ConfirmDialog
                {...presence}
                role="dialog"
                layout="impact"
                presentation={questionPhone ? "sheet" : "dialog"}
                title={t("web.spaceManage.leave.ownerFirst", {
                  space: `\u2068${space.replaceAll(" ", "\u00a0")}\u2069`,
                })}
                description={t("web.spaceManage.leave.ownerFirstDetail")}
                cancelLabel={t("web.spaceManage.leave.close")}
                confirmLabel={t("web.spaceManage.leave.chooseOwner")}
                onConfirm={() => {
                  ownerChoice.current = true;
                  onAddress({
                    ...address,
                    show: "people",
                    record: undefined,
                    page: 0,
                    query: "",
                    filters: {},
                  });
                  onDialog();
                }}
                onOpenChange={(open) => {
                  if (!open) onDialog();
                }}
                finalFocus={() => {
                  if (!ownerChoice.current) return null;
                  ownerChoice.current = false;
                  return (
                    Array.from(
                      section.current?.querySelectorAll<HTMLElement>(
                        "[data-member]",
                      ) ?? [],
                    ).find((row) => row.dataset.member !== readerId) ??
                    section.current
                  );
                }}
              />
            ) : (
              <RemoveSomeoneView
                key={`${dialog.kind}:${dialog.id}`}
                phone={phone}
                space={space}
                change={dialog}
                person={person}
                readerId={readerId}
                data={data}
                presence={presence}
                confirmPending={confirmPending}
                confirmError={confirmError}
                previewPending={previewPending}
                previewError={previewError}
                previewReset={previewReset}
                onClose={() => {
                  onDialog();
                }}
                onConfirm={(recipients) => {
                  confirm(dialog, recipients);
                }}
                onRefreshPreview={onRefreshPreview}
                onRetryPreview={onRetryPreview}
                onRestorePreview={onRestorePreview}
              />
            )
          }
        </ConfirmDialogPresence>
      </div>
    </section>
  );
}
