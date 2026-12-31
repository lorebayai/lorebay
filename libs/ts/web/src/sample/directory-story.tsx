"use client";
import { matchRoute, routePath } from "../routes";

import { requiredFixture } from "./required-fixture";
import { FrameSpaceScope, type AppFrameProps } from "../shell/app-frame";
import { AddressStateView } from "../shell/not-found/address-state-view";
import { SampleAppFrame } from "./frame-search";
import { slugFromSpaceHref } from "../views/spaces/space-address";
import {
  OrgSpacesView,
  type DirectoryDialogState,
  type OrgSpacesViewProps,
  type SpaceFilter,
} from "../views/spaces/spaces/org-spaces/org-spaces-view";
import type { SpaceDraft } from "../views/spaces/spaces/create-a-space/create-a-space-view";
import type { DirectorySpace } from "@lorebay/ui/space-card";
import type {
  GoalHealth,
  GoalListGoal,
} from "../views/spaces/goals/goals-list/goals-list-model";
import { member, person, world } from "@lorebay/ui/story-data";
import { useEffect, useState } from "react";
import { crewRequestDelta } from "./crew-request-session";
import { sampleCounts, sharedFrame } from "./frame";
import {
  currentSpaceAccess,
  spaceLead,
  taskAfterAnswers,
  taskAfterMemberChange,
  taskWaitingDelta,
  useMemberSession,
  type MemberSession,
  type SpaceAccess,
} from "./space-access";
import { listTaskFixtures, taskWithRecordedVerdict } from "./space-tasks";
import { GoalsListStory } from "./goals-list-story";
import { listGoalFixtures } from "./space-goals";
import {
  SpaceStoryLinks,
  useRoutedSpaceFrame,
  signedInCanCreateSpace,
  useSpaceStoryReader,
  type SpaceStoryContext,
} from "./space-story-route";
import {
  afterJoining,
  directoryHref,
  initialSpaces,
  orgName,
  orgPath,
} from "./spaces";

const healthMarks: Record<GoalHealth, DirectorySpace["goals"][number]> = {
  "Off track": "off-track",
  "Blocked goal": "blocked",
  "At risk": "at-risk",
  "Update missing": "update-missing",
  "On track": "on-track",
  Proposed: "proposed",
};

function goalMark(goal?: GoalListGoal) {
  return goal?.health && !goal.finished ? healthMarks[goal.health] : undefined;
}
const aliases: Readonly<Record<string, string>> = {
  filtered: "search",
  join: "open-space",
  phone: "default",
};

const joinRefused = (name: string) =>
  ({
    kind: "refused",
    message: `${name} is archived; nothing can be written there.`,
  }) as const;
const joinStates: Readonly<Record<string, OrgSpacesViewProps["joins"]>> = {
  "join-pending": { "company-handbook": { kind: "pending" } },
  "join-refused": { "company-handbook": joinRefused("Company handbook") },
  "open-space-refused": {
    "company-handbook": joinRefused("Company handbook"),
  },
  "owner-join-refused": {
    "commercial-planning": joinRefused("Commercial planning"),
  },
};

const receipts: Readonly<Partial<Record<string, string>>> = {
  joined: "You joined Company handbook.",
  "left-crew": "You left Crew launch.",
};

function initialDialog(state: string): DirectoryDialogState | undefined {
  switch (state) {
    case "open-space":
    case "open-space-refused":
      return { kind: "space", id: "company-handbook" };
    case "archive-detail":
      return { kind: "space", id: "field-pilot" };
    case "owner-join":
    case "owner-join-refused":
      return { kind: "owner", id: "commercial-planning" };
    case "create-personal":
    case "create":
    case "creating":
    case "address-taken":
    case "address-taken-elsewhere":
      return { kind: "create" };
  }
}

function availability(state: string): OrgSpacesViewProps["state"] {
  switch (state) {
    case "not-found":
      return "unknown";
    case "no-access":
      return "no-access";
    case "offline":
    case "offline-empty":
    case "loading":
    case "error":
      return state;
    default:
      return "ready";
  }
}

export function DirectoryStory({
  state: requestedState,
  phone = false,

  access: incomingAccess,
  memberSession,
  routedSpace,
  routedPopulation,
  onRoutedNavigate,
  onRoutedJoin,
  emptyNamespace,
  privateSpaceReach,
}: {
  state: string;
  phone?: boolean;
  privateSpaceReach?: string;

  access?: SpaceAccess;
  memberSession?: MemberSession;
  routedSpace?: SpaceStoryContext;
  routedPopulation?: Readonly<
    Record<
      string,
      { people: number; agents: number; faces: string[] } | null | undefined
    >
  >;
  onRoutedNavigate?: (href: string) => void;
  onRoutedJoin?: (spaceId: string, role: SpaceAccess["role"]) => void;
  emptyNamespace?: Pick<
    AppFrameProps,
    "accountLinks" | "searchGroups" | "namespace"
  >;
}) {
  const state = aliases[requestedState] ?? requestedState;
  const routedFrame = useRoutedSpaceFrame();
  const signedIn = useSpaceStoryReader()?.signedIn;
  const [spaces, setSpaces] = useState(() =>
    initialSpaces(state, state === "worst-case" || state === "text-200"),
  );
  const [status, setStatus] = useState(() =>
    incomingAccess?.availability === "offline"
      ? "offline"
      : availability(state),
  );
  const [filter, setFilter] = useState<SpaceFilter>(
    state === "open" || state === "private" || state === "archived"
      ? state
      : state === "archive-detail"
        ? "archived"
        : "all",
  );
  const [query, setQuery] = useState(
    state === "search" ? "research" : state === "no-match" ? "maintenance" : "",
  );
  const [page, setPage] = useState(0);
  const [morePage, setMorePage] = useState(0);
  const [dialog, setDialog] = useState(() => initialDialog(state));
  const [receipt, setReceipt] = useState(receipts[state]);
  const [shortcuts, setShortcuts] = useState(true);
  const [location, setLocation] = useState<string>();
  const [createdHrefs, setCreatedHrefs] = useState<ReadonlyMap<string, string>>(
    () => new Map(),
  );
  const ownerFixture = [
    "owner",
    "owner-join",
    "owner-join-refused",
    "archive-detail",
  ].includes(state);
  const served =
    state === "served" ||
    state === "creating" ||
    state === "address-taken-elsewhere" ||
    state === "loading";
  const ownSession = useMemberSession();
  const session = memberSession ?? ownSession;
  const joins = Object.fromEntries(
    Object.entries(joinStates[state] ?? {}).filter(
      ([id]) => !spaces.some((space) => space.id === id && space.joined),
    ),
  );
  const [joinedRoles, setJoinedRoles] = useState<
    Partial<Record<string, SpaceAccess["role"]>>
  >({});
  const offline = status === "offline" || status === "offline-empty";
  const held =
    state === "read-only" || incomingAccess?.availability === "read-only";
  const id =
    incomingAccess?.id ??
    (state === "viewer" ? "dana" : ownerFixture ? "jordan" : "elena");
  const directoryAccess = currentSpaceAccess(
    {
      organizationCeiling: incomingAccess?.organizationCeiling,
      id,
      role: incomingAccess?.role ?? (state === "viewer" ? "Viewer" : "Owner"),
      availability: offline ? "offline" : held ? "read-only" : "ready",
    },
    session,
  );
  const viewer =
    signedIn?.viewer ??
    (id === world.me.personal ? world.me : requiredFixture(person(id), id));
  const personal = state === "create-personal";
  const createNamespace = personal ? "/" + id : orgPath;
  const orgRole = signedIn ? signedIn.organizationRole : member(id)?.role;
  const lacksOrgAccess = !emptyNamespace && Boolean(signedIn) && !orgRole;
  const owner = ownerFixture && orgRole === "Admin";
  const canCreate =
    !held &&
    (signedIn
      ? signedInCanCreateSpace(signedIn)
      : orgRole === "Admin" || orgRole === "Member") &&
    !["cannot-create", "empty-member", "viewer"].includes(state);
  const departedCrew = session.state?.rows.some(
    (row) => row.id === id && Boolean(row.left),
  );
  function accessFor(space: DirectorySpace): SpaceAccess {
    return {
      ...directoryAccess,
      availability: space.archived ? "read-only" : directoryAccess.availability,
      role:
        joinedRoles[space.id] ??
        (space.id === "crew"
          ? directoryAccess.role
          : directoryAccess.role === "Viewer"
            ? "Viewer"
            : createdHrefs.has(space.id) || ownerFixture
              ? "Owner"
              : "Contributor"),
    };
  }
  const taskSources = listTaskFixtures("default");
  const waitingDelta =
    taskWaitingDelta(
      taskSources,
      taskSources.map((task) =>
        taskAfterMemberChange(
          taskAfterAnswers(
            taskWithRecordedVerdict(task, session.state?.results, {
              name: viewer.name,
              role: directoryAccess.role,
              writable: false,
            }),
            session.state,
          ),
          session.state,
        ),
      ),
      viewer.name,
    ) + crewRequestDelta(directoryAccess.id, session.state?.crewRequests);
  const waits =
    viewer.name === world.me.name
      ? undefined
      : taskSources.filter(({ waiter }) => waiter === viewer.name).length;
  const base = sharedFrame;
  function currentGoals(
    space: Pick<DirectorySpace, "id" | "goals" | "goalCount">,
    href: string,
  ) {
    const scope = href;
    const collection = session.findings.collection(space.id);
    const baseline = listGoalFixtures("default", false, space.id, viewer.name);
    const supported = scope === `${orgPath}/${space.id}` ? baseline : [];
    const records =
      collection?.goals ??
      (space.id === "crew" ? session.state?.goalRecords : undefined) ??
      supported;
    const authored = new Map(records.map((goal) => [goal.href, goal]));
    const authoredSeeds = new Set(
      collection?.initialGoals.map((goal) => goal.href),
    );
    const marks = [...space.goals];
    const added: Array<DirectorySpace["goals"][number]> = [];
    let total = space.goalCount ?? space.goals.length;
    for (const base of supported) {
      const current =
        authored.get(base.href) ??
        (authoredSeeds.has(base.href) ? undefined : base);
      const before = goalMark(base);
      const live = session.findings.read(current);
      const next = goalMark(live);
      if (base.finished && live && !live.finished) {
        total += 1;
        if (next) added.push(next);
        continue;
      }
      if (before === undefined || before === next) continue;
      const index = marks.indexOf(before);
      if (index < 0) continue;
      marks.splice(index, 1);
      if (!live || live.finished) total -= 1;
      if (next) added.push(next);
    }
    if (collection) {
      for (const goal of collection.goals) {
        if (authoredSeeds.has(goal.href)) continue;
        const live = session.findings.read(goal);
        if (!live || live.finished) continue;
        total += 1;
        const mark = goalMark(live);
        if (mark) added.push(mark);
      }
    }
    const goals = [...marks, ...added];
    return { goals, goalCount: total === goals.length ? undefined : total };
  }
  const partner = routedPopulation?.["partner-launch"];
  const list = partner
    ? [
        ...spaces,
        {
          id: "partner-launch",
          name: "Partner launch",
          icon: "tag",
          tint: 1 as const,
          visibility: "Open" as const,
          joined: true,
          people: partner.people,
          agents: partner.agents,
          goals: [],
          faces: partner.faces,
          entries: 0,
          changed: false,
          waiting: 0,
        },
      ]
    : spaces;
  const rows: DirectorySpace[] = list
    .filter(
      ({ id }) =>
        !lacksOrgAccess &&
        routedPopulation?.[id] !== null &&
        (id !== "crew" || !routedSpace?.deleted),
    )
    .map((space) => {
      const current = space.id === "crew" ? routedSpace : undefined;
      const href =
        createdHrefs.get(space.id) ?? directoryHref(current?.slug ?? space.id);
      return {
        ...space,
        ...currentGoals(space, href),
        ...(current && {
          name: current.name,
          about: current.about,
          icon: current.icon ?? space.icon,
          tint:
            current.color === "Sand"
              ? (2 as const)
              : current.color === "Clay"
                ? (3 as const)
                : current.color === "Teal"
                  ? (1 as const)
                  : space.tint,
          archived: current.archived ? current.archive : undefined,
          agents: current.connectedAgents.length,
        }),
        ...routedPopulation?.[space.id],
        joined: signedIn
          ? Boolean(
              joinedRoles[space.id] ||
              createdHrefs.has(space.id) ||
              routedFrame?.spaces.some(({ id }) => id === space.id),
            )
          : space.id === "crew" && departedCrew && !joinedRoles.crew
            ? false
            : space.joined,
        waiting: routedFrame
          ? (routedFrame.spaces.find(({ id }) => id === space.id)?.waiting ?? 0)
          : space.waiting,
        changed: routedFrame
          ? (routedFrame.spaces.find(({ id }) => id === space.id)?.changed ??
            false)
          : space.changed,
        ...(served && {
          icon: "layers",
          tint: 1 as const,
          visibility: "Open" as const,
          goals: [],
          goalCount: undefined,
          faces: undefined,
          changed: false,
        }),
        href,
      };
    });
  const frameSpaces = rows
    .filter(({ joined, archived }) => joined && !archived)
    .map((space) => ({
      ...space,
      lead:
        routedFrame?.spaces.find(({ id }) => id === space.id)?.lead ??
        spaceLead(accessFor(space)),
      waiting: routedFrame
        ? space.waiting
        : space.id === "crew"
          ? waitingDelta
            ? Math.max(0, (waits ?? space.waiting) + waitingDelta)
            : (waits ?? space.waiting)
          : waits === undefined
            ? space.waiting
            : 0,
    }));

  useEffect(() => {
    if (state !== "text-200") return;
    const root = document.documentElement;
    const prior = root.style.fontSize;
    root.style.fontSize = "200%";
    return () => {
      root.style.fontSize = prior;
    };
  }, [state]);

  function resetList() {
    setQuery("");
    setFilter("all");
    setPage(0);
    setMorePage(0);
  }

  function navigate(href: string) {
    if (href === orgPath && !emptyNamespace) {
      setDialog(undefined);
      setLocation(undefined);
      return;
    }
    const next = rows.find((space) => space.href === href);
    if (
      next?.joined &&
      onRoutedNavigate &&
      (!signedIn || routedPopulation?.[next.id])
    ) {
      onRoutedNavigate(href);
      return;
    }
    if (
      !next &&
      (signedIn || emptyNamespace) &&
      onRoutedNavigate &&
      href.startsWith("/")
    ) {
      onRoutedNavigate(href);
      return;
    }
    if (next && !next.joined) setDialog({ kind: "space", id: next.id });
    else {
      setDialog(undefined);
      setLocation(href);
    }
  }

  function join(space: DirectorySpace) {
    if (
      offline ||
      held ||
      lacksOrgAccess ||
      (space.visibility === "Private" && !owner)
    )
      return;
    const role =
      space.visibility === "Private"
        ? "Owner"
        : directoryAccess.role === "Viewer"
          ? "Viewer"
          : "Contributor";
    setJoinedRoles((previous) => ({ ...previous, [space.id]: role }));
    if (routedPopulation?.[space.id]) onRoutedJoin?.(space.id, role);
    if (!onRoutedJoin && space.id === "crew" && departedCrew) {
      session.update(
        (prior) =>
          prior && {
            ...prior,
            rows: prior.rows.map((row) =>
              row.id === id ? { ...row, role, left: undefined } : row,
            ),
          },
      );
    }
    const joined = afterJoining(space, viewer.name);
    setSpaces((items) =>
      items.map((item) => (item.id === joined.id ? joined : item)),
    );
    setDialog(undefined);
    if (space.visibility === "Private") setLocation(space.href);
    else setReceipt(`You joined ${space.name}.`);
    resetList();
  }

  function restore(space: DirectorySpace) {
    if (offline || held || !owner) return;
    setSpaces((items) =>
      items.map((item) =>
        item.id === space.id ? { ...item, archived: undefined } : item,
      ),
    );
    setDialog(undefined);
    setReceipt(`${space.name} is active again.`);
    resetList();
  }

  function create({ slug, name, visibility }: SpaceDraft) {
    const address = directoryHref(slug, createNamespace);
    const spaceId = personal ? createNamespace + "/" + slug : slug;
    if (!canCreate || offline || addressUnavailable(slug)) return;
    setSpaces((items) => [
      {
        id: spaceId,
        name,
        visibility,
        joined: true,
        icon: "flag",
        tint: 1,
        people: 1,
        agents: 0,
        goals: [],
        faces: [viewer.name],
        entries: 0,
        waiting: 0,
        changed: false,
      },
      ...items,
    ]);
    setReceipt(`You created ${name}.`);
    setDialog(undefined);
    setCreatedHrefs((items) => new Map(items).set(spaceId, address));
    setLocation(address);
    resetList();
  }

  const takenSlugs = new Set(
    rows.flatMap((row) => {
      const slug = slugFromSpaceHref(row.href);
      return slug ? [slug] : [];
    }),
  );

  function addressUnavailable(slug: string) {
    return slug === "settings" || takenSlugs.has(slug);
  }

  const createState = canCreate
    ? {
        personal,
        showVisibility: !served,
        pending: state === "creating",
        refusal:
          state === "address-taken-elsewhere"
            ? {
                draft: {
                  name: "Field planning",
                  slug: "field-planning",
                  visibility: "Open" as const,
                },
                field: "slug" as const,
                suggestion: "field-planning-2",
                message: `Taken in ${emptyNamespace?.namespace.name ?? orgName}. Try field-planning-2.`,
              }
            : undefined,
        initialName:
          state === "address-taken"
            ? "Crew launch"
            : state === "address-taken-elsewhere"
              ? "Field planning"
              : state === "create" || state === "creating"
                ? "Partner rollout"
                : state === "create-personal"
                  ? "Launch notes"
                  : undefined,
        initialAddress: state === "address-taken" ? "crew" : undefined,
        takenSlugs,
      }
    : undefined;
  const destination = rows.find(
    ({ joined, href }) => joined && href === location,
  );
  const active =
    destination &&
    (frameSpaces.find(({ id }) => id === destination.id) ?? {
      ...destination,
      lead: spaceLead(accessFor(destination)),
    });
  const shellViewer = { ...viewer };
  function exitDestination() {
    setLocation(undefined);
  }
  if (active) {
    return (
      <FrameSpaceScope.Provider value={active}>
        <GoalsListStory
          key={active.id}

          phone={phone}
          state={createdHrefs.has(active.id) ? "empty" : "default"}
          spaceFixture={active}
          shell={{
            viewer: shellViewer,
            spaces: frameSpaces,
            access: accessFor(active),
            memberSession: session,
          }}
          onExit={exitDestination}
        />
      </FrameSpaceScope.Provider>
    );
  }
  const directory = (
    <SampleAppFrame
      {...base}
      {...emptyNamespace}
      area="spaces"
      spaceId={undefined}
      section={undefined}
      title={undefined}
      breadcrumb={undefined}
      initialPanel={state === "joined-switcher" ? "spaces" : undefined}
      hideDesktopHeader
      scrollPhoneWorkspace
      viewer={routedFrame?.viewer ?? shellViewer}
      spaces={frameSpaces}
      counts={
        routedFrame?.counts ??
        sampleCounts(
          frameSpaces.reduce((total, { waiting }) => total + waiting, 0),
          frameSpaces,
        )
      }
      searchGroups={
        emptyNamespace?.searchGroups ??
        (signedIn
          ? (routedFrame?.searchGroups ?? [])
          : [
              {
                id: "spaces",
                label: "Spaces",
                items: rows.map(({ id, name }) => ({ id, title: name })),
              },
            ])
      }
      onSearchSelect={({ id }) => {
        if (signedIn && id.startsWith("/")) {
          onRoutedNavigate?.(id);
          return;
        }
        const selected = rows.find((space) => space.id === id);
        if (selected) navigate(selected.href);
      }}
      onNavigate={navigate}
      onCreateSpace={
        canCreate && status !== "loading"
          ? () => {
              setDialog({ kind: "create" });
            }
          : undefined
      }
      createSpaceDisabled={offline}
      onSignOut={() => {
        navigate(routePath("sign_in"));
      }}
      singleKeyShortcuts={shortcuts}
      onSingleKeyShortcutsChange={setShortcuts}
    >
      {lacksOrgAccess ? (
        <AddressStateView
          state="no-access"
          phone={phone}
          backLabel="Go to the Inbox"
          onBack={() => {
            onRoutedNavigate?.(routePath("inbox"));
          }}
        />
      ) : (
        <OrgSpacesView
          organization={emptyNamespace?.namespace.name ?? orgName}
          namespace={
            matchRoute(createNamespace)?.params.namespace ?? world.org.slug
          }
          viewerId={world.me.person}
          navigation={{
            namespace:
              matchRoute(createNamespace)?.params.namespace ?? world.org.slug,
            spaces: [
              ...frameSpaces,
              ...rows.filter((space) => space.joined && space.archived),
            ],
            permissions: new Set(["read_tenant", "read_content"]),
            released: base.released,
            onNavigate: navigate,
          }}
          phone={phone}
          spaces={rows}
          state={status}
          query={query}
          filter={filter}
          showVisibility={!served}
          page={page}
          morePage={morePage}
          joins={joins}
          dialog={dialog}
          canJoin={served ? false : !held}
          canJoinAsOwner={served ? false : owner}
          privateSpaceReach={privateSpaceReach}
          restorable={
            served || !owner || held
              ? undefined
              : new Set(
                  rows
                    .filter((space) => space.joined && space.archived)
                    .map(({ id }) => id),
                )
          }
          showArchivedFilter={!served}
          create={createState}
          receipt={receipt}
          onQuery={setQuery}
          onFilter={setFilter}
          onPage={setPage}
          onMorePage={setMorePage}
          onDialog={setDialog}
          backHref={state === "loading" ? undefined : orgPath}
          onRetry={() => {
            if (incomingAccess?.availability === "offline") return;
            setStatus("ready");
            if (status === "loading")
              setSpaces(initialSpaces("default", false));
          }}
          onJoin={join}
          onRestore={restore}
          onCreate={create}
        />
      )}
    </SampleAppFrame>
  );
  return <SpaceStoryLinks navigate={navigate}>{directory}</SpaceStoryLinks>;
}
