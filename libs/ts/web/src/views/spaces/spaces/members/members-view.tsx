"use client";

import { useTranslations } from "#translator";
import { matchesFoldedText, useFormats } from "@lorebay/ui/format";
import type { Translate } from "@lorebay/ui/messages";
import { ConfirmDialogPresence } from "../../../../shell/confirm-dialog-presence";
import { useWebSettings } from "../../../../shell/web-settings";

import { ManualCopy } from "@lorebay/ui/manual-copy";
import { Button } from "@lorebay/ui/button";
import { usePhonePreference } from "@lorebay/ui/popover";
import { FactList, type Fact } from "@lorebay/ui/fact-list";
import type { FilterSelections } from "@lorebay/ui/filter-bar";
import { IconButton } from "@lorebay/ui/icon-button";
import { Link } from "@lorebay/ui/link";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@lorebay/ui/menu";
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
  Row,
  RowGroup,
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
import { Ellipsis, Plus } from "lucide-react";
import {
  useContext,
  useLayoutEffect,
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
  type RoleChoice,
  type RosterAgent,
  type RosterPerson,
  type SpaceRole,
} from "./members-model";
import { isReleased } from "../../../../capabilities";
import { routePath, type RouteId } from "../../../../routes";
import { FrameWebBase } from "../../../../shell/app-frame";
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
  sort: string;
  page: number;
  agentOffsets?: Readonly<Record<string, number>>;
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
  visibility?: "Open" | "Private";
  personal?: { holderId: string };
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

const roleCountKeys = {
  Owner: "web.spaceManage.members.ownerCount",
  Admin: "web.spaceManage.members.adminCount",
  Contributor: "web.spaceManage.members.contributorCount",
  Viewer: "web.spaceManage.members.viewerCount",
} as const satisfies Record<SpaceRole, string>;

const statusKeys: Readonly<
  Record<
    string,
    | "web.spaceManage.members.statusActive"
    | "web.spaceManage.members.statusFormer"
    | "web.spaceManage.members.statusReadsOnly"
    | "web.spaceManage.members.statusWaitingForOk"
  >
> = {
  Active: "web.spaceManage.members.statusActive",
  Former: "web.spaceManage.members.statusFormer",
  "Reads only": "web.spaceManage.members.statusReadsOnly",
  "Waiting for an OK": "web.spaceManage.members.statusWaitingForOk",
};

function agentStatusLabel(t: Translate, status: string) {
  const key = Object.hasOwn(statusKeys, status)
    ? statusKeys[status]
    : undefined;
  return key ? t(key) : status;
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

function MembersAddButton({
  phone,
  onAdd,
}: {
  phone: boolean;
  onAdd: () => void;
}) {
  const t = useTranslations();
  return (
    <Button
      size={phone ? "page-action" : "lg"}
      leadingIcon={Plus}
      variant="primary"
      onClick={onAdd}
    >
      {t("web.spaceManage.members.addPeople")}
    </Button>
  );
}

export function MembersAddDock({ onAdd }: { onAdd: () => void }) {
  return (
    <div className={css.workspaceDock}>
      <Dock>
        <MembersAddButton phone onAdd={onAdd} />
      </Dock>
    </div>
  );
}

export function MembersView(props: MembersViewProps) {
  const t = useTranslations();
  const inheritedBase = useContext(FrameWebBase);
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
        <SpacePageLoading page="members" release={1} phone={phone} />
      </section>
    );
  if (state === "error")
    return (
      <section className={css.page} data-space-phone={phone || undefined}>
        <Header title={t("web.spaceManage.members.title")} />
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
  visibility,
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
  address,
  dialog,
  removal,
  add,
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
  const questionPhone = usePhonePreference() === true;
  const origin = useRef<HTMLElement>(null);
  const section = useRef<HTMLElement>(null);
  const prompt = phone && joinPrompt ? joinPrompt : undefined;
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
  const addKey = viewStateKey(add?.initialId, add?.initialName);
  const [addDraft, setAddDraft] = useState<{ key: string; name: string }>();
  if (addDraft && dialog?.kind !== "add") setAddDraft(undefined);
  const keptAdd = !canAdd && Boolean(addDraft?.name);
  const size = phone ? "touch" : "lg";
  const rows = personal
    ? suppliedRows
        .filter(({ id, left }) => id === personal.holderId && !left)
        .map((person) => ({
          ...person,
          agents: person.agents.filter(({ join }) => !join),
        }))
    : suppliedRows;
  const { access, ...personalFilters } = address.filters;
  const filters = personal && access ? personalFilters : address.filters;
  const current = rows.filter(({ left }) => !left);
  const currentAgents = current.flatMap(({ agents }) =>
    agents.filter(({ join, left }) => !join && !left),
  );
  const roleCounts = roles.flatMap((role) => {
    const total = current.filter((person) => person.role === role).length;
    return total ? [t(roleCountKeys[role], { count: total })] : [];
  });
  const sortOptions = [
    { value: "role", label: t("web.spaceManage.members.sortByRole") },
    { value: "name", label: t("web.spaceManage.members.sortByName") },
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
  const format = useFormats();
  const isMatch = (name: string) => matchesFoldedText(name, address.query);
  const pageSize = useWebSettings().lists.rows;

  function matching(values: FilterSelections) {
    const former = !personal && values.access?.at(-1) === "Former";
    const audience = values.audience?.at(-1) ?? "All";
    const selectedRoles = values.role ?? [];
    const matchesRole = (role: SpaceRole) =>
      !selectedRoles.length || selectedRoles.includes(role);
    return rows.flatMap((person) => {
      const personFormer = Boolean(person.left);
      if (!former && personFormer) return [];
      const groupAgents = former
        ? personFormer
          ? person.agents
          : (person.formerAgents ?? [])
        : person.agents;
      if (former && !personFormer && !groupAgents.length) return [];
      const includePerson =
        (!former || personFormer) &&
        audience !== "Agents" &&
        matchesRole(person.role) &&
        isMatch(person.name);
      const agents =
        audience !== "People"
          ? groupAgents.filter(
              (agent) =>
                matchesRole(agent.role) &&
                (isMatch(agent.name) || isMatch(person.name)),
            )
          : [];
      if (former && !personFormer && !agents.length) return [];
      return includePerson || agents.length
        ? [
            {
              person,
              includePerson: includePerson || audience === "All",
              agents,
            },
          ]
        : [];
    });
  }
  const filtered = matching(filters).sort(
    ({ person: a }, { person: b }) =>
      (address.sort === "role"
        ? roles.indexOf(a.role) - roles.indexOf(b.role)
        : 0) || format.compare(a.name, b.name),
  );
  const page = Math.min(
    Math.max(0, address.page),
    Math.max(0, Math.ceil(filtered.length / pageSize) - 1),
  );
  const field = (
    id: string,
    label: string,
    values: readonly { value: string; label: string }[],
  ) => ({
    id,
    label,
    options: values.map(({ value, label: optionLabel }) => ({
      value,
      label: optionLabel,
      count: matching({ [id]: [value] }).length,
    })),
  });
  const filterFields = [
    field(
      "role",
      t("web.spaceManage.members.filterRole"),
      roles.map((role) => ({
        value: role,
        label: spaceRoleName(t, role.toLowerCase()),
      })),
    ),
    field("audience", t("web.spaceManage.members.filterShow"), [
      { value: "People", label: t("web.spaceManage.members.filterPeople") },
      { value: "Agents", label: t("web.spaceManage.members.filterAgents") },
    ]),
    ...(personal
      ? []
      : [
          field("access", t("web.spaceManage.members.filterMembership"), [
            {
              value: "Current",
              label: t("web.spaceManage.members.filterCurrent"),
            },
            {
              value: "Former",
              label: t("web.spaceManage.members.filterFormer"),
            },
          ]),
        ]),
  ];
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
                  label: t("web.spaceManage.members.workingOn"),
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

  const menu = (!personal || prompt) && (
    <Menu presentation={phone ? "sheet" : "popover"}>
      <MenuTrigger
        render={
          <IconButton
            className={css.more}
            icon={Ellipsis}
            label={t("web.spaceManage.members.membershipActions")}
          />
        }
      />
      <MenuContent aria-label={t("web.spaceManage.members.membershipActions")}>
        {!personal && (
          <MenuItem
            onSelect={() => {
              onDialog({ kind: "roles" });
            }}
          >
            {t("web.spaceManage.members.whatRolesCanDo")}
          </MenuItem>
        )}
        {prompt && (
          <MenuItem
            onSelect={() => {
              copyPrompt(prompt);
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
  const addButton = !personal && add && (phone || !dialog) && canWrite && (
    <MembersAddButton
      phone={phone}
      onAdd={() => {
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
  const rowSet = filtered.slice(page * pageSize, (page + 1) * pageSize);
  const refusalNotice = refusal && (
    <Notice role="alert" tone="warning" className={css.notice}>
      {refusal}
    </Notice>
  );
  // The phone's record sheet covers the page, so the sheet says it.
  const refusalInRecord = phone && Boolean(selectedPerson || selectedAgent);
  const list = (
    <div className={css.roster}>
      {rowSet.length ? (
        <RowGroup>
          {rowSet.map(({ person, includePerson, agents }) => {
            const offset = Math.min(
              address.agentOffsets?.[person.id] ?? 0,
              Math.max(
                0,
                Math.floor((agents.length - 1) / pageSize) * pageSize,
              ),
            );
            const shown = agents.slice(offset, offset + pageSize);
            const next = offset + pageSize < agents.length;
            function changeAgents(nextOffset: number) {
              onAddress({
                ...address,
                agentOffsets: {
                  ...address.agentOffsets,
                  [person.id]: nextOffset,
                },
              });
            }
            return (
              <div
                className={css.personGroup}
                key={person.left ? `${person.id}:${person.left}` : person.id}
              >
                {includePerson && (
                  <Row
                    title={person.name}
                    data-member={person.username}
                    leading={<Face name={person.name} />}
                    reason={person.workSummary}
                    role={
                      <span className={css.staticStatus}>
                        {person.left
                          ? t("web.spaceManage.members.former")
                          : spaceRoleName(t, person.role.toLowerCase())}
                        {person.capReason && !person.left && (
                          <span>
                            {" · "}
                            {person.role === "Viewer"
                              ? t.rich(
                                  "web.spaceManage.members.readOnlyInOrg",
                                  {
                                    org: organization,
                                    bdi: (chunks) => <bdi>{chunks}</bdi>,
                                  },
                                )
                              : person.capReason}
                          </span>
                        )}
                        {person.throughReach && (
                          <span>
                            {" · "}
                            {t("web.spaceManage.members.joinedThroughReach")}
                          </span>
                        )}
                      </span>
                    }
                    selected={person.id === address.record}
                    keepEnd={!phone}
                    onOpen={() => {
                      open(person.id);
                    }}
                    wrapReason
                  />
                )}
                {!!shown.length && (
                  <div className={css.agentRows}>
                    {shown.map((agent) => (
                      <Row
                        key={
                          agent.left ? `${agent.id}:${agent.left}` : agent.id
                        }
                        title={agent.name}
                        reason={agent.reason}
                        role={
                          <span className={css.agentStatus}>
                            {agent.status !== "Reads only" && (
                              <Dot
                                word={agentStatusLabel(t, agent.status)}
                                tone={agent.tone}
                              />
                            )}
                            <span className={css.roleDetail}>
                              {agent.status !== "Reads only" && (
                                <span className={css.agentSeparator}> · </span>
                              )}
                              {spaceRoleName(t, agent.role.toLowerCase())}
                            </span>
                          </span>
                        }
                        leading={<Agent {...agent} />}
                        selected={agent.id === address.record}
                        keepEnd={!phone}
                        onOpen={() => {
                          const ok = allowedRouteHref(
                            webBase,
                            navigation,
                            agent.okHref,
                            "inbox",
                          );
                          if (!ok) open(agent.id);
                          else if (navigation.onNavigate)
                            navigation.onNavigate(ok);
                          else window.location.assign(ok);
                        }}
                        wrapReason
                      />
                    ))}
                  </div>
                )}
                {(offset > 0 || next) && (
                  <div
                    className={css.agentPager}
                    role="group"
                    aria-label={t("web.spaceManage.members.agentsFor", {
                      name: `\u2068${person.name}\u2069`,
                    })}
                  >
                    <span>
                      {t("web.spaceManage.members.agentRange", {
                        start: format.number(offset + 1),
                        end: format.number(offset + shown.length),
                        total: agents.length,
                      })}
                    </span>
                    {offset > 0 && (
                      <Button
                        variant="ghost"
                        size={size}
                        onClick={() => {
                          changeAgents(offset - pageSize);
                        }}
                      >
                        {t("web.spaceManage.members.previousAgents")}
                      </Button>
                    )}
                    {next && (
                      <Button
                        variant="ghost"
                        size={size}
                        onClick={() => {
                          changeAgents(offset + pageSize);
                        }}
                      >
                        {t("web.spaceManage.members.nextAgents")}
                      </Button>
                    )}
                  </div>
                )}
              </div>
            );
          })}
        </RowGroup>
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
      )}
      {filtered.length > pageSize && (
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
            disabled={(page + 1) * pageSize >= filtered.length}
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
      data-section-search=""
      className={css.page}
      data-space-phone={phone || undefined}
    >
      {unavailableReason && !offline && (
        <p className={css.readOnlyLine} role="status">
          {unavailableReason}
        </p>
      )}
      <Header
        title={t("web.spaceManage.members.title")}
        detailFullWidth={phone}
        detail={
          <span className={css.headerFacts}>
            <span>
              {keepTogether(
                t("web.spaceManage.members.personCount", {
                  count: current.length,
                }) +
                  " · " +
                  t("web.spaceManage.members.agentCount", {
                    count: currentAgents.length,
                  }),
              )}
            </span>
            {!personal && visibility && (
              <span>
                {visibility === "Private"
                  ? t("web.spaceManage.members.visibilityPrivate")
                  : t("web.spaceManage.members.visibilityOpen")}
              </span>
            )}
            <span>{format.list(roleCounts.map(keepTogether), "comma")}</span>
          </span>
        }
        actions={
          <>
            {!phone && (personalLine ?? addButton)}
            {menu}
          </>
        }
      />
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
      {rows.length > 0 && (
        <ListToolbar
          phone={phone}
          label={t("web.spaceManage.members.searchMembers")}
          query={address.query}
          onQueryChange={(query) => {
            onAddress({ ...address, query, page: 0 });
          }}
          fields={filterFields}
          filters={filters}
          onApply={({ filters, sort }) => {
            onAddress({
              ...address,
              page: 0,
              filters,
              sort: sort ?? address.sort,
            });
          }}
          onFiltersChange={(filters) => {
            onAddress({ ...address, filters, page: 0 });
          }}
          sort={address.sort}
          onSortChange={(sort) => {
            onAddress({ ...address, sort, page: 0 });
          }}
          sortOptions={sortOptions}
          getResultCount={(values) => matching(values).length}
        />
      )}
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
                selectedAgent && <Agent {...selectedAgent} label />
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
            <div className={css.recordContent} data-phone={phone || undefined}>
              {selectedAgent && !waiting && !join && (
                <Dot
                  word={agentStatusLabel(t, selectedAgent.status)}
                  tone={selectedAgent.tone}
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
                        suffix={t("web.spaceManage.members.waitingForOkSuffix")}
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
                          short: t("web.spaceManage.members.answerQuestion"),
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
      {phone &&
        !workspaceDock &&
        !!rows.length &&
        !selectedPerson &&
        !selectedAgent &&
        addButton && <Dock>{addButton}</Dock>}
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
                <th scope="col">{t("web.spaceManage.members.roleTableMay")}</th>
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
          current={current}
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
        presentation={({ data }) =>
          questionPhone && !data.refusal ? "sheet" : "dialog"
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
                  !(Boolean(spaceHeld) && !offline && dialog.kind === "remove")
                    ? { ...removal, refusal: held }
                    : removal,
                confirm: onChange,
              }
            : undefined
        }
      >
        {({ dialog, person, data, confirm }, presence) => (
          <RemoveSomeoneView
            key={`${dialog.kind}:${dialog.id}`}
            phone={phone}
            space={space}
            change={dialog}
            person={person}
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
        )}
      </ConfirmDialogPresence>
    </section>
  );
}
