"use client";
import { matchesFoldedText } from "@lorebay/ui/format";
import { storyFrameNamespaceSettings } from "./story-frame";

import {
  intersectSampleRouteScope,
  SampleRouteScope,
} from "./sample-destination";
import { sampleCounts } from "./frame";
import { sampleBases } from "./ways-in";
import { matchRoute, routePath } from "../routes";
import { routeIsVisible } from "../shell/route-navigation";

import {
  useProvidedStorySession,
  useSpaceStoryReader,
} from "./space-story-route";
import { withStoryPins } from "./story-pin-controls";
import { tasksWithFileReviews } from "./space-files-data";

import { crewJoinPrompt } from "./crew-join-prompt";
import { stepUpRecords } from "./people-step-up";
import { requiredFixture } from "./required-fixture";

import {
  MembersAddDock,
  MembersView,
  type MembersAddress,
  type MembersViewProps,
} from "../views/spaces/spaces/members/members-view";
import type { RemovalData } from "../views/spaces/spaces/remove-someone/remove-someone-view";
import {
  roles,
  type MemberChange,
  type MemberDialog,
  type RosterAgent,
  type RosterPerson,
  type SpaceRole,
  type WaitingMemberItem,
} from "../views/spaces/spaces/members/members-model";
import type { Task } from "../views/spaces/tasks/tasks-list/tasks-list-model";
import type { GoalListGoal } from "../views/spaces/goals/goals-list/goals-list-model";
import type { AnswerRecord } from "../views/spaces/tasks/task-page/use-task";
import type { Request } from "../views/spaces/requests/request";
import { coreRoleList } from "../core-roles";
import type { HostRole, RoleChangeEffect } from "../host";
import { englishTranslator } from "./translator";
import { AddressStateView } from "../shell/not-found/address-state-view";
import { SettingsFrame } from "../shell/settings-frame";
import type { NavEntry } from "../slots";
import { MembersView as OrgRosterView } from "../views/people/members/members-view";
import {
  PersonRecordView,
  type PersonRecordViewProps,
} from "../views/people/members/person-record-view";
import {
  fullDeparture,
  manyAgents,
  manyEffects,
  sampleOperation,
} from "./org-members-states";
import {
  memberRole,
  roleImpact,
  type MemberRecord,
  type RemovalImpact,
  type MembersFilters,
  type MemberTarget,
} from "../views/people/members/model";
import {
  useMountedSettingsStoryFrame,
  useSettingsStoryNavigation,
} from "./settings";
import { Button } from "@lorebay/ui/button";
import { SpaceLedger, type DirectorySpace } from "@lorebay/ui/space-card";
import { AppFrame, FrameWebBase } from "../shell/app-frame";
import { mountedStoryFrame, SampleAppFrame } from "./frame-search";
import { member, person, roleCapExample, world } from "@lorebay/ui/story-data";
import { useContext, useEffect, useRef, useState, type ReactNode } from "react";
import { DirectoryStory } from "./directory-story";
import { adjustTaskWaiting, sharedFrame, spaceReaderFrame } from "./frame";
import {
  SpaceStoryLinks,
  submittedTaskHref,
  useRoutedSpaceFrame,
  useSpaceStoryNavigation,
  useSpaceStorySession,
} from "./space-story-route";
import {
  agentRoles,
  crewGoalRefs,
  effectiveAgentRole,
  memberRemoval,
  passLocalGoalRequests,
  personRoleChoices,
  reroutePartyReviews,
  retireAgentWork,
  taskRequestsWaitingOn,
} from "./space-members";
import {
  crewRuleSupportTask,
  listTaskFixtures,
  pendingTaskRequests,
  mayGiveTaskVerdict,
  taskRequestKey,
  taskReviewRequestId,
  taskWithRecordedVerdict,
  webTaskVerdict,
  withTaskResult,
  withTaskVerdict,
} from "./space-tasks";
import { AddressedTaskStory, type TaskReviewSession } from "./task-story";
import { GoalStory } from "./goal-story";
import {
  taskAfterMemberChange,
  taskAfterAnswers,
  taskAnswerControls,
  taskWaitingDelta,
  changeMemberAnswer,
  memberAnswerForTask,
  memberAnswerForRequest,
  goalAfterMemberChange,
  goalOwnershipCandidates,
  offerGoalOwnership,
  recordGoalMembershipEffects,
  initialMemberState,
  useMemberSession,
  type MemberSession,
  type MemberState,
  type SpaceAccess,
} from "./space-access";
import { addressedGoal } from "./space-goals";
import {
  crewRequestDelta,
  crewRequestRows,
  goalWithCrewPayment,
  passOpenCrewRequests,
  seniorCrewOwner,
  recordCrewPayment,
} from "./crew-request-session";
import { KnowledgeEntryStory } from "./knowledge-entry-story";
import { GoalTermsOwner } from "./goal-findings";
import {
  personalSpace,
  personalSpaceHolder,
  personalSpaceJoinPrompt,
  personalSpaceNamespace,
} from "./personal-space";
import {
  currentPersonalSpace,
  PersonalSpaceDestination,
  personalSpaceAddress,
} from "./personal-space-route";
import { restoredSpace } from "./story-session";
import { OverlayPresence } from "../shell/overlay-presence";
import { SpaceRecord } from "../views/spaces/spaces/org-spaces/space-record";
import { SpaceMovedBanner } from "../views/spaces/spaces/space-notice";
import { Notice } from "@lorebay/ui/notice";
import { SlotPlaceholder } from "@lorebay/ui/slot-placeholder";
import { settingsStoryFrame } from "./settings";
import {
  AddPeopleAction,
  useAddPeopleForm,
} from "../views/spaces/spaces/members/add-people-form";

const people = world.members.flatMap(({ id }) => {
  const who = person(id);
  return who ? [{ id, name: who.name, email: who.email }] : [];
});
const readOnlyPeople = people.map((candidate) =>
  candidate.id === "alex"
    ? {
        ...candidate,
        cap: { role: "Viewer" as const, setBy: "Organization policy" },
      }
    : candidate,
);
const addStates = ["add", "delegated-add", "add-read-only"];
export const foundMember = world.worstCase.long;
export const foundMemberNote = `${foundMember.name} is already in ${world.org.name}.`;

export function FoundMemberFill({
  readMember,
  role,
}: {
  readMember?: () => Promise<string>;
  role?: string;
}) {
  const { text, pick } = useAddPeopleForm();
  useEffect(() => {
    if (text !== foundMember.email) return;
    const result = readMember?.() ?? Promise.resolve(foundMember.id);
    void result.then((id) => {
      if (role === undefined) pick(id, foundMemberNote);
      else pick(id, foundMemberNote, role);
    });
  }, [text, pick, readMember, role]);
  return (
    <AddPeopleAction>
      <SlotPlaceholder name="addPeopleOutside" />
    </AddPeopleAction>
  );
}

function answerReceipt(answer: NonNullable<MemberState["answers"][string]>) {
  return `Answered by ${answer.actorName} ${answer.channel} · ${answer.words}`;
}

function initialDialog(state: string): MemberDialog | undefined {
  if (addStates.includes(state) || state === "add-found")
    return { kind: "add" };
  if (state === "last-owner" || state === "leave")
    return { kind: "leave", id: "elena" };
  if (state === "viewer") return { kind: "viewer", id: "miles" };
  if (state === "remove-empty") return { kind: "remove", id: "jordan" };
  if (
    state === "remove-work" ||
    state === "phone-remove" ||
    state === "remove-counts" ||
    state === "remove-no-answer"
  )
    return { kind: "remove", id: "miles" };
}
function initialState(state: string): MembersViewProps["state"] {
  if (state === "not-found") return "unknown";
  if (state === "no-access" || state === "loading") return state;
  if (state.startsWith("offline")) return "offline";
  return "ready";
}

function MembersScenario({
  state,

  phone = false,
  access,
  session: incomingSession,
  onReturn,
  taskReview,
  spaceId = state.startsWith("personal") ? personalSpace.id : "crew",
  spaceName,
  connectedAgentIds,
  onOpenTask,
  onCopyPrompt,
  restoredAddress,
  roomTasks,
  addPeopleOutside,
  personalSpaceLineEnd,
  moved = false,
}: {
  state: string;

  phone?: boolean;
  access?: SpaceAccess;
  session?: MemberSession;
  onReturn?: () => void;
  taskReview?: TaskReviewSession;
  spaceId?: string;
  spaceName?: string;
  connectedAgentIds?: readonly string[];
  onOpenTask?: (href: string, address: MembersAddress) => void;
  onCopyPrompt?: MembersViewProps["onCopyPrompt"];
  restoredAddress?: MembersAddress;
  roomTasks?: readonly Task[];
  addPeopleOutside?: MembersViewProps["addPeopleOutside"];
  personalSpaceLineEnd?: ReactNode;
  moved?: boolean;
}) {
  const personal = state.startsWith("personal");
  const personalSession = useSpaceStorySession();
  const [personalDestination, openPersonalDestination] =
    useSpaceStoryNavigation();
  const personalCurrent = currentPersonalSpace(
    personal ? personalSession : undefined,
  );
  const personalScope = personalCurrent.space;
  const personalGone = personal && personalCurrent.record.deleted;
  const space = personal
    ? personalScope
    : spaceName
      ? { id: spaceId, name: spaceName }
      : requiredFixture(
          world.spaces.find((item) => item.id === spaceId),
          spaceId,
        );
  const crewPath = personal
    ? personalScope.href
    : routePath("space", { namespace: world.org.slug, space: space.id });
  const namespace = personal ? personalSpaceHolder.id : world.org.slug;
  const spaceSlug = matchRoute(crewPath)?.params.space ?? space.id;
  const crew = spaceId === "crew";
  const recipientStory = state === "ownership-recipient";
  const storySession = useProvidedStorySession();
  const inheritedReader = useSpaceStoryReader();
  const webBase = useContext(FrameWebBase);
  const routedFrame = useRoutedSpaceFrame();
  const routeScope = intersectSampleRouteScope(
    useContext(SampleRouteScope),
    routedFrame ?? sharedFrame,
  );
  const currentReader = inheritedReader?.signedIn;
  const readerId =
    access?.id ??
    (recipientStory ? "priya" : state === "not-lead" ? "miles" : "elena");
  const readOnly =
    state === "read-only" ||
    access?.availability === "read-only" ||
    inheritedReader?.namespaceHeld === true ||
    inheritedReader?.writable === false;
  const ownSession = useMemberSession();
  const session =
    incomingSession ??
    (personal ? personalSession.personalMembers : ownSession);
  const [initialMembers] = useState(() => {
    const initial = initialMemberState(state, access, spaceId);
    return personal
      ? { ...initial, rows: [personalSession.personalHolder] }
      : initial;
  });
  const memberState = session.state ?? initialMembers;
  const { pendingGoals, passedRequests, crewRequests } = memberState;
  const savedPersonal = personal ? personalSession.personalSettings : undefined;
  const rows =
    connectedAgentIds || savedPersonal
      ? memberState.rows.map((row) => ({
          ...row,
          agents: row.agents.filter((agent) =>
            connectedAgentIds
              ? connectedAgentIds.includes(agent.id)
              : savedPersonal?.connected.includes(agent.name),
          ),
        }))
      : memberState.rows;
  const otherRequests = crew ? crewRequestRows(crewRequests) : [];
  const linkedFindings = session.findings;
  const [localAvailability, setAvailability] = useState(() =>
    initialState(state),
  );
  const availability =
    access?.availability === "offline" ? "offline" : localAvailability;
  const membersVisible = routeIsVisible(routeScope, "space_members");
  const failure =
    personalGone ||
    !membersVisible ||
    availability === "unknown" ||
    availability === "no-access";

  function updateMembers<K extends keyof MemberState>(
    key: K,
    apply: (value: MemberState[K]) => MemberState[K],
  ) {
    session.update((prior = initialMembers) => ({
      ...prior,
      [key]: apply(prior[key]),
    }));
  }

  const [address, setAddress] = useState<MembersAddress>(
    (): MembersAddress =>
      restoredAddress ?? {
        query: state === "no-match" ? "Unlisted person" : "",
        filters: {},
        show:
          state === "agents" ||
          state === "work-on" ||
          state === "no-agents" ||
          state === "agents-quiet" ||
          state === "agent-linked" ||
          state === "agent-plain"
            ? "agents"
            : "people",
        former: state === "former" ? true : undefined,
        sort: state === "display-changed" ? "role" : undefined,
        page: 0,
        record:
          state === "personal-details"
            ? personalSpaceHolder.agents[0]?.id
            : state === "details" || (!phone && state === "as-served")
              ? "miles"
              : state === "agent-linked" ||
                  state === "agent-plain" ||
                  state === "offline-harbor" ||
                  (!phone && ["lead", "offline", "read-only"].includes(state))
                ? "harbor"
                : undefined,
      },
  );
  const [dialog, setDialog] = useState(() =>
    access && state === "leave"
      ? { kind: "leave" as const, id: readerId }
      : initialDialog(state),
  );
  const [receipt, setReceipt] = useState<string>();
  const [archivedRecord, setArchivedRecord] = useState(false);
  const [directoryReceipt, setDirectoryReceipt] = useState<string>();
  const directoryOrigin = useRef<HTMLElement>(null);
  const [left, setLeft] = useState(false);
  const departureCommitted = useRef(false);
  const [location, setLocation] = useState<string | undefined>(() =>
    recipientStory
      ? crewPath + "/goals/G-4"
      : state === "personal-spaces"
        ? personalSpaceNamespace.href
        : undefined,
  );
  const [shortcuts, setShortcuts] = useState(true);
  const base = sharedFrame;
  const reader = member(readerId);
  const frameViewer = reader
    ? {
        name: reader.name,
        email: person(reader.id)?.email ?? base.viewer.email,
        initial: reader.initial,
      }
    : base.viewer;
  const readerRole =
    access?.organizationCeiling ??
    rows.find(({ id, left }) => id === readerId && !left)?.role ??
    "Viewer";
  const owner = readerRole === "Owner";
  const lead = owner || readerRole === "Admin";
  const available = !failure && !readOnly && availability === "ready";
  const writable = readerRole !== "Viewer" && available;
  const authority = { name: frameViewer.name, role: readerRole, writable };
  const savedGoals =
    linkedFindings.collection(spaceId)?.goals ??
    (crew ? memberState.goalRecords : undefined);
  function goalSourceAtHref(href: string) {
    const route = matchRoute(new URL(href, sampleBases.web).pathname);
    const localKey =
      route?.id === "goal" &&
      route.params.namespace === world.org.slug &&
      route.params.space === spaceId
        ? route.params.key
        : undefined;
    return (
      (localKey
        ? savedGoals?.find((goal) => goal.key === localKey)
        : undefined) ??
      addressedGoal(href, writable, frameViewer.name, undefined, readerId)
    );
  }
  const canAdd =
    !personal &&
    (lead || (readerRole === "Contributor" && state === "delegated-add"));
  const defaultRole = "Contributor";
  const addRoles: readonly SpaceRole[] = owner
    ? roles
    : lead
      ? ["Admin", "Contributor", "Viewer"]
      : agentRoles;
  const taskSource =
    roomTasks ??
    taskReview?.records ??
    listTaskFixtures("default", authority, spaceId);
  const originalTasks =
    crew && !roomTasks ? tasksWithFileReviews(taskSource) : taskSource;
  const membershipTasks =
    !crew || originalTasks.some(({ key }) => key === crewRuleSupportTask.key)
      ? originalTasks
      : [...originalTasks, crewRuleSupportTask];
  const results = taskReview?.results ?? memberState.results;
  const decidedTasks = originalTasks.map((task) =>
    taskWithRecordedVerdict(task, results, authority),
  );
  const questionRecords = decidedTasks.map((task) =>
    taskAfterMemberChange(task, memberState),
  );
  function effectiveTaskRecords(current: MemberState, records = originalTasks) {
    return records.map((task) =>
      taskAfterMemberChange(
        taskAfterAnswers(
          taskWithRecordedVerdict(
            task,
            taskReview?.results ?? current.results,
            authority,
          ),
          current,
        ),
        current,
      ),
    );
  }
  const taskRecords = effectiveTaskRecords(memberState).map((task) =>
    linkedFindings.taskWithGoalTitle(task, goalSourceAtHref),
  );

  function visibleAnswer(
    answer: ReturnType<typeof memberAnswerForRequest>,
    mayAnswer: boolean,
  ) {
    return answer?.due === undefined ||
      (mayAnswer && answer.actorId === readerId)
      ? answer
      : undefined;
  }

  function changeQuestionAnswer(
    taskKey: string,
    requestId: string,
    next: AnswerRecord | null,
  ) {
    const task = originalTasks.find(({ key }) => key === taskKey);
    if (task && writable)
      changeMemberAnswer(
        session,
        task,
        requestId,
        { id: readerId, role: readerRole, availability: "ready" },
        next,
        initialMembers,
      );
  }

  const memberFrame = personal
    ? {
        namespace: personalSpaceNamespace,
        spaces: personalCurrent.listed ? [personalScope] : [],
        counts: sampleCounts(0),
        searchGroups: [],
      }
    : (routedFrame ??
      adjustTaskWaiting(
        readerId === "elena"
          ? {
              spaces: base.spaces.map((item) =>
                item.id === space.id ? { ...item, lead } : item,
              ),
              counts: base.counts,
            }
          : spaceReaderFrame(base, {
              space: space.id,
              lead,
              waiting: originalTasks.filter(
                ({ waiter }) => waiter === frameViewer.name,
              ).length,
            }),
        space.id,
        taskWaitingDelta(originalTasks, taskRecords, frameViewer.name) +
          crewRequestDelta(readerId, crewRequests),
      ));
  const changing =
    dialog && "id" in dialog
      ? rows.find(({ id }) => id === dialog.id)
      : undefined;
  const countRemoval: RemovalData | undefined =
    changing && (state === "remove-counts" || state === "remove-no-answer")
      ? {
          agents: changing.agents.map((agent) => ({
            agent: {
              ...agent,
              status: "Active",
              tone: "good",
              reason: "",
              join: undefined,
              waiting: undefined,
              task: undefined,
            },
            goalsReleased: 1,
            tasksCanceled: 2,
            plannedTasksReturned: 1,
            requestsWithdrawn: 1,
          })),
          goals: world.goals
            .filter((goal) => goal.space === "crew")
            .slice(0, 2)
            .map((goal) => ({
              id: goal.key,
              label: goal.name,
              defaultId: "elena",
              defaultName: person("elena")?.name,
            })),
          requests: {
            id: "requests",
            label: "3 open requests",
            count: 3,
            defaultId: "elena",
            defaultName: person("elena")?.name,
          },
        }
      : undefined;
  const removal =
    (state === "last-owner"
      ? {
          agents: [],
          goals: [],
          refusal: englishTranslator("web.spaceManage.leave.ownerFirstDetail"),
          refusalCode: "space.last_owner",
        }
      : undefined) ??
    countRemoval ??
    (changing && dialog && "id" in dialog
      ? memberRemoval(
          changing,
          rows,
          dialog.kind,
          readerId,
          effectiveTaskRecords(memberState, membershipTasks),
          (task, request) => {
            const answer = memberAnswerForTask(memberState, task, request);
            return Boolean(answer && answer.due === undefined);
          },
          otherRequests,
          pendingGoals,
          memberState.releasedPursuits,
          memberState,
        )
      : undefined);

  function changeRole(record: RosterPerson | RosterAgent, role: SpaceRole) {
    if (!writable || !lead) return;
    const person = rows.find(({ id }) => id === record.id);
    if (
      person &&
      !personRoleChoices(person, rows, readerRole).some(
        (choice) => choice.role === role && !choice.disabled,
      )
    )
      return;
    const sponsor = rows.find(
      ({ agents, left }) => !left && agents.some(({ id }) => id === record.id),
    );
    if (
      !person &&
      (!sponsor ||
        (role !== "Contributor" && role !== "Viewer") ||
        (sponsor.role === "Viewer" && role !== "Viewer"))
    )
      return;
    if (person && role === "Viewer" && person.role !== role) {
      setDialog({ kind: "viewer", id: record.id });
      return;
    }
    const at = Date.now();
    const changed = session.update((prior) => {
      const current = prior ?? initialMembers;
      const actor = current.rows.find(
        ({ id, left }) => id === readerId && !left,
      );
      const subject = current.rows.find(
        ({ id, left }) => id === record.id && !left,
      );
      if (!actor || (actor.role !== "Owner" && actor.role !== "Admin"))
        return prior;
      if (
        subject &&
        !personRoleChoices(subject, current.rows, actor.role).some(
          (choice) => choice.role === role && !choice.disabled,
        )
      )
        return prior;
      let updated = current;
      if (!subject) {
        const sponsor = current.rows.find(
          (row) => !row.left && row.agents.some(({ id }) => id === record.id),
        );
        if (
          !sponsor ||
          (role !== "Contributor" && role !== "Viewer") ||
          (sponsor.role === "Viewer" && role !== "Viewer")
        )
          return prior;
        const agent = sponsor.agents.find(({ id }) => id === record.id);
        if (
          agent &&
          role === "Viewer" &&
          effectiveAgentRole(sponsor, agent) !== "Viewer"
        ) {
          updated = retireAgentWork(
            current,
            sponsor,
            [agent],
            effectiveTaskRecords(current, membershipTasks),
            `${agent.name} became a Viewer in ${space.name}`,
            at,
          );
        }
      }
      const nextRows = current.rows.map((person) =>
        person.id === record.id
          ? { ...person, role }
          : {
              ...person,
              agents: person.agents.map((agent) =>
                agent.id === record.id ? { ...agent, role } : agent,
              ),
            },
      );
      const changedRoles = subject
        ? new Set(current.changedRoles).add(subject.id)
        : current.changedRoles;
      if (
        subject &&
        role === "Contributor" &&
        (subject.role === "Admin" || subject.role === "Owner")
      ) {
        const reason = `${subject.name} became a Contributor in ${space.name}`;
        return reroutePartyReviews(
          {
            ...updated,
            rows: nextRows,
            changedRoles,
            crewRequests: !crew
              ? updated.crewRequests
              : passOpenCrewRequests(
                  updated.crewRequests,
                  subject,
                  reason,
                  (request) =>
                    request.leadOnly
                      ? seniorCrewOwner(nextRows, subject.id)
                      : undefined,
                ),
          },
          subject,
          effectiveTaskRecords(current),
          reason,
        );
      }
      return { ...updated, rows: nextRows, changedRoles };
    });
    if (changed) setReceipt(`${record.name} is now ${role}.`);
  }

  function change(
    change: MemberChange,
    recipients: Readonly<Record<string, string>>,
  ) {
    const person = rows.find(({ id }) => id === change.id);
    if (
      !person ||
      !removal ||
      removal.refusal ||
      !available ||
      (change.kind === "leave"
        ? person.id !== readerId
        : !lead ||
          (!owner && person.role === "Owner") ||
          (change.kind === "remove" && person.id === readerId))
    )
      return;
    const receivingLead = requiredFixture(
      rows.find(({ id }) => id === readerId),
      frameViewer.name,
    );
    const defaultOwner =
      change.kind !== "remove"
        ? seniorCrewOwner(rows, person.id)
        : receivingLead;
    const reason =
      change.kind === "remove"
        ? `${person.name} was removed from ${space.name}`
        : change.kind === "leave"
          ? `${person.name} left ${space.name}`
          : `${person.name} became a Viewer in ${space.name}`;
    const departureReason =
      change.kind === "remove"
        ? `${person.name} was removed from ${space.name} by ${receivingLead.name}`
        : reason;
    const departedAt = Date.now();
    // The sheet sends only picks; the rest goes where it showed.
    const requestRecipient = recipients.requests ?? removal.requests?.defaultId;
    const goalTransfers = removal.goals.flatMap(({ id, defaultId }) => {
      if (!defaultOwner) return [];
      const alternate = rows.find(
        (row) =>
          row.id === (recipients[id] ?? defaultId) &&
          row.id !== defaultOwner.id &&
          row.id !== person.id &&
          row.role !== "Viewer" &&
          !row.left,
      );
      return [
        [id, { lead: defaultOwner.id, offeredTo: alternate?.id }],
      ] as const;
    });
    const changed = session.update((prior) => {
      const current = prior ?? initialMembers;
      const departing = current.rows.find(
        ({ id, left }) => id === person.id && !left,
      );
      const actor = current.rows.find(
        ({ id, left }) => id === readerId && !left,
      );
      if (
        !departing ||
        !actor ||
        (change.kind === "leave"
          ? departing.id !== actor.id
          : (actor.role !== "Owner" && actor.role !== "Admin") ||
            (actor.role !== "Owner" && departing.role === "Owner"))
      )
        return prior;
      const nextOwners = {
        ...Object.fromEntries(
          Object.entries(current.pendingGoals).map(([id, offer]) => [
            id,
            offer.offeredTo === departing.id ? { lead: offer.lead } : offer,
          ]),
        ),
        ...Object.fromEntries(goalTransfers),
      };
      const owner = seniorCrewOwner(current.rows, departing.id);
      if (departing.role === "Owner" && !owner) return prior;
      const canPick =
        change.kind !== "viewer" &&
        removal.requests?.recipients?.some(({ id }) => id === requestRecipient);
      const updated = retireAgentWork(
        current,
        departing,
        departing.agents,
        effectiveTaskRecords(current, membershipTasks),
        departureReason,
        departedAt,
      );
      const requiresLead =
        crew &&
        crewRequestRows(updated.crewRequests).some(
          ({ leadOnly, recipient, open }) =>
            leadOnly && open && recipient === departing.id,
        );
      const chosen = canPick
        ? current.rows.find(
            ({ id, role, left }) =>
              id === requestRecipient &&
              id !== departing.id &&
              !left &&
              role !== "Viewer" &&
              (!requiresLead || role === "Owner" || role === "Admin"),
          )
        : undefined;
      const fallback = change.kind === "remove" ? actor : owner;
      const recipient = chosen ?? fallback;
      const waiting = recipient
        ? taskRequestsWaitingOn(
            effectiveTaskRecords(updated, membershipTasks),
            departing.name,
            (task, request) => {
              const answer = memberAnswerForTask(updated, task, request);
              return Boolean(answer && answer.due === undefined);
            },
          )
        : [];
      const transfers = recipient
        ? waiting.map(
            ({ id, taskKey }) =>
              [
                id,
                { taskKey, id: recipient.id, name: recipient.name, reason },
              ] as const,
          )
        : [];
      const heldTransferKeys = new Set(
        waiting.map(({ answerKey }) => answerKey),
      );
      const crewRequests = !crew
        ? updated.crewRequests
        : passOpenCrewRequests(
            updated.crewRequests,
            departing,
            reason,
            (request) => {
              if (
                change.kind !== "viewer" ||
                request.target.section !== "goals" ||
                !request.target.objectKey
              )
                return chosen ?? fallback;
              const key = request.target.objectKey;
              const nextLead = nextOwners[key]?.lead;
              const initialLead = world.goals.find(
                (goal) => goal.space === spaceId && goal.key === key,
              )?.owner;
              const goalOwner = current.rows.find(
                ({ id, name, left, role }) =>
                  (nextLead ? id === nextLead : name === initialLead) &&
                  id !== departing.id &&
                  !left &&
                  role !== "Viewer",
              );
              return goalOwner ?? fallback;
            },
          );
      return passLocalGoalRequests(
        {
          ...updated,
          crewRequests,
          passedRequests: Object.fromEntries([
            ...Object.entries(updated.passedRequests),
            ...transfers,
          ]),
          pendingGoals: nextOwners,
          answers: Object.fromEntries(
            Object.entries(updated.answers).filter(
              ([key, answer]) =>
                answer?.due === undefined ||
                !heldTransferKeys.has(key) ||
                recipient?.id === answer.actorId,
            ),
          ),
          rows: current.rows.map((row) =>
            row.id !== person.id
              ? row
              : change.kind === "viewer"
                ? { ...row, role: "Viewer" }
                : { ...row, left: "Nov 25", agents: [] },
          ),
          changedRoles:
            change.kind === "viewer"
              ? new Set(current.changedRoles).add(person.id)
              : current.changedRoles,
        },
        departing,
        recipient,
        reason,
      );
    });
    if (!changed) return;
    setDialog(undefined);
    if (change.kind === "leave") {
      if (storySession && currentReader?.access.id === person.id)
        storySession.account.stopCredentials(
          currentReader,
          world.org.slug,
          space.name,
          spaceId,
        );
      departureCommitted.current = true;
      setLeft(true);
      return;
    }
    setAddress((current) => ({ ...current, record: undefined }));
    setReceipt(
      change.kind === "viewer"
        ? `${person.name} is now a Viewer.`
        : `${person.name} was removed from ${space.name}.`,
    );
  }

  function openWork(href: string) {
    if (
      onOpenTask &&
      taskRecords.some((task) => task.href === href.split(/[?#]/u, 1)[0])
    )
      onOpenTask(href, address);
    else setLocation(href);
  }

  const atDirectory = personal && location === personalSpaceNamespace.href;

  function openPersonal(href: string) {
    setDirectoryReceipt(undefined);
    const path = href.split(/[?#]/u, 1)[0];
    if (path === personalSpaceNamespace.href && !personalGone) {
      setLocation(path);
      return;
    }
    setLocation(undefined);
    openNested(href);
  }

  function openNested(href: string, replace?: boolean) {
    const membersPage =
      personalSpaceAddress(href, personalSession).split(/[?#]/u, 1)[0] ===
      crewPath + "/members";
    openPersonalDestination(membersPage ? undefined : href, replace);
  }

  if (
    personal &&
    personalDestination &&
    personalDestination.split(/[?#]/u, 1)[0] !== crewPath + "/members"
  )
    return (
      <PersonalSpaceDestination
        href={personalDestination}

        phone={phone}
        session={personalSession}
        navigate={openNested}
        onBack={() => {
          openPersonalDestination(undefined);
        }}
      />
    );
  if (atDirectory) {
    const scope = personalScope;
    const settings = settingsStoryFrame(undefined, {
      singleKeyShortcuts: shortcuts,
      onSingleKeyShortcutsChange: setShortcuts,
      onNavigate: openPersonal,
    });
    const frame = {
      ...settings,
      ...memberFrame,
      ...routeScope,
      accountLinks: { personal: settings.personalLinks },
    };
    const directorySpace: DirectorySpace = {
      ...scope,
      joined: true,
      visibility: "Open",
      archived: personalCurrent.record.archived
        ? personalCurrent.record.archive
        : undefined,
      people: 1,
      agents: personalCurrent.agents.length,
      goals: [],
    };
    const directory = !personalGone;
    const restorable = directorySpace.archived;
    return (
      <SpaceStoryLinks navigate={frame.onNavigate}>
        <AppFrame
          {...mountedStoryFrame(
            {
              ...frame,
              namespace: personalSpaceNamespace,
              spaces: personalCurrent.listed ? [scope] : [],
              breadcrumb: undefined,
            },
            webBase,
          )}
          area="spaces"
          title="Spaces"
          spaceId={undefined}
          section={undefined}
          scrollPhoneWorkspace
        >
          <SpaceLedger
            title="Your spaces"
            spaces={directory ? [directorySpace] : []}
            controls={
              directoryReceipt &&
              !directorySpace.archived && (
                <Notice role="status" tone="success">
                  {directoryReceipt}
                </Notice>
              )
            }
            onOpen={() => {
              if (restorable) {
                const focused = document.activeElement;
                directoryOrigin.current =
                  focused instanceof HTMLElement ? focused : null;
                setArchivedRecord(true);
              } else openPersonal(scope.href);
            }}
          />
        </AppFrame>
        <OverlayPresence
          selection={restorable && archivedRecord ? directorySpace : undefined}
          selectionKey={restorable && archivedRecord ? scope.id : undefined}
        >
          {(shown, lifecycle) => (
            <SpaceRecord
              lifecycle={lifecycle}
              space={shown}

              phone={phone}
              showLooks
              showGoals
              origin={directoryOrigin}
              offline={false}
              canJoin={false}
              canRestore
              onClose={() => {
                setArchivedRecord(false);
              }}
              onJoin={() => undefined}
              onConfirmOwner={() => undefined}
              onRestore={() => {
                if (!lifecycle.open) return;
                personalSession.setPersonalSettings(
                  (current) => current && restoredSpace(current),
                );
                setArchivedRecord(false);
                setDirectoryReceipt(`${shown.name} is active again.`);
              }}
              onNavigate={(href) => {
                if (lifecycle.open) openPersonal(href);
              }}
            />
          )}
        </OverlayPresence>
      </SpaceStoryLinks>
    );
  }
  if (left)
    return (
      <DirectoryStory
        state="left-crew"

        phone={phone}
        access={{
          id: readerId,
          role: readerRole,
          availability: readOnly
            ? "read-only"
            : availability === "offline"
              ? "offline"
              : "ready",
        }}
        memberSession={session}
      />
    );
  if (location?.includes("/tasks/")) {
    const destination = location.split(/[?#]/u, 1)[0];
    const task = taskRecords.find(({ href }) => href === destination);
    const source = originalTasks.find(({ href }) => href === destination);
    const request =
      task?.group === "waiting"
        ? task.requests?.find(({ kind }) => kind === "answer")
        : undefined;
    const related =
      request &&
      task &&
      visibleAnswer(
        memberAnswerForTask(memberState, task, request),
        writable && request.answerer === frameViewer.name,
      );
    return (
      <AddressedTaskStory
        requestMembers={session.state}
        href={location}

        phone={phone}
        authority={authority}
        records={taskRecords}
        readerFrame={{ ...memberFrame, viewer: frameViewer }}
        results={results}
        onVerdict={(key, verdict, version, note) => {
          const current = taskRecords.find((item) => item.key === key);
          if (
            !current?.href ||
            !writable ||
            !mayGiveTaskVerdict(current, authority, verdict, version, note)
          )
            return false;
          if (taskReview)
            return taskReview.onVerdict(key, verdict, version, note);
          const recorded = webTaskVerdict(
            verdict,
            frameViewer.name,
            current.sponsor,
            note,
          );
          updateMembers("results", (prior) =>
            withTaskVerdict(prior, current, recorded),
          );
          return true;
        }}
        onTested={(href, version, tested) => {
          if (!writable) return;
          if (taskReview) taskReview.onTested(href, version, tested);
          else
            updateMembers("results", (prior) =>
              withTaskResult(prior, href, version, { tested }),
            );
        }}
        answer={
          task && request
            ? {
                record: related ?? null,
                receipt:
                  related && related.due === undefined
                    ? answerReceipt(related)
                    : undefined,
                onChange: (next) => {
                  changeQuestionAnswer(task.key, request.id, next);
                },
              }
            : task && source
              ? taskAnswerControls(session, source, task, {
                  id: readerId,
                  role: readerRole,
                  availability: writable ? "ready" : "read-only",
                })
              : undefined
        }
        onNavigate={setLocation}
        onBack={() => {
          setLocation(undefined);
        }}
      />
    );
  }
  const crewAccess: SpaceAccess = {
    id: readerId,
    role: readerRole,
    availability: writable
      ? "ready"
      : availability === "offline"
        ? "offline"
        : "read-only",
  };
  const visitedReview = otherRequests.find(
    ({ target, id }) => id === "R-34" && target.href === location,
  );
  if (visitedReview && !rows.find(({ id }) => id === readerId)?.left)
    return (
      <KnowledgeEntryStory
        state="review-crew"
        phone={phone}

        handoff={{
          access: crewAccess,
          session,
          frame: memberFrame,
          onBack: () => {
            setLocation(undefined);
          },
        }}
      />
    );
  function effectiveGoal(source: GoalListGoal) {
    const saved = linkedFindings.read(source) ?? source;
    return goalWithCrewPayment(
      goalAfterMemberChange(
        saved,
        memberState,
        frameViewer.name,
        crewAccess.id,
      ),
      crewAccess,
      crewRequests,
    );
  }
  function goalAtHref(href: string) {
    const source = goalSourceAtHref(href);
    return source && effectiveGoal(source);
  }
  if (location?.includes("/goals/")) {
    const record = goalAtHref(location);
    const transfer = record && pendingGoals[record.key];
    const owner = transfer && rows.find(({ id }) => id === transfer.lead)?.name;
    const recipient =
      transfer?.offeredTo &&
      rows.find(({ id }) => id === transfer.offeredTo)?.name;
    const ownership =
      owner && recipient
        ? {
            offering: owner,
            recipient,
            onAccept:
              writable && readerId === transfer.offeredTo
                ? () => {
                    const offeredTo = transfer.offeredTo;
                    if (!offeredTo) return;
                    session.update((current = initialMembers) => {
                      const pending = current.pendingGoals[record.key];
                      const actor = current.rows.find(
                        ({ id, role, left }) =>
                          id === readerId && role !== "Viewer" && !left,
                      );
                      if (
                        !actor ||
                        actor.id !== offeredTo ||
                        pending?.offeredTo !== offeredTo ||
                        pending.lead !== transfer.lead
                      )
                        return current;
                      return {
                        ...current,
                        pendingGoals: {
                          ...current.pendingGoals,
                          [record.key]: { lead: offeredTo },
                        },
                      };
                    });
                    setReceipt(
                      `${recipient} accepted ownership of ${record.title}.`,
                    );
                  }
                : undefined,
          }
        : undefined;
    if (record)
      return (
        <GoalTermsOwner.Provider
          value={linkedFindings.owner(
            record,
            frameViewer.name,
            writable,
            (id) => {
              offerGoalOwnership(session, crewAccess, record, id);
            },
            (before, after) => {
              recordGoalMembershipEffects(
                session,
                crewAccess,
                before,
                after,
                taskRecords,
              );
            },
            goalOwnershipCandidates(session, crewAccess),
            crewAccess.id,
          )}
        >
          <GoalStory
            recordAccess={crewAccess}
            requestMembers={session.state}
            state={record.key === "G-4" ? "target" : "default"}
            record={{ ...record, mayCheck: writable && record.mayCheck }}
            ownership={ownership}
            recordViewer={frameViewer}
            recordFrame={memberFrame}
            onCheckRecorded={(check) => {
              linkedFindings.save(record, check, readerId);
            }}
            paymentHistory={
              record.key === "G-1" ? crewRequests.payment : undefined
            }
            paymentTransfer={
              record.key === "G-1" ? crewRequests.transfers["R-33"] : undefined
            }
            onPaymentRecorded={(verb, reason) => {
              if (record.request?.id === "R-33" && record.request.mayDecide)
                recordCrewPayment(session, crewAccess, verb, reason);
            }}
            initialCheck={
              new URL(location, "https://lorebay.example.com").searchParams.get(
                "check",
              ) ?? undefined
            }
            onExit={() => {
              setLocation(undefined);
            }}
            phone={phone}
          />
        </GoalTermsOwner.Provider>
      );
  }
  function agentQuestion(agent: RosterAgent) {
    const requests = questionRecords.flatMap((task) => {
      const { href, minutes } = task;
      if (
        task.agent !== agent.name ||
        task.group !== "waiting" ||
        !href ||
        minutes === undefined
      )
        return [];
      return (task.requests ?? []).flatMap((ask) => {
        const age = ask.age ?? task.age;
        if (ask.kind !== "answer" || !age) return [];
        const request: Request = {
          id: ask.id,
          recordId: ask.recordId,
          kind: "Question",
          asker: ask.who,
          question: ask.title,
          age,
          minutes,
          target: {
            spaceId: space.id,
            section: "tasks",
            objectKey: task.key,
            objectId: task.recordId ?? task.id,
            title: task.title,
            href,
          },
          options: ask.options,
          meanwhile: ask.meanwhile,
        };
        return [{ request, answerer: ask.answerer }];
      });
    });
    const open = requests.filter(({ request }) => {
      const outcome = memberAnswerForRequest(memberState, request);
      return !outcome || outcome.due !== undefined;
    });
    const own = ({ answerer }: (typeof requests)[number]) =>
      answerer === frameViewer.name;
    const receipt =
      address.record === agent.id
        ? requests.find(({ request, answerer }) => {
            const outcome = memberAnswerForRequest(memberState, request);
            return (
              answerer === frameViewer.name &&
              outcome?.actorId === readerId &&
              outcome.due === undefined
            );
          })
        : undefined;
    return open.find(own) ?? receipt ?? open[0];
  }

  const currentGoalRecords = savedGoals?.map(effectiveGoal);
  const goalRefs = crewGoalRefs(currentGoalRecords, spaceId).map((goal) => ({
    ...goal,
    name: goalAtHref(`${crewPath}/goals/${goal.key}`)?.title ?? goal.name,
  }));
  const allRows = rows.map((row) => {
    const currentGoals = (row.tasks ?? []).flatMap((item) => {
      if (pendingGoals[item.id] !== undefined) return [];
      const goal = item.href ? goalAtHref(item.href) : undefined;
      return goal ? [{ ...item, title: `Owns ${goal.title}` }] : [item];
    });
    const inherited = Object.entries(pendingGoals).flatMap(
      ([key, { lead, offeredTo }]) => {
        const target = offeredTo && rows.find(({ id }) => id === offeredTo);
        const goal = goalRefs.find((goal) => goal.key === key);
        return lead === row.id && goal
          ? [
              {
                id: key,
                title: `Owns ${goal.name}${target ? ` · Ownership requested from ${target.name}` : ""}`,
                href: `${crewPath}/goals/${key}`,
              },
            ]
          : [];
      },
    );
    const assignedTo = (task: Task) =>
      pendingTaskRequests(task).find((request) => {
        const answer = memberAnswerForTask(memberState, task, request);
        return (
          passedRequests[taskRequestKey(task, request.id)]?.id === row.id &&
          (!answer || answer.due !== undefined)
        );
      });
    const reassigned = taskRecords.flatMap((task) => {
      const title = assignedTo(task)
        ? `Waiting on ${row.name} · ${task.title}`
        : (task.group === "done" || task.group === "returned") &&
            passedRequests[taskRequestKey(task, taskReviewRequestId(task))]
              ?.id === row.id
          ? `Review of ${task.title} · ${task.reviewActor ?? task.status}`
          : undefined;
      return title
        ? [
            {
              id: task.key,
              title,
              href:
                onOpenTask && task.group === "review"
                  ? submittedTaskHref(task)
                  : task.href,
            },
          ]
        : [];
    });
    const ownedGoals = [
      ...currentGoals,
      ...inherited,
      ...(currentGoalRecords ?? []).flatMap((goal) =>
        !row.left &&
        goal.owner === row.name &&
        !pendingGoals[goal.key] &&
        !currentGoals.some(({ id }) => id === goal.key)
          ? [{ id: goal.key, title: `Owns ${goal.title}`, href: goal.href }]
          : [],
      ),
    ];
    const reviews = taskRecords.flatMap((task) =>
      !row.left &&
      row.role !== "Viewer" &&
      task.group === "review" &&
      task.waiter === row.name &&
      !assignedTo(task)
        ? [
            {
              id: task.key,
              title: `Reviews ${task.title}`,
              href: onOpenTask ? submittedTaskHref(task) : task.href,
            },
          ]
        : [],
    );
    const firstGoal = ownedGoals[0];
    const moreGoals = ownedGoals.length - 1;
    const workSummary = row.left
      ? "Owns no goals"
      : row.role === "Viewer"
        ? "Reads only"
        : firstGoal
          ? `${firstGoal.title}${moreGoals ? ` +${String(moreGoals)}` : ""}`
          : (reviews[0]?.title ?? reassigned[0]?.title ?? "Owns no goals");
    const roleChoices = personRoleChoices(row, rows, readerRole);
    const lockReason =
      row.role === "Owner" &&
      !rows.some(
        ({ id, role, left }) => id !== row.id && role === "Owner" && !left,
      )
        ? "Make someone else Owner first."
        : undefined;
    return {
      ...row,
      lockReason,
      roleChoices,
      mayRemove:
        lead &&
        !row.left &&
        row.id !== readerId &&
        (owner || row.role !== "Owner") &&
        !lockReason,
      tasks: [...ownedGoals, ...reviews],
      passedRequests: [
        ...reassigned,
        ...otherRequests.flatMap(
          ({ id, target, open, transfer, withdrawal }) =>
            !row.left && transfer?.id === row.id
              ? [
                  {
                    id,
                    title: open
                      ? `Waiting on ${row.name} · ${target.title}`
                      : withdrawal
                        ? `Withdrawn · ${target.title}`
                        : `Decision on ${target.title}`,
                    href: target.href,
                  },
                ]
              : [],
        ),
      ],
      workSummary,
      agents: row.agents.map((agent) => {
        const role = effectiveAgentRole(row, agent);
        const current = role === "Viewer" ? undefined : agentQuestion(agent);
        const assigned =
          role !== "Viewer" &&
          agent.task &&
          taskRecords.find(
            (task) =>
              task.key === agent.task?.id &&
              task.agent === agent.name &&
              task.sponsor === row.name &&
              (task.status === "working" ||
                task.status === "quiet" ||
                task.status === "waiting"),
          );
        const waiting = current?.request;
        const recipient = current?.answerer;
        const self = recipient === frameViewer.name;
        const answer = waiting && memberAnswerForRequest(memberState, waiting);
        const answered = answer && answer.due === undefined;
        const waitingFor = answered || self ? undefined : recipient;
        return {
          ...agent,
          role,
          join: agent.join && {
            ...agent.join,
            description:
              role === "Viewer"
                ? `${row.name}’s agent joins as a Viewer. It can read in this space.`
                : agent.join.description,
          },
          waiting,
          reason:
            waiting?.target.title ??
            (assigned ? assigned.title : "No current work"),
          task: waiting?.target.objectKey
            ? {
                id: waiting.target.objectKey,
                title: waiting.target.title,
                href: waiting.target.href,
              }
            : assigned
              ? { id: assigned.key, title: assigned.title, href: assigned.href }
              : undefined,
          status:
            role === "Viewer"
              ? "Reads only"
              : answered
                ? "Answered"
                : recipient
                  ? self
                    ? "Waiting on you"
                    : `Waiting on ${recipient}`
                  : assigned || agent.join
                    ? agent.status
                    : "Idle",
          waitingFor,
          mayAnswer:
            writable &&
            (waiting ? role !== "Viewer" && self : Boolean(agent.join && lead)),
          roleChoices:
            lead && available
              ? (row.role === "Viewer"
                  ? (["Viewer"] as const)
                  : agentRoles
                ).map((role) => ({ role }))
              : undefined,
        };
      }),
    };
  });
  const asServed = state === "as-served";
  const servedRows: readonly RosterPerson[] = asServed
    ? allRows.map((person): RosterPerson => ({
        ...person,
        tasks: undefined,
        passedRequests: undefined,
        workSummary: undefined,
        agents: person.agents.map((agent): RosterAgent => {
          const role = effectiveAgentRole(person, agent);
          const pending = agent.id === "quill";
          return {
            id: agent.id,
            name: agent.name,
            harness: agent.harness,
            tint: agent.tint,
            role,
            status: pending
              ? "Waiting for an OK"
              : role === "Viewer"
                ? "Reads only"
                : "Active",
            tone: pending
              ? "attention"
              : role === "Viewer"
                ? undefined
                : "good",
            reason: "",
            joined: pending ? undefined : agent.joined,
          };
        }),
      }))
    : allRows;
  const storyRows: readonly RosterPerson[] = (() => {
    if (state === "no-agents") {
      return servedRows.map((person) => ({
        ...person,
        agents: [],
        formerAgents: undefined,
      }));
    }
    const enrichAgent = (agent: RosterAgent): RosterAgent => {
      if (state === "agents-quiet" || agent.left) {
        return { ...agent, href: undefined, spaceState: undefined };
      }
      const href =
        state === "agent-plain"
          ? undefined
          : state === "agent-linked" || agent.mayAnswer
            ? routePath("agent", { name: agent.id })
            : undefined;
      if (agent.status === "Waiting on you" || agent.waiting) {
        return {
          ...agent,
          href,
          spaceState: {
            kind: "waiting_on_you",
            label: "Waiting on you",
            tone: "attention",
            since:
              state === "waiting" || state === "agents" ? "2 days" : undefined,
          },
        };
      }
      if (agent.join) {
        return {
          ...agent,
          href,
          spaceState: {
            kind: "waiting_on_join",
            label: "Waiting for an OK",
            tone: "quiet",
          },
        };
      }
      if (agent.status === "Failed") {
        return {
          ...agent,
          href,
          ...(agent.task ? { task: { ...agent.task, state: "failed" } } : {}),
          spaceState: { kind: "failed", label: "Failed", tone: "off" },
        };
      }
      if (agent.status === "Working") {
        return {
          ...agent,
          href,
          spaceState: {
            kind: "working",
            label: "Working",
            tone: "good",
            requiresWork: true,
          },
        };
      }
      return {
        ...agent,
        href,
        spaceState: {
          kind: "idle",
          label: "Idle",
          tone: "quiet",
          requiresWork: true,
        },
      };
    };
    const baseRows = servedRows.map((person) => ({
      ...person,
      ...(person.left && !person.leftMonth && !person.leftAt
        ? {
            leftMonth:
              person.left.split(" ")[0] === "Nov" ? "November" : person.left,
          }
        : {}),
      agents: person.agents.map(enrichAgent),
      formerAgents: person.formerAgents?.map(enrichAgent),
    }));
    if (state !== "over-20" || !baseRows.length) return baseRows;
    const extras: RosterPerson[] = [];
    for (let index = 0; index < 22; index++) {
      const source = baseRows[index % baseRows.length];
      if (!source) continue;
      extras.push({
        ...source,
        id: `extra-${String(index + 1)}`,
        name: `${source.name} ${String(index + 2)}`,
        agents: [],
        formerAgents: undefined,
      });
    }
    return [...baseRows, ...extras];
  })();
  const storyWaiting: readonly WaitingMemberItem[] =
    state === "waiting" || state === "agents"
      ? storyRows
          .flatMap(({ agents }) => agents)
          .filter(
            (agent) =>
              agent.spaceState?.kind === "waiting_on_you" ||
              agent.join !== undefined,
          )
          .slice(0, 3)
          .map((agent) => ({
            id: `wait-${agent.id}`,
            askerKind: "agent" as const,
            askerId: agent.id,
            name: agent.name,
            harness: agent.harness,
            tint: agent.tint,
            question: agent.waiting?.question ?? agent.join?.title,
            blocking: agent.waiting?.blocking,
            href: `${routePath("inbox")}?request=wait-${agent.id}`,
          }))
      : [];
  const selectedAgent = storyRows
    .flatMap(({ agents }) => agents)
    .find(({ id }) => id === address.record);
  const requestId = selectedAgent?.waiting?.id;
  const taskKey = selectedAgent?.waiting?.target.objectKey;
  const currentAnswer =
    selectedAgent?.waiting &&
    visibleAnswer(
      memberAnswerForRequest(memberState, selectedAgent.waiting),
      Boolean(selectedAgent.mayAnswer),
    );
  const answer: MembersViewProps["answer"] =
    requestId && taskKey && currentAnswer
      ? currentAnswer.due === undefined
        ? {
            requestId,
            receipt: {
              text: answerReceipt(currentAnswer),
            },
          }
        : {
            requestId,
            held: currentAnswer.words,
            undo: () => {
              changeQuestionAnswer(taskKey, requestId, null);
            },
          }
      : undefined;
  const phoneAdd =
    phone &&
    (address.show === "agents"
      ? !personal && !readOnly && availability === "ready"
      : canAdd && writable && allRows.length > 0) &&
    !address.record ? (
      <MembersAddDock
        label={address.show === "agents" ? "Add an agent" : "Add people"}
        onAdd={() => {
          if (address.show === "agents") return;
          setDialog({ kind: "add" });
        }}
      />
    ) : undefined;

  const framed = (
    <SampleAppFrame
      origin={{
        access: access ?? {
          id: readerId,
          role: readerRole,
          availability:
            availability === "offline"
              ? "offline"
              : readOnly
                ? "read-only"
                : "ready",
        },
        phone,
      }}
      {...base}
      {...memberFrame}
      viewer={personal ? base.viewer : (routedFrame?.viewer ?? frameViewer)}
      area="spaces"
      spaceId={failure ? undefined : space.id}
      section="members"
      breadcrumb={
        failure
          ? undefined
          : {
              ancestors: [{ label: space.name, href: crewPath }],
              current: "Members",
            }
      }
      hideDesktopHeader={failure}

      spacePageLayout
      scrollPhoneWorkspace
      phoneWorkspaceFooter={phoneAdd}
      onNavigate={personal ? openPersonal : setLocation}
      onSignOut={() => {
        if (personal) openPersonal(routePath("sign_in"));
        else setLocation(undefined);
      }}
      singleKeyShortcuts={shortcuts}
      onSingleKeyShortcutsChange={setShortcuts}
    >
      {({ compact }) => (
        <>
          {onReturn && (
            <Button
              variant="ghost"
              size={phone ? "touch" : "lg"}
              onClick={onReturn}
            >
              Back
            </Button>
          )}
          {moved && <SpaceMovedBanner />}
          <MembersView
            phone={phone || (personal && compact)}
            workspaceDock={compact && Boolean(phoneAdd)}

            space={space.name}
            organization={
              personal ? personalSpaceNamespace.name : world.org.name
            }
            navigation={{
              ...routeScope,
              namespace,
              permissions: new Set(
                failure
                  ? []
                  : writable
                    ? ["read_content", "write_content"]
                    : ["read_content"],
              ),
              spaces: memberFrame.spaces,
              onNavigate: openWork,
            }}
            namespace={namespace}
            spaceId={spaceId}
            spaceSlug={spaceSlug}
            personal={
              personal ? { holderId: personalSpaceHolder.id } : undefined
            }
            readerId={readerId}
            state={
              personalGone
                ? "unknown"
                : !membersVisible
                  ? "no-access"
                  : availability
            }
            unavailableReason={
              readOnly ? "This space is read-only." : undefined
            }
            recordUnavailableReason={
              readOnly ? "Read-only. Ask Jordan Ellis." : undefined
            }
            rows={storyRows}
            waiting={storyWaiting}
            waitingInbox={routePath("inbox")}
            onAddAgent={
              !personal && !readOnly && availability === "ready"
                ? () => {}
                : undefined
            }
            address={address}
            dialog={dialog}
            removal={removal}
            add={
              canAdd
                ? {
                    candidates:
                      state === "add-found"
                        ? [{ ...foundMember, email: foundMember.id }, ...people]
                        : state === "add-read-only"
                          ? readOnlyPeople
                          : people,
                    availableRoles: addRoles,
                    defaultRole,
                    searchLabel: asServed ? "Name or username" : undefined,
                    initialName:
                      state === "add-found"
                        ? foundMember.email
                        : addStates.includes(state)
                          ? "Alex"
                          : undefined,
                    initialId: addStates.includes(state) ? "alex" : undefined,
                  }
                : undefined
            }
            leaveId={asServed ? undefined : readerId}
            receipt={receipt}
            confirmError={
              state === "remove-no-answer"
                ? "Lorebay couldn’t get the result of this change. Try again."
                : undefined
            }
            addPeopleOutside={addPeopleOutside}
            personalSpaceLineEnd={personalSpaceLineEnd}
            answer={answer}
            joinPrompt={
              asServed
                ? undefined
                : personal
                  ? personalSpaceJoinPrompt(
                      personalScope,

                      personalCurrent.code,
                    )
                  : crew &&
                      availability === "ready" &&
                      routeIsVisible(routeScope, "space_members") &&
                      !storySession?.settings?.archived &&
                      !storySession?.settings?.deleted
                    ? crewJoinPrompt(storySession?.settings)
                    : undefined
            }
            onCopyPrompt={onCopyPrompt}
            onAddress={setAddress}
            onDialog={(next) => {
              if (
                !next &&
                !departureCommitted.current &&
                onReturn &&
                dialog?.kind === "leave" &&
                state === "leave"
              ) {
                onReturn();
                return;
              }
              setDialog(next);
            }}
            onRole={changeRole}
            onAdd={(person, chosenRole) => {
              const role = chosenRole ?? defaultRole;
              if (
                !writable ||
                !canAdd ||
                !addRoles.includes(role) ||
                rows.some(({ id, left }) => id === person.id && !left)
              )
                return;
              const added = session.update((prior) => {
                const current = prior ?? initialMembers;
                const actor = current.rows.find(
                  ({ id, left }) => id === readerId && !left,
                );
                if (
                  actor?.role !== readerRole ||
                  current.rows.some(({ id, left }) => id === person.id && !left)
                )
                  return prior;
                return {
                  ...current,
                  rows: [
                    ...current.rows.filter(({ id }) => id !== person.id),
                    {
                      id: person.id,
                      name: person.name,
                      role,
                      joined: "Nov 25",
                      tasks: [],
                      agents: [],
                    },
                  ],
                  changedRoles: new Set(current.changedRoles).add(person.id),
                };
              });
              if (added)
                setReceipt(`${person.name} was added to ${space.name}.`);
            }}
            onChange={change}
            onDecideJoin={(id, approve) => {
              if (!writable || !lead) return;
              const sponsor = rows.find(
                (row) =>
                  !row.left &&
                  row.agents.some((agent) => agent.join?.id === id),
              );
              const applicant = sponsor?.agents.find(
                (agent) => agent.join?.id === id,
              );
              if (!sponsor || !applicant) return;
              const decided = session.update((prior) => {
                const current = prior ?? initialMembers;
                const actor = current.rows.find(
                  (row) => row.id === readerId && !row.left,
                );
                const pending = current.rows.some(
                  (row) =>
                    row.id === sponsor.id &&
                    !row.left &&
                    row.agents.some(
                      (agent) =>
                        agent.id === applicant.id && agent.join?.id === id,
                    ),
                );
                if (
                  !pending ||
                  (actor?.role !== "Owner" && actor?.role !== "Admin")
                )
                  return prior;
                return {
                  ...current,
                  rows: current.rows.map((row) =>
                    row.id !== sponsor.id || row.left
                      ? row
                      : {
                          ...row,
                          agents: row.agents.flatMap((agent) =>
                            agent.id !== applicant.id || agent.join?.id !== id
                              ? [agent]
                              : approve
                                ? [
                                    {
                                      ...agent,
                                      join: undefined,
                                      status: "Idle",
                                      tone: "quiet",
                                    },
                                  ]
                                : [],
                          ),
                        },
                  ),
                };
              });
              if (!decided) return;
              if (!approve)
                setAddress((current) => ({ ...current, record: undefined }));
              setReceipt(
                approve
                  ? `${applicant.name} joined as a ${effectiveAgentRole(sponsor, applicant)}.`
                  : `${applicant.name}’s join was declined.`,
              );
            }}
            onAnswer={(id, _verb, words, _pointer, details) => {
              if (!selectedAgent?.mayAnswer || id !== requestId || !taskKey)
                return;
              const task = originalTasks.find(({ key }) => key === taskKey);
              if (!task) return;
              changeQuestionAnswer(taskKey, id, {
                id,
                taskId: task.id,
                spaceId: task.spaceId,
                requestVersion: details?.version,
                optionId: details?.pickedOptionId,
                words,
                date: "Nov 25",
                channel: "on the web",
                due: Date.now() + 10_000,
              });
            }}
            onRetry={() => {
              if (access?.availability !== "offline") setAvailability("ready");
            }}
          />
        </>
      )}
    </SampleAppFrame>
  );
  return (
    <SpaceStoryLinks navigate={personal ? openPersonal : setLocation}>
      {framed}
    </SpaceStoryLinks>
  );
}

const readerRole: HostRole = {
  ...roleCapExample.option,
  surface: "reader_role",
};

export const MembersStory = withStoryPins(MembersScenario);

export function OrgMembersStory({
  state,
  phone = false,
  actorId,
  organization,
  settingsNavItems,
  addressedUsername,
  receipt,
  membersHeader,
  membersAction,
  membersWaiting,
  memberRowEnd,
  membersFooter,
}: {
  state: string;
  phone?: boolean;
  actorId?: string;
  organization?: { name: string; initial: string };
  settingsNavItems?: readonly NavEntry[];
  addressedUsername?: string;
  receipt?: string;
  membersHeader?: ReactNode;
  membersAction?: ReactNode;
  membersWaiting?: ReactNode;
  memberRowEnd?: Readonly<Record<string, ReactNode>>;
  membersFooter?: ReactNode;
}) {
  const { scope, navigate } = useSettingsStoryNavigation();
  const session = useSpaceStorySession();
  const viewerId = actorId ?? scope?.readerId ?? world.me.personal;
  const namespace = {
    id: world.org.slug,
    slug: world.org.slug,
    name: organization?.name ?? world.org.name,
  };
  const pageSize = state.startsWith("page-") ? 2 : 12;
  const [demoState, setDemoState] = useState(state);
  const stale = demoState === "offline-cached";
  const offline = demoState === "offline";
  const listAvailability =
    demoState === "list-loading"
      ? "loading"
      : demoState === "list-failed"
        ? "failed"
        : stale
          ? "stale"
          : "ready";
  const recordAvailability =
    demoState === "record-loading"
      ? "loading"
      : demoState === "record-failed"
        ? "failed"
        : stale
          ? "stale"
          : "ready";
  const retry = () => {
    setDemoState("default");
  };
  const privateRolePreview = state === "host-role-private";
  const threeLineRolePreview = state === "host-role-three-lines";
  const listsCoreRoleIds = state === "host-role-core-ids";
  const resumedPreview = state === "role-resumed-changed-preview";
  const offersHostRole =
    state === "host-role" ||
    state === "host-role-lift" ||
    state === "host-role-filter" ||
    privateRolePreview ||
    threeLineRolePreview ||
    listsCoreRoleIds ||
    resumedPreview;
  const orgRoles: readonly HostRole[] =
    offersHostRole || state === "host-role-off"
      ? [...coreRoleList(englishTranslator), readerRole]
      : coreRoleList(englishTranslator);
  const [hostRoles, setHostRoles] = useState<
    Readonly<Record<string, string | undefined>>
  >(() =>
    state === "host-role-off" ||
    state === "host-role-filter" ||
    state === "host-role-lift"
      ? { priya: readerRole.id }
      : {},
  );
  const [shortcuts, setShortcuts] = useState(true);
  const [filters, setFilters] = useState<MembersFilters>({
    q:
      state === "search"
        ? "Alex"
        : state === "no-match"
          ? "Unlisted person"
          : "",
    role: state === "host-role-filter" ? readerRole.id : undefined,
    former: state === "former",
  });
  const [page, setPage] = useState(
    state === "page-two" ? 2 : state === "page-three" ? 3 : 1,
  );
  const expandedAgents =
    state === "many-effects"
      ? fullDeparture.agents.map(({ agent }) => agent)
      : manyAgents;
  const records = world.members.flatMap(
    ({ id, role, joined }): MemberRecord[] => {
      const who = person(id);
      if (!who) return [];
      const override = session.account.roles[`${namespace.id}:${id}`];
      const removed =
        override === null || (state === "former" && id === "priya");
      const longAgentList =
        id === "miles" && (state === "many-agents" || state === "many-effects");
      const sponsored = removed
        ? []
        : longAgentList
          ? expandedAgents
          : world.agents
              .filter(({ sponsor }) => sponsor === who.name)
              .map(
                ({
                  id: agentId,
                  name,
                  harness,
                  vendor,
                  tint,
                }): MemberRecord["sponsoredAgents"][number] => ({
                  id: agentId,
                  name,
                  harness,
                  vendor,
                  tone:
                    tint === 1 ? "tint-1" : tint === 2 ? "tint-2" : "tint-3",
                }),
              );
      const sponsoredAgents = state === "no-agent-tiles" ? [] : sponsored;
      const signedInRemovalAdmin =
        id === "elena" &&
        actorId === id &&
        (state === "many-effects" || state === "removal-standard");
      const sampleRole =
        signedInRemovalAdmin || (state === "role-saved" && id === "priya")
          ? "Admin"
          : role;
      const coreRoleId =
        (override ?? sampleRole) === "Admin" ? "admin" : "member";
      return [
        {
          id,
          username: id,
          name: who.name,
          role: coreRoleId,
          hostRoleId:
            hostRoles[id] ?? (listsCoreRoleIds ? coreRoleId : undefined),
          added_at: `${joined}, 2026`,
          removed_at: removed ? "2026-11-25" : null,
          left: removed ? false : null,
          agents: sponsored.length,
          sponsoredAgents,
          photo: who.photo ?? null,
        },
      ];
    },
  );
  if (state.startsWith("worst-case")) {
    const wide = world.worstCase.long;
    records.push({
      id: wide.id,
      username: wide.id,
      name: wide.name,
      role: "member",
      added_at: "2026-11-25",
      removed_at: null,
      left: null,
      agents: 0,
      sponsoredAgents: [],
      photo: null,
    });
    const firstNames = [
      "Sana",
      "Tobi",
      "Val",
      "Rosa",
      "Sasha",
      "Riley",
      "Vivian",
      "Wes",
      "Rowan",
      "Yara",
      "Zee",
    ];
    const lastNames = [
      "Park",
      "Lin",
      "Ferrer",
      "Morgan",
      "Patel",
      "Hughes",
      "Nguyen",
      "Kwan",
      "Ahmed",
      "García",
      "Hale",
      "Singh",
    ];
    const total = world.worstCase.org.members;
    for (let index = records.length; index < total; index++) {
      const id = `person-${String(index)}`;
      const first = firstNames[index % firstNames.length];
      const last =
        lastNames[Math.floor(index / firstNames.length) % lastNames.length];
      if (!first || !last) continue;
      const occurrence = Math.floor(
        index / (firstNames.length * lastNames.length),
      );
      records.push({
        id,
        username: id,
        name: `${first} ${last}${occurrence ? ` ${String(occurrence + 1)}` : ""}`,
        role: "member",
        added_at: "2026-11-25",
        removed_at: null,
        left: null,
        agents: 0,
        sponsoredAgents: [],
        photo: null,
      });
    }
  }
  const [selected, setSelected] = useState(() =>
    addressedUsername
      ? records.find(({ username }) => username === addressedUsername)?.id
      : state === "details" || state === "role" || state === "remove"
        ? "alex"
        : undefined,
  );
  const viewer = records.find(({ id }) => id === viewerId);
  const admin = viewer?.role === "admin" && viewer.removed_at === null;
  const canManage = admin && !offline && !stale && state !== "read-only";
  function removalImpact(row: MemberRecord): RemovalImpact {
    if (row.sponsoredAgents === expandedAgents)
      return state === "many-effects" ? fullDeparture : manyEffects;
    const successor = stepUpRecords.removal.subject.successor;
    const recipient = records.find(
      ({ id, name, removed_at }) =>
        name === successor.name && id !== row.id && removed_at === null,
    );
    const carriesQuill = row.sponsoredAgents.some(({ id }) => id === "quill");
    const removesPriya = row.id === "priya" && carriesQuill;
    const transfersPriyaWork = removesPriya && recipient;
    const elena = records.find(
      ({ id, removed_at }) => id === "elena" && !removed_at,
    );
    const spaceOwners =
      removesPriya && viewer && elena
        ? world.spaces
            .toSorted((a, b) => a.name.localeCompare(b.name))
            .map(({ id, name }) => ({
              id,
              name,
              ...(id === "research" && {
                private: true,
                gainsAccess: true,
                gainingOwnerIds: [elena.id],
              }),
              owners: [
                id === "research"
                  ? { id: elena.id, name: elena.name, username: elena.username }
                  : {
                      id: viewer.id,
                      name: viewer.name,
                      username: viewer.username,
                    },
              ],
            }))
        : undefined;
    return {
      access:
        row.id === viewerId
          ? `You lose access to ${namespace.name} now; your work stays as a former member’s.`
          : transfersPriyaWork
            ? `${row.name} loses access to ${namespace.name} now; their work stays as a former member’s.`
            : undefined,
      spaceOwners,
      privateSpaceOwners: spaceOwners && { spaces: 1, yours: 1 },
      agents: row.sponsoredAgents.map((agent) => ({
        agent,
        ...(agent.id === "quill"
          ? { pursuits: 1, tasks: 1, plannedTasks: 1, taskRequests: 1 }
          : {}),
      })),
      goals: transfersPriyaWork
        ? [
            {
              id: "priya-launch-faq",
              name: "Launch FAQ",
              spaceId: "crew-launch",
              spaceName: "Crew launch",
              recipient: recipient.name,
              recipientId: recipient.id,
              recipientUsername: recipient.username,
            },
          ]
        : undefined,
      privateGoals: transfersPriyaWork ? { goals: 1, spaces: 1 } : undefined,
      requests: transfersPriyaWork
        ? [
            {
              id: "priya-crew-launch-requests",
              spaceId: "crew-launch",
              name: "Crew launch",
              count: 1,
              recipient: recipient.name,
              recipientId: recipient.id,
              recipientUsername: recipient.username,
            },
          ]
        : undefined,
      tokens: removesPriya ? 1 : undefined,
      cliSignIns: removesPriya ? 1 : undefined,
      webhooks: removesPriya ? 1 : undefined,
    };
  }
  const current = records.find(({ id }) => id === selected);
  const hostOrdered = state.startsWith("host-role");
  const visible = records.filter(
    (row) =>
      (!row.removed_at || filters.former) &&
      (!filters.role || memberRole(row, orgRoles) === filters.role) &&
      matchesFoldedText(row.name, filters.q ?? ""),
  );
  if (!hostOrdered)
    visible.sort(
      (left, right) =>
        (filters.sort === "role" ? left.role.localeCompare(right.role) : 0) ||
        left.name.localeCompare(right.name),
    );
  function follow(href: string) {
    const url = new URL(href, window.location.origin);
    const route = matchRoute(url.pathname);
    if (route?.params.namespace === namespace.slug) {
      if (route.id === "member") {
        const id = url.searchParams.get("person");
        setSelected(
          id ??
            records.find(({ username }) => username === route.params.username)
              ?.id,
        );
        return;
      }
      if (route.id === "members") {
        setSelected(undefined);
        return;
      }
    }
    navigate(href);
  }
  function targetRecord(target: MemberTarget) {
    return (
      target.namespaceId === namespace.id &&
      records.find(
        ({ id, removed_at }) => id === target.personId && removed_at === null,
      )
    );
  }
  const { mountedFrame } = useMountedSettingsStoryFrame(
    undefined,
    {
      onNavigate: follow,
      singleKeyShortcuts: shortcuts,
      onSingleKeyShortcutsChange: setShortcuts,
    },
    scope,
  );
  const released = new Set(mountedFrame.released);
  if (offersHostRole) released.add("reader_role");
  if (state === "host-role-off") released.delete("reader_role");
  const crewSpaceName =
    world.spaces.find(({ id }) => id === "crew")?.name ?? "Crew launch";
  const coreRoleChange: NonNullable<
    NonNullable<PersonRecordViewProps["roleChange"]>["core"]
  > = (target, role) => {
    if (!canManage || !targetRecord(target))
      return Promise.resolve({
        refusal: "This member’s role is no longer available to change.",
      });
    session.account.setRole(
      target.namespaceId,
      target.personId,
      role === "admin" ? "Admin" : "Member",
    );
    return Promise.resolve({
      outcome: "done",
      person: { id: target.personId, role },
    });
  };
  function readerChange(privateOnly: boolean, threeLines = false) {
    const preview: RoleChangeEffect[] = [];
    if (!privateOnly) {
      preview.push(
        {
          kind: "space",
          space: { id: "crew", name: crewSpaceName },
          from: "admin",
          to: "viewer",
          goals: [
            { id: "launch-checklist", key: "G-3" },
            { id: "launch-faq", key: "G-7" },
          ],
          requests: 2,
          lines: ["2 goals and 2 requests pass on."],
        },
        {
          kind: "space",
          space: {
            id: "research",
            name:
              world.spaces.find(({ id }) => id === "research")?.name ??
              "Customer research",
          },
          from: "contributor",
          to: "viewer",
          goals: [],
          requests: 0,
          lines: [],
        },
      );
    }
    preview.push({
      kind: "private_spaces",
      direction: "lowered",
      spaces: 1,
      goals: 1,
      requests: 2,
      lines: ["1 goal and 2 requests in 1 private space pass on."],
    });
    return {
      applied: false,
      preview,
      hostLines: threeLines
        ? [
            "They leave the Weekly digest list.",
            "They lose access to the quarterly forecast report.",
            "Their scheduled summary email stops.",
          ]
        : ["They leave the Weekly digest list."],
    };
  }
  function liftReaderChange() {
    return {
      applied: false,
      preview: [
        {
          kind: "space" as const,
          space: { id: "crew", name: crewSpaceName },
          from: "viewer",
          to: "admin",
          goals: [],
          requests: 0,
          lines: ["Quill can write again."],
        },
        {
          kind: "space" as const,
          space: {
            id: "research",
            name:
              world.spaces.find(({ id }) => id === "research")?.name ??
              "Customer research",
          },
          from: "viewer",
          to: "contributor",
          goals: [],
          requests: 0,
          lines: [],
        },
      ],
      hostLines: [],
    };
  }
  const hostChangeRole: NonNullable<
    NonNullable<PersonRecordViewProps["roleChange"]>["host"]
  > = (target, roleId, confirm) => {
    if (
      !canManage ||
      !targetRecord(target) ||
      !orgRoles.some(({ id }) => id === roleId)
    ) {
      return Promise.resolve({
        refusal: "This member’s role is no longer available to change.",
      });
    }
    if (!confirm) {
      if (roleId === readerRole.id) {
        return Promise.resolve(
          readerChange(privateRolePreview, threeLineRolePreview),
        );
      }
      if (hostRoles[target.personId] === readerRole.id) {
        return Promise.resolve(liftReaderChange());
      }
      return Promise.resolve({ applied: false, preview: [], hostLines: [] });
    }
    const { namespaceId, personId } = target;
    if (roleId === readerRole.id) {
      setHostRoles((current) => ({ ...current, [personId]: roleId }));
    } else {
      setHostRoles((current) =>
        Object.fromEntries(
          Object.entries(current).filter(([id]) => id !== personId),
        ),
      );
      session.account.setRole(
        namespaceId,
        personId,
        roleId === "admin" ? "Admin" : "Member",
      );
    }
    return Promise.resolve({ applied: true, preview: [], hostLines: [] });
  };
  function renderFrame(body: ReactNode, headerAction?: ReactNode) {
    return (
      <SettingsFrame
        {...mountedFrame}
        namespace={
          organization
            ? {
                ...mountedFrame.namespace,
                name: organization.name,
                initial: organization.initial,
              }
            : mountedFrame.namespace
        }
        settingsNavItems={settingsNavItems ?? mountedFrame.settingsNavItems}
        viewer={person(viewerId) ?? mountedFrame.viewer}
        settingsNamespace={
          scope
            ? mountedFrame.settingsNamespace
            : storyFrameNamespaceSettings(
                {
                  ...sharedFrame,
                  viewer: person(viewerId) ?? mountedFrame.viewer,
                },
                { session },
              )
        }
        initialIndex={state === "settings-index" ? "namespace" : undefined}
        title="Members"
        width="list"
        headerAction={headerAction}
        hideHeading={phone && Boolean(current)}
        screen="members"
        composition="organization"
      >
        {receipt && (
          <Notice role="status" tone="success">
            {receipt}
          </Notice>
        )}
        {body}
      </SettingsFrame>
    );
  }
  if (demoState === "loading")
    return renderFrame(<AddressStateView state="loading" />);
  if (demoState === "not-found" || demoState === "no-access")
    return renderFrame(
      <AddressStateView
        state={demoState === "not-found" ? "unknown" : "no-access"}
        phone={phone}
        onBack={retry}
      />,
    );
  if (offline)
    return renderFrame(
      <AddressStateView state="offline" phone={phone} onRetry={retry} />,
    );
  return (
    <OrgRosterView
      namespace={namespace}
      released={released}
      roles={orgRoles}
      viewerId={viewerId}
      members={visible.slice((page - 1) * pageSize, page * pageSize)}
      phone={phone}
      filters={filters}
      onFiltersChange={(next) => {
        setFilters(next);
        setPage(1);
      }}
      page={{ number: page, size: pageSize, total: visible.length }}
      onPageChange={setPage}
      selectedMemberId={selected}
      onNavigate={mountedFrame.onNavigate}
      availability={listAvailability}
      onRetry={retry}
      membersHeader={membersHeader}
      membersAction={membersAction}
      membersWaiting={membersWaiting}
      renderFrame={renderFrame}
      hostOrdered={hostOrdered}
      activePeopleCount={records.filter(({ removed_at }) => !removed_at).length}
      activeAgentsCount={
        admin
          ? records.reduce((count, member) => count + member.agents, 0)
          : undefined
      }
      memberRowEnd={memberRowEnd}
      membersFooter={membersFooter}
    >
      {current && (
        <PersonRecordView
          namespace={namespace}
          released={released}
          viewerId={viewerId}
          roles={orgRoles}
          member={current}
          phone={phone}
          availability={recordAvailability}
          initialOperation={
            resumedPreview
              ? {
                  kind: "role",
                  intent: {
                    kind: "role",
                    from: memberRole(current, orgRoles),
                    to: readerRole.id,
                  },
                  option: readerRole,
                  change: readerChange(false),
                  impact: roleImpact(current, readerChange(false)),
                  previewChanged: true,
                  confirm: async () => {
                    const receipt = await hostChangeRole(
                      { namespaceId: namespace.id, personId: current.id },
                      readerRole.id,
                      true,
                    );
                    if ("refusal" in receipt) return receipt;
                    return receipt.applied
                      ? { role: readerRole.id }
                      : { preview: receipt };
                  },
                }
              : sampleOperation(state, current, removalImpact(current))
          }
          onRetry={retry}
          canManage={canManage}
          canReadRegistry={admin}
          onNavigate={mountedFrame.onNavigate}
          roleChange={
            offersHostRole
              ? {
                  core: coreRoleChange,
                  host: hostChangeRole,
                }
              : { core: coreRoleChange }
          }
          removal={{
            preview: (target) => {
              const row = targetRecord(target);
              return Promise.resolve(
                (canManage || target.personId === viewerId) && row
                  ? removalImpact(row)
                  : {
                      refusal: "This member is no longer available to remove.",
                    },
              );
            },
            confirm: (target) => {
              if (
                (!canManage && target.personId !== viewerId) ||
                !targetRecord(target)
              )
                return Promise.resolve({
                  refusal: "This member is no longer available to remove.",
                });
              session.account.setRole(
                target.namespaceId,
                target.personId,
                null,
              );
              return Promise.resolve({ outcome: "done" });
            },
          }}
        />
      )}
    </OrgRosterView>
  );
}
