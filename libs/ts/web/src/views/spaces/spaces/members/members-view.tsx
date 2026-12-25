"use client";

import { foldLetters, useFormats } from "@lorebay/ui/format";
import { ConfirmDialogPresence } from "../../../../shell/confirm-dialog-presence";

import { ManualCopy } from "@lorebay/ui/manual-copy";
import { Button } from "@lorebay/ui/button";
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
import { AddPeople, type AddPeopleFill } from "./add-people";
import {
  agentAsMember,
  roles,
  roleDescriptions,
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
  workspaceDock?: boolean;
  rows: readonly RosterPerson[];
  address: MembersAddress;
  dialog?: MemberDialog;
  removal?: RemovalData;
  add?: Pick<
    ComponentProps<typeof AddPeople>,
    | "candidates"
    | "availableRoles"
    | "defaultRole"
    | "initialId"
    | "initialName"
    | "searchLabel"
  >;
  leaveId?: string;
  joinPrompt?: string;
  receipt?: ReactNode;
  refusal?: string;
  confirmPending?: boolean;
  confirmError?: string;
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
  onDecideJoin: (id: string, approve: boolean) => void;
  onAnswer: (id: string, ...decision: Parameters<Decide>) => ReturnType<Decide>;
  onCopyPrompt?: (text: string) => void;
  onRetry: () => void;
}

const roleActions = [
  ["Read everything in the space", "Owner, Admin, Contributor and Viewer"],
  ["Bring their own agents in", "Everyone. A Viewer’s agents join as Viewers."],
  ["Write, set goals, steer work and answer", "Owner, Admin and Contributor"],
  [
    "Decide other parties’ proposals and results",
    "Owner, Admin and Contributor. Only an Owner or Admin decides Rule changes.",
  ],
  ["Change Knowledge directly", "Owner and Admin"],
  ["Add people", "Owner and Admin. Contributor where access settings allow."],
  [
    "Set Space roles",
    "Owner sets any role. Admin sets Admin, Contributor and Viewer.",
  ],
  ["Remove people", "Owner removes anyone else. Admin can’t remove an Owner."],
  ["Change space settings", "Owner and Admin"],
  ["Archive, restore or delete the space, or remove content", "Owner"],
] as const;

const sortOptions = [
  { value: "role", label: "By role" },
  { value: "name", label: "Name A–Z" },
];
const count = (value: number, singular: string, plural = singular + "s") =>
  `${String(value)} ${value === 1 ? singular : plural}`;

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
        <SelectTrigger variant="row" aria-label={`Role for ${name}`}>
          <SelectValue>{role}</SelectValue>
        </SelectTrigger>
      </span>
      <SelectContent
        align="end"
        collisionPadding={16}
        sheetTitle={`Role for ${name}`}
      >
        <SelectList>
          {choices.map(({ role, disabled }) => (
            <SelectItem
              key={role}
              value={role}
              description={roleDescriptions[role]}
              disabled={disabled}
            >
              {role}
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
  return (
    <Button
      size={phone ? "page-action" : "lg"}
      leadingIcon={Plus}
      variant="primary"
      onClick={onAdd}
    >
      Add people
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
        backLabel="Back to Spaces"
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
        <Header title="Members" />
        <PageListState
          title="Couldn’t load members"
          line="Try again in a moment."
          action={{ label: "Try again", onClick: props.onRetry }}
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
  answer,
  personal,
  onAddress,
  onDialog,
  onRole,
  onAdd,
  onChange,
  onDecideJoin,
  onAnswer,
  onCopyPrompt,
  onRetry,
}: MembersViewProps) {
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
  const held = offline ? "You’re offline." : unavailableReason;
  const waitingRestriction = offline ? held : (recordUnavailableReason ?? held);
  const canRemove = Boolean(
    !offline && navigation.permissions?.has("write_content"),
  );
  const canWrite = Boolean(
    !held && navigation.permissions?.has("write_content"),
  );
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
    return total ? [count(total, role)] : [];
  });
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
  const hasRawQuery = Boolean(address.query.trim());
  const query = foldLetters(address.query).trim();
  const isMatch = (name: string) =>
    !hasRawQuery || (Boolean(query) && foldLetters(name).includes(query));
  const pageSize = 20;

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
  const field = (id: string, label: string, values: readonly string[]) => ({
    id,
    label,
    options: values.map((value) => ({
      value,
      count: matching({ [id]: [value] }).length,
    })),
  });
  const filterFields = [
    field("role", "Role", roles),
    field("audience", "Show", ["People", "Agents"]),
    ...(personal ? [] : [field("access", "Membership", ["Current", "Former"])]),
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
      label: "Role",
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
          record.role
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
          const title = plainTitle
            ? task.title.replace(/^Owns /u, "")
            : task.title;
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
          label: "Joined",
          value: keepTogether(selectedPerson.joined),
          detail: selectedPerson.throughReach
            ? "Joined through reach"
            : undefined,
        },
        ...(selectedPerson.left
          ? [{ label: "Left", value: keepTogether(selectedPerson.left) }]
          : []),
        ...(selectedPerson.tasks !== undefined
          ? [
              {
                label: ownedGoals.length ? "Owns" : "Work",
                value: personWork.length
                  ? workLinks(personWork, Boolean(ownedGoals.length))
                  : "No current work",
              },
            ]
          : []),
        ...(selectedPerson.passedRequests?.length
          ? [
              {
                label: "Requests passed to",
                value: workLinks(selectedPerson.passedRequests),
              },
            ]
          : []),
        ...(selectedPerson.agents.length
          ? [
              {
                label: "Agents",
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
            label: "Agent of",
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
                  label: "Working on",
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
            ? [{ label: "Joined", value: keepTogether(selectedAgent.joined) }]
            : []),
          ...(selectedAgent.left
            ? [{ label: "Left", value: keepTogether(selectedAgent.left) }]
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
            label="Membership actions"
          />
        }
      />
      <MenuContent aria-label="Membership actions">
        {!personal && (
          <MenuItem
            onSelect={() => {
              onDialog({ kind: "roles" });
            }}
          >
            What roles can do
          </MenuItem>
        )}
        {prompt && (
          <MenuItem
            onSelect={() => {
              copyPrompt(prompt);
            }}
          >
            Copy the join prompt
          </MenuItem>
        )}
        {!personal && leaveId && (
          <MenuItem
            disabled={!!held}
            onSelect={() => {
              onDialog({ kind: "leave", id: leaveId });
            }}
          >
            Leave {space}…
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
      Just you here.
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
                        {person.left ? "Former" : person.role}
                        {person.capReason && !person.left && (
                          <span>
                            {" · "}
                            {person.role === "Viewer"
                              ? `read-only in ${organization}`
                              : person.capReason}
                          </span>
                        )}
                        {person.throughReach && (
                          <span> · Joined through reach</span>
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
                              <Dot word={agent.status} tone={agent.tone} />
                            )}
                            <span className={css.roleDetail}>
                              {agent.status !== "Reads only" && (
                                <span className={css.agentSeparator}> · </span>
                              )}
                              {agent.role}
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
                    aria-label={`Agents for ${person.name}`}
                  >
                    <span>
                      {offset + 1}–{offset + shown.length} of {agents.length}{" "}
                      agents
                    </span>
                    {offset > 0 && (
                      <Button
                        variant="ghost"
                        size={size}
                        onClick={() => {
                          changeAgents(offset - pageSize);
                        }}
                      >
                        Previous agents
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
                        Next agents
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
          title="No members yet"
          line="People added to this space appear here."
          action={
            !personal && add && canWrite
              ? {
                  label: "Add people",
                  onClick: () => {
                    onDialog({ kind: "add" });
                  },
                }
              : undefined
          }
        />
      ) : (
        <NoListMatches
          message="No match"
          onClear={() => {
            onAddress({ ...address, query: "", filters: {}, page: 0 });
            section.current?.querySelector("input")?.focus();
          }}
        />
      )}
      {filtered.length > pageSize && (
        <nav className={css.rosterFoot} aria-label="Members pages">
          <Button
            size={size}
            disabled={page === 0}
            onClick={() => {
              onAddress({ ...address, page: page - 1 });
            }}
          >
            Previous
          </Button>
          <Button
            size={size}
            disabled={(page + 1) * pageSize >= filtered.length}
            onClick={() => {
              onAddress({ ...address, page: page + 1 });
            }}
          >
            Next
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
        title="Members"
        detailFullWidth={phone}
        detail={
          <span className={css.headerFacts}>
            <span>
              {keepTogether(
                count(current.length, "person", "people") +
                  " · " +
                  count(currentAgents.length, "agent"),
              )}
            </span>
            {!personal && visibility && <span>{visibility}</span>}
            <span>{roleCounts.map(keepTogether).join(", ")}</span>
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
          label="Join prompt to copy by hand"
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
          label="Search members"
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
                        label={`Actions for ${selectedPerson.name}`}
                      />
                    }
                  />
                  <MenuContent
                    aria-label={`Actions for ${selectedPerson.name}`}
                  >
                    <MenuItem
                      onSelect={() => {
                        onDialog({ kind: "remove", id: selectedPerson.id });
                      }}
                    >
                      Remove from {space}…
                    </MenuItem>
                  </MenuContent>
                </Menu>
              )
            }
          >
            <div className={css.recordContent} data-phone={phone || undefined}>
              {selectedAgent && !waiting && !join && (
                <Dot word={selectedAgent.status} tone={selectedAgent.tone} />
              )}
              {selectedAgent && join && (
                <WaitingCard
                  action={{
                    id: join.id,
                    heading: "Waiting on you",
                    lead: (
                      <Agent
                        {...selectedAgent}
                        label
                        suffix="is waiting for an OK"
                      />
                    ),
                    title: join.title,
                    short: join.title,
                    openLabel: "Review",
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
                            Approve
                          </Button>
                          <Button
                            size={size}
                            onClick={() => {
                              onDecideJoin(join.id, false);
                            }}
                          >
                            Decline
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
                            ? `Waiting on ${selectedAgent.waitingFor}`
                            : "Waiting on you",
                          lead: (
                            <Agent
                              {...selectedAgent}
                              label
                              suffix={
                                showAgeInByline
                                  ? `asks · ${keepTogether(`${waiting.age} ago`)}`
                                  : "asks"
                              }
                            />
                          ),
                          title: keepTogether(waiting.question),
                          short: "Answer the question",
                          openLabel: "Answer",
                          detail: !showAgeInByline && (
                            <>
                              {keepTogether(`Asked ${waiting.age} ago`)}
                              {waitingRestriction && (
                                <p>{waitingRestriction}</p>
                              )}
                            </>
                          ),
                          actions: currentAnswer?.held ? (
                            <div className={css.heldAnswer}>
                              <p role="status">
                                Answer held · {currentAnswer.held}
                              </p>
                              {mayAnswer && currentAnswer.undo && (
                                <Button
                                  variant="ghost"
                                  size={size}
                                  onClick={currentAnswer.undo}
                                >
                                  Undo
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
                                ? "Continue to approval"
                                : "Open request"}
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
          title="What roles can do"
          phone={phone}
          scrollBody
          onClose={() => {
            onDialog();
          }}
        >
          <table className={css.roleTable}>
            <thead>
              <tr>
                <th scope="col">May</th>
                <th scope="col">Space roles</th>
              </tr>
            </thead>
            <tbody>
              {roleActions.map(([action, allowed]) => (
                <tr key={action}>
                  <th scope="row">{action}</th>
                  <td>{allowed}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </Modal>
      )}
      {!personal && dialog?.kind === "add" && add && canWrite && (
        <AddPeople
          key={viewStateKey(add.initialId, add.initialName)}
          {...add}
          current={current}
          phone={phone}
          space={space}
          spaceId={spaceId}
          addPeopleOutside={addPeopleOutside}
          org={organization}
          onClose={() => {
            onDialog();
          }}
          onAdd={onAdd}
        />
      )}
      <ConfirmDialogPresence
        presentation={({ data }) =>
          phone && !data.refusal ? "full" : "dialog"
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
            onClose={() => {
              onDialog();
            }}
            onConfirm={(recipients) => {
              confirm(dialog, recipients);
            }}
          />
        )}
      </ConfirmDialogPresence>
    </section>
  );
}
