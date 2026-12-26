"use client";

import { routePath } from "../routes";
import { sampleNavigation } from "./frame";

import { sampleCounts } from "./frame";

import { withStoryPins } from "./story-pin-controls";
import type { Task } from "../views/spaces/tasks/tasks-list/tasks-list-model";

import {
  SpaceStoryLinks,
  SpaceStoryDestination,
  useSpaceStoryNavigation,
  useSpaceStorySession,
} from "./space-story-route";
import { DirectoryStory } from "./directory-story";
import {
  contentWritable,
  currentSpaceAccess,
  goalAfterMemberChange,
  goalOwnershipOffer,
  goalOwnershipCandidates,
  offerGoalOwnership,
  recordGoalMembershipEffects,
  spaceLead,
  useMemberSession,
  type MemberSession,
  type SpaceAccess,
} from "./space-access";
import { useSpaceMenu } from "./space-menu";

import { requiredFixture } from "./required-fixture";

import {
  GoalsListView,
  type GoalListAddress,
  type GoalListDialog,
  type GoalsListViewProps,
} from "../views/spaces/goals/goals-list/goals-list-view";
import {
  hasAchievementBasis,
  type GoalListGoal,
  type GoalListRequest,
} from "../views/spaces/goals/goals-list/goals-list-model";
import type { GoalSetupDraft } from "../views/spaces/goals/new-goal/goal-setup-view";
import type { GoalCheck } from "../views/spaces/goals/goal-page/goal-model";
import type { CheckFinding } from "../views/spaces/goals/check-this/check-this-view";
import { type AppFrameProps, type FrameSpace } from "../shell/app-frame";
import { SampleAppFrame } from "./frame-search";
import { world } from "@lorebay/ui/story-data";
import { ArchiveCredit, type DirectorySpace } from "@lorebay/ui/space-card";
import { useState } from "react";
import {
  crewRequestDelta,
  goalWithCrewPayment,
  recordCrewPayment,
} from "./crew-request-session";
import { adjustTaskWaiting, sharedFrame, spaceReaderFrame } from "./frame";
import { GoalStory } from "./goal-story";
import {
  applyCheckFinding,
  approvedProposalChecks,
  GoalTermsOwner,
  goalRecordChanges,
  goalWithRecordAction,
  type GoalRecordAction,
  goalWithCheck,
  goalStateKey,
  goalWithTerms,
  type SavedGoalTerms,
} from "./goal-findings";
import { crewProposals } from "./goal-proposals";
import { listGoalFixtures, reservedGoalKeys } from "./space-goals";
import { orgPath } from "./spaces";

const inspect: Record<string, string> = {
  panel: "G-1",
  "read-only": "G-1",
  payment: "G-1",
  "decline-payment": "G-1",
  "new-unpursued": "G-301",
  "viewer-unpursued": "G-301",
  "passed-to": "G-16",
  "goal-update": "G-1",
  "goal-results": "G-1",
  "pricing-checks": "G-4",
  "offline-waiting": "G-1",
};

function status(state: string): GoalsListViewProps["state"] {
  switch (state) {
    case "not-found":
      return "unknown";
    case "no-access":
      return "no-access";
    case "offline-waiting":
      return "offline";
    case "offline":
    case "loading":
    case "error":
    case "offline-empty":
      return state;
    default:
      return "ready";
  }
}

function GoalsListScenario({
  state,

  phone = false,
  spaceFixture,
  nearestDeadline,
  addressedGoalKey,
  shell,
  onExit,
}: {
  state: string;

  phone?: boolean;
  spaceFixture?: FrameSpace;
  nearestDeadline?: boolean;
  addressedGoalKey?: string;
  shell?: {
    viewer: AppFrameProps["viewer"];
    spaces: readonly FrameSpace[];
    counts?: typeof sharedFrame.counts;
    access: SpaceAccess;
    memberSession: MemberSession;
    tasks?: readonly Task[];
  };
  onExit?: () => void;
}) {
  const viewerFixture =
    state === "empty-viewer" || state === "viewer-unpursued";
  const base = sharedFrame;
  const actor = viewerFixture
    ? world.people.find(({ id }) => id === "dana")
    : undefined;
  const frameViewer =
    shell?.viewer ??
    (actor && {
      ...base.viewer,
      name: actor.name,
      email: actor.email,
      initial: actor.initial,
    }) ??
    base.viewer;
  const reader = frameViewer.name;
  const ownSession = useMemberSession();
  const session = shell?.memberSession ?? ownSession;
  const [availability, setAvailability] = useState(() =>
    shell?.access.availability === "offline" ? "offline" : status(state),
  );
  const access = currentSpaceAccess(
    {
      organizationCeiling: shell?.access.organizationCeiling,
      id: shell?.access.id ?? actor?.id ?? "elena",
      role: shell?.access.role ?? (viewerFixture ? "Viewer" : "Owner"),
      availability:
        availability === "offline" || availability === "offline-empty"
          ? "offline"
          : state === "read-only" || shell?.access.availability === "read-only"
            ? "read-only"
            : "ready",
    },
    shell || !spaceFixture || spaceFixture.id === "crew" ? session : undefined,
  );
  const canWrite = contentWritable(access);
  const space =
    spaceFixture ??
    requiredFixture(
      world.spaces.find(({ id }) => id === "crew"),
      "Crew launch",
    );
  const spaceHref = spaceFixture ? spaceFixture.href : orgPath + "/" + space.id;
  const [initialGoalState] = useState(() => {
    const resumed =
      state === "default" && shell?.memberSession ? session.state : undefined;
    const terms: ReadonlyMap<string, SavedGoalTerms> = new Map(
      resumed?.goalTerms,
    );
    return {
      goals: resumed?.goalRecords
        ? [...resumed.goalRecords]
        : listGoalFixtures(
            state,
            canWrite,
            spaceFixture?.id,
            reader,
            access.id,
          ),
      terms,
      nextAchievement: resumed?.nextGoalAchievement ?? 1,
    };
  });
  const {
    goals: savedGoals,
    terms,
    nextAchievement,
  } = session.findings.collection(space.id) ?? initialGoalState;
  function setGoalState(
    change: (current: typeof initialGoalState) => typeof initialGoalState,
  ) {
    session.findings.changeCollection(space.id, initialGoalState, change);
  }
  function setGoals(update: (previous: GoalListGoal[]) => GoalListGoal[]) {
    setGoalState((previous) => ({
      ...previous,
      goals: update(previous.goals),
    }));
  }
  function saveTerms(goalId: string, draft: SavedGoalTerms) {
    if (!canWrite || availability !== "ready") return;
    const record = savedGoals.find((goal) => goal.id === goalId);
    if (!record) return;
    session.findings.change(
      record,
      (current, previous) =>
        !current.finished && projectGoal(current).ownerId === access.id
          ? goalWithTerms(
              current,
              draft,
              previous ?? terms.get(goalStateKey(record)),
            )
          : current,
      draft,
    );
  }
  const crew = !spaceFixture || spaceFixture.id === "crew";
  const crewRequests = crew ? session.state?.crewRequests : undefined;
  function projectGoal(goal: GoalListGoal) {
    const current =
      crew || shell
        ? goalAfterMemberChange(goal, session.state, reader, access.id)
        : goal;
    return crew ? goalWithCrewPayment(current, access, crewRequests) : current;
  }
  const currentTerms = new Map([...terms, ...session.findings.terms]);
  const recordedGoals = savedGoals.map(
    (goal) => session.findings.read(goal) ?? goal,
  );
  function effectiveGoal(goal: GoalListGoal) {
    return projectGoal(session.findings.read(goal) ?? goal);
  }
  const goals = savedGoals.map(effectiveGoal);
  function actOnGoal(goalId: string, action: GoalRecordAction) {
    if (!canWrite || availability !== "ready") return;
    const record = savedGoals.find((goal) => goal.id === goalId);
    if (!record) return;
    const current = effectiveGoal(record);
    recordGoalMembershipEffects(
      session,
      access,
      current,
      goalWithRecordAction(current, action, reader, access.id),
      shell?.tasks,
    );
    session.findings.change(record, (raw) => {
      const current = projectGoal(raw);
      const next = goalWithRecordAction(current, action, reader, access.id);
      return next === current
        ? raw
        : { ...raw, ...goalRecordChanges(current, next) };
    });
  }
  const [address, setAddress] = useState<GoalListAddress>(() => ({
    query: state === "no-match" ? "Renewals" : "",
    filters: {
      ...(state === "filtered" ? { owner: [access.id] } : {}),
      ...(state === "finished" ? { view: ["Finished"] } : {}),
    },
    sort: nearestDeadline ? "Nearest deadline" : "Worst first",
    page: 0,
    ...(state === "timeline"
      ? { mode: "timeline" }
      : {
          record:
            addressedGoalKey ??
            inspect[state] ??
            (!phone &&
            ([
              "default",
              "filtered",
              "all-health",
              "worst-case",
              "offline",
            ].includes(state) ||
              state.startsWith("create"))
              ? goals[0]?.key
              : undefined),
        }),
  }));
  const [dialog, setDialog] = useState<GoalListDialog | undefined>(() =>
    state.startsWith("create")
      ? { kind: "create" }
      : state === "payment" || state === "decline-payment"
        ? { kind: "request" }
        : undefined,
  );
  const [openGoal, setOpenGoal] = useState<GoalListGoal | undefined>(
    () => undefined,
  );
  const [backAtSpaces, setBackAtSpaces] = useState(false);
  const [destination, navigate] = useSpaceStoryNavigation();
  const recordSession = useSpaceStorySession();
  const [notice, setNotice] = useState<string>();
  const [shortcuts, setShortcuts] = useState(true);
  const unavailable =
    availability === "unknown" || availability === "no-access";
  const archived = spaceFixture as (FrameSpace & DirectorySpace) | undefined;
  const readerFrame = actor
    ? spaceReaderFrame(base, { space: space.id, lead: false, waiting: 0 })
    : undefined;

  const goalFrame = adjustTaskWaiting(
    {
      spaces: (
        shell?.spaces ??
        (spaceFixture
          ? [spaceFixture, ...base.spaces]
          : (readerFrame?.spaces ?? base.spaces))
      ).map((item) =>
        item.id === space.id ? { ...item, lead: spaceLead(access) } : item,
      ),
      counts: shell
        ? (shell.counts ??
          sampleCounts(
            shell.spaces.reduce((total, item) => total + item.waiting, 0),
            shell.spaces,
          ))
        : (readerFrame?.counts ?? base.counts),
    },
    space.id,
    crew && !shell ? crewRequestDelta(access.id, crewRequests) : 0,
  );

  const spaceMenu = useSpaceMenu({
    phone,
    spaceId: space.id,
    spaceName: space.name,

    access,
    session,
    visible: !unavailable && availability !== "loading",
    goalSnapshot: crew
      ? {
          goalRecords: recordedGoals,
          goalTerms: currentTerms,
          nextGoalAchievement: nextAchievement,
        }
      : undefined,
    navigate: (href) => {
      navigate(href);
    },
  });

  function create(draft: GoalSetupDraft) {
    const reserved = reservedGoalKeys(space.id);
    let next = 301;
    while (
      reserved.has(`G-${String(next)}`) ||
      goals.some(({ key }) => key === `G-${String(next)}`)
    )
      next++;
    const key = `G-${String(next)}`;
    const { name, offer, ...terms } = draft;
    const offeredName = offer
      ? world.people.find(({ id }) => id === offer)?.name
      : undefined;
    const goal: GoalListGoal = {
      ...terms,
      checks: terms.checks.map((check) => ({
        ...check,
        canCheck: true,
        mayDecide: !check.decider || check.decider === reader,
      })),
      id: `created-${space.id}-${String(next)}-${String(goals.length)}`,
      key,
      spaceId: space.id,
      ownerId: access.id,
      href: routePath("goal", {
        namespace: world.org.slug,
        space: space.id,
        key,
      }),
      title: name,
      owner: reader,
      reason: "New · no agent yet",
      prompt: {
        label: "Copy a prompt for Lark",
        text: `Work on ${key} in ${space.id}:\nlorebay.example.com/g/${String(next)}`,
      },
      mayCheck: true,
      request: offer
        ? {
            id: key + "-offer",
            spaceId: space.id,
            goalKey: key,
            kind: "offer",
            asker: reader,
            askerId: access.id,
            decider: offeredName ?? offer,
            deciderId: offer,
            question: `${reader.split(" ")[0] ?? reader} asks ${offeredName ?? offer} to own ${name}`,
            minutes: 0,
            age: "now",
          }
        : undefined,
    };
    setGoals((records) => [...records, goal]);
    setDialog(undefined);
    setNotice("Goal created.");
    setAddress((value) => ({ ...value, mode: undefined, record: key }));
  }

  function recordCheck(goalKey: string, updated: GoalCheck) {
    if (!canWrite || availability !== "ready") return;
    const record = savedGoals.find(({ key }) => key === goalKey);
    if (!record) return;
    const apply = (goal: GoalListGoal) => {
      if (!goal.mayCheck || goal.finished) return goal;
      const previousCheck = goal.checks.find(({ id }) => id === updated.id);
      return previousCheck?.canCheck ? goalWithCheck(goal, updated) : goal;
    };
    const existing = effectiveGoal(record);
    const createsRequest = (before: GoalListGoal, after: GoalListGoal) =>
      before !== after &&
      updated.state === "passed" &&
      updated.by !== before.checks.find(({ id }) => id === updated.id)?.by &&
      (!after.request || after.request.kind === "confirm") &&
      hasAchievementBasis(after);
    const ticket = createsRequest(existing, apply(existing))
      ? nextAchievement
      : undefined;
    if (ticket !== undefined)
      setGoalState((previous) => ({
        ...previous,
        nextAchievement: previous.nextAchievement + 1,
      }));
    session.findings.change(record, (raw) => {
      const before = projectGoal(raw);
      const after = apply(before);
      if (after === before) return raw;
      if (ticket === undefined || !createsRequest(before, after))
        return { ...raw, ...goalRecordChanges(before, after) };
      const request: GoalListRequest = {
        id: `${after.key}-achievement-${String(ticket)}`,
        spaceId: after.spaceId,
        goalKey: after.key,
        kind: "confirm",
        asker: after.agent?.name ?? after.owner,
        askerId: after.agent?.id ?? after.ownerId,
        decider: after.owner,
        deciderId: after.ownerId,
        mayDecide: after.ownerId === access.id,
        question: `Can you confirm ${after.title} is achieved?`,
        minutes: 0,
        age: "now",
      };
      return {
        ...raw,
        ...goalRecordChanges(before, after),
        deferredReason: undefined,
        request,
        reason: `All ${String(after.checks.length)} checks pass · ${after.ownerId === access.id ? "confirm it’s achieved" : `waiting for ${after.owner} to confirm`}`,
      };
    });
  }

  function save(goal: GoalListGoal, finding: CheckFinding) {
    if (!canWrite || availability !== "ready") return;
    const current = goals.find(({ key }) => key === goal.key);
    if (!current?.mayCheck || current.finished) return;
    const check = current.checks.find(({ id }) => id === finding.checkId);
    const updated = check && applyCheckFinding(check, finding, reader);
    if (!updated) return;
    recordCheck(goal.key, updated);
    setDialog(undefined);
  }

  function decide(
    goal: GoalListGoal,
    verb: string,
    reason?: string,
  ): undefined {
    const current = goals.find(({ key }) => key === goal.key);
    const request = current?.request;
    if (
      !current ||
      !request?.mayDecide ||
      request.id !== goal.request?.id ||
      !canWrite ||
      availability !== "ready"
    )
      return;
    if (
      request.kind === "confirm" &&
      (current.owner !== reader ||
        !hasAchievementBasis(current) ||
        (verb !== "Confirmed" && (verb !== "Not yet" || !reason?.trim())))
    )
      return;
    if (crew && request.id === "R-33") {
      if (verb !== "Approved" && verb !== "Declined") return;
      recordCrewPayment(session, access, verb, reason);
      setDialog(undefined);
      setNotice(reason ? `${verb} · ${reason}` : `${verb}.`);
      return;
    }
    const accepted = ["Approved", "Confirmed", "Accepted"].includes(verb);
    const raw = savedGoals.find(({ key }) => key === goal.key);
    if (!raw) return;
    if (request.kind === "proposal" && !accepted)
      setGoals((records) => records.filter(({ key }) => key !== goal.key));
    else
      session.findings.change(raw, (record, savedTerms) => {
        const live = projectGoal(record);
        if (
          live.request?.id !== request.id ||
          !live.request.mayDecide ||
          live.finished
        )
          return record;
        if (
          request.kind === "confirm" &&
          (live.owner !== reader || !hasAchievementBasis(record))
        )
          return record;
        const settled = { ...record, request: undefined };
        if (request.kind === "confirm")
          return accepted
            ? {
                ...settled,
                health: undefined,
                finished: "Achieved",
                finishedOn: "2026-11-25",
                reason: `Achieved Nov 25 · confirmed by ${reader.split(" ")[0] ?? reader}`,
              }
            : {
                ...settled,
                reason: `Not yet · ${reason ?? "Elena deferred confirmation"}`,
                deferredReason: reason ?? "Elena deferred confirmation",
              };
        if (request.kind === "proposal")
          return {
            ...settled,
            health: undefined,
            reason: "New · no agent yet",
            checks: approvedProposalChecks(
              record.checks,
              savedTerms ?? terms.get(goalStateKey(record)),
              crewProposals.find(({ key }) => key === record.key),
            ),
          };
        if (request.kind === "offer")
          return {
            ...settled,
            owner: accepted ? reader : record.owner,
            ownerId: accepted ? access.id : record.ownerId,
            reason: "Speakers confirmed · Nov 12",
          };
        if (request.kind === "change")
          return {
            ...settled,
            due: accepted ? "Dec 21" : record.due,
            reason: accepted
              ? "Deadline extended to Dec 21"
              : "Deadline change declined",
          };
        return settled;
      });
    if (request.kind === "proposal" && !accepted)
      setAddress((value) => ({ ...value, record: undefined }));
    setDialog(undefined);
    setNotice(reason ? `${verb} · ${reason}` : `${verb}.`);
  }

  function show(goal: GoalListGoal) {
    setOpenGoal(goal);
  }
  const back = () => {
    setOpenGoal(undefined);
  };
  if (destination && !shell)
    return (
      <SpaceStoryDestination
        href={destination}

        phone={phone}
        readerState={viewerFixture ? "viewer" : "default"}
        session={recordSession}
        navigate={navigate}
        onBack={() => {
          navigate();
        }}
      />
    );
  if (backAtSpaces)
    return (
      <DirectoryStory
        state="default"

        phone={phone}
        access={access}
        memberSession={session}
      />
    );
  if (spaceMenu.route) return spaceMenu.route;
  const opened = openGoal && goals.find(({ key }) => key === openGoal.key);
  if (opened)
    return (
      <GoalTermsOwner.Provider
        value={{
          terms: currentTerms,
          offerMembers:
            crew || shell ? goalOwnershipCandidates(session, access) : [],
          save: saveTerms,
          act: actOnGoal,
          offer: (goalId, id) => {
            const current = goals.find((goal) => goal.id === goalId);
            if (
              (crew || shell) &&
              current &&
              canWrite &&
              availability === "ready"
            )
              offerGoalOwnership(session, access, current, id);
          },
        }}
      >
        <GoalStory
          recordAccess={access}
          requestMembers={session.state}
          key={opened.key}
          state={
            (state === "payment" || state === "decline-payment") &&
            opened.request?.approval?.amount
              ? state
              : opened.key === "G-4"
                ? "target"
                : opened.mayCheck
                  ? "default"
                  : "read-only"
          }
          record={{
            ...opened,
            mayCheck: opened.mayCheck && canWrite && availability === "ready",
            request: opened.request && {
              ...opened.request,
              mayDecide: canWrite && opened.request.mayDecide,
            },
          }}
          paymentHistory={
            opened.key === "G-1" ? crewRequests?.payment : undefined
          }
          paymentTransfer={
            opened.key === "G-1" ? crewRequests?.transfers["R-33"] : undefined
          }
          onPaymentRecorded={(verb, reason) => {
            if (
              canWrite &&
              availability === "ready" &&
              opened.request?.approval?.amount &&
              opened.request.mayDecide
            )
              decide(opened, verb, reason);
          }}
          onCheckRecorded={(check) => {
            recordCheck(opened.key, check);
          }}
          recordViewer={frameViewer}
          recordFrame={goalFrame}
          ownership={
            crew || shell
              ? goalOwnershipOffer(session, access, opened)
              : undefined
          }
          initialCheck={
            opened.checks.find(({ state }) => state === "failed")?.id
          }

          phone={phone}
          onExit={back}
        />
      </GoalTermsOwner.Provider>
    );
  function navigateFrame(href: string) {
    const goal = goals.find((goal) => goal.href === href);
    if (goal) show(goal);
    else if (onExit && href === spaceHref) onExit();
    else navigate(href);
  }
  const framed = (
    <SampleAppFrame
      origin={{ session: recordSession, phone, access: access }}
      {...base}
      {...goalFrame}
      area="spaces"
      viewer={frameViewer}
      spaceId={unavailable ? undefined : space.id}
      section="goals"
      breadcrumb={
        unavailable
          ? undefined
          : {
              ancestors: [{ label: space.name, href: spaceHref }],
              current: "Goals",
            }
      }
      hideDesktopHeader={unavailable}

      spacePageLayout
      scrollPhoneWorkspace
      singleKeyShortcuts={shortcuts}
      onSingleKeyShortcutsChange={setShortcuts}
      onNavigate={navigateFrame}
      {...spaceMenu.frame(goalFrame.spaces, navigateFrame)}
      onSignOut={back}
    >
      {spaceMenu.overlay}
      <GoalsListView
        navigation={sampleNavigation(
          { ...base, ...goalFrame },
          navigateFrame,
          canWrite,
        )}
        namespace={world.org.slug}
        spaceId={space.id}
        spaceSlug={space.id}
        readerId={access.id}

        phone={phone}
        space={space.name}
        reader={reader}
        today="2026-11-25"
        goals={
          canWrite
            ? goals
            : goals.map((goal) => ({
                ...goal,
                mayCheck: false,
                prompt: availability === "offline" ? goal.prompt : undefined,
                request: goal.request && { ...goal.request, mayDecide: false },
              }))
        }
        address={address}
        state={
          availability === "ready" &&
          archived?.archived &&
          archived.goals.length > 0 &&
          goals.length === 0
            ? "error"
            : availability
        }
        readOnlyNotice={
          archived?.archived ? <ArchiveCredit space={archived} /> : undefined
        }
        blockedReason={
          archived?.archived
            ? `Archived by ${archived.archived.by} · ${archived.archived.date}`
            : access.availability === "read-only"
              ? "Read-only. Ask Jordan Ellis."
              : undefined
        }
        dialog={dialog}
        notice={notice}
        create={
          canWrite
            ? {
                today: "2026-11-25",
                members: world.people.filter(({ id }) =>
                  ["elena", "miles", "priya"].includes(id),
                ),
                initialKind:
                  state === "create-target"
                    ? "target"
                    : state === "create-judgment"
                      ? "judgment"
                      : undefined,
                repeats: state === "create-repeats",
                showSettings: state === "create-settings",
              }
            : undefined
        }
        finishedOpen={state === "finished"}
        openWork={state === "goal-results"}
        openUpdates={state === "goal-update"}
        initialPaymentDecline={state === "decline-payment"}
        requesters={Object.fromEntries(
          world.agents.map((agent) => [agent.id, agent]),
        )}
        onAddress={setAddress}
        onDialog={setDialog}
        onOpenGoal={show}
        onCreate={create}
        onCheck={save}
        onDecide={decide}
        onRetry={() => {
          if (shell?.access.availability !== "offline")
            setAvailability("ready");
        }}
        onBack={() => {
          setBackAtSpaces(true);
        }}
      />
    </SampleAppFrame>
  );
  return <SpaceStoryLinks navigate={navigateFrame}>{framed}</SpaceStoryLinks>;
}

export const GoalsListStory = withStoryPins(GoalsListScenario);
