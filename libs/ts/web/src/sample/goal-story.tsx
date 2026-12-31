"use client";

import { useSampleCopy } from "./frame-search";
import { sampleNavigation } from "./frame";
import { matchRoute, routePath } from "../routes";

import {
  contentWritable,
  type MemberState,
  type SpaceAccess,
} from "./space-access";
import {
  colleaguePin,
  storyPinReader,
  useStoryRecordPin,
  withStoryPins,
} from "./story-pin-controls";
import { goalPin } from "./story-pin-records";
import {
  SpaceStoryDestination,
  SpaceStoryLinks,
  useSpaceStoryNavigation,
  spaceRequestConnections,
  useSpaceStoryReader,
  useSpaceStorySession,
} from "./space-story-route";
import { arranged, widget } from "./space-overview-data";
import { FrameWebBase } from "../shell/app-frame";
import { OfflineNotice } from "../shell/state-view";
import { sampleNavigationAddress } from "./sample-destination";
import { WaitingReason } from "../views/spaces/goals/goal-page/waiting-reason";
import { FactMeter } from "@lorebay/ui/fact-list";
import { CheckPipsTrack } from "@lorebay/ui/check-pips";
import { Avatar, AvatarFallback } from "@lorebay/ui/avatar";
import { Button } from "@lorebay/ui/button";
import { GoalStatus } from "@lorebay/ui/goal-status";
import { PageHeader } from "@lorebay/ui/page-header";
import { HarnessLogo } from "@lorebay/ui/harness-logo";
import { Link } from "@lorebay/ui/link";
import { Notice } from "@lorebay/ui/notice";
import { CapabilityLine } from "@lorebay/ui/capability-line";
import { Tile } from "@lorebay/ui/tile";
import type { WaitingAction } from "@lorebay/ui/waiting-card";
import { agent, world } from "@lorebay/ui/story-data";
import { formats } from "@lorebay/ui/format";
import { Check, Circle, CircleAlert, TriangleAlert, X } from "lucide-react";
import { useContext, useEffect, useEffectEvent, useState } from "react";
import { GoalSystemState } from "../views/spaces/goals/goal-page/goal-system-state";
import { useTranslations } from "#translator";
import type { Translate } from "@lorebay/ui/messages";
import {
  goalGates,
  type GoalGate,
  type GoalListGoal,
} from "../views/spaces/goals/goals-list/goals-list-model";
import { gateWords } from "../views/spaces/goals/new-goal/goal-setup-view";
import { shortName } from "../views/spaces/goals/goals-list/goal-words";
import { englishTranslator } from "./translator";
import { GoalPageView } from "../views/spaces/goals/goal-page/goal-page-view";
import {
  elapsedDays,
  goalDate,
  money,
  sameCheckReview,
  type GoalCheck,
  type GoalDialog,
  type GoalTab,
} from "../views/spaces/goals/goal-page/goal-model";
import {
  waitingConfirmation,
  waitingRequest,
} from "../views/spaces/goals/goal-page/goal-waiting";
import { SampleAppFrame } from "./frame-search";
import {
  GoalDecisionStory,
  startDialog,
  type GoalSampleDialog,
} from "./goal-decision-story";
import { taskAddress } from "./task-address";
import { AddressedTaskStory } from "./task-story";
import { goalWorkTaskChanges } from "./space-access";
import type { CrewRequestState } from "./crew-request-session";
import {
  sampleRequestChatHint,
  sampleRequestConnections,
} from "./request-chat";
import { sharedFrame } from "./frame";
import {
  applyCheckFinding,
  approvedProposalChecks,
  confirmationStatusWords,
  editedGoalChecks,
  GoalTermsOwner,
  goalStateKey,
  type SavedGoalTerms,
} from "./goal-findings";
import { useGoalQueueStory } from "./goal-queue-story";
import {
  goalHome,
  goalNow,
  goalSample,
  proposedChange,
  sampleDetails,
  sampleStatus,
  sampleUpdates,
  sampleWork,
  standingPeriodWords,
} from "./goal";
import { rosterFixtures } from "./space-members";
import {
  crewProposals,
  launchProposal,
  proposalWithDraft,
  type RecordedProposal,
  type RecordedWords,
} from "./goal-proposals";

export interface GoalStoryProps {
  state: string;
  phone?: boolean;
  commentCount?: number;

  record?: GoalListGoal;
  initialCheck?: string;
  onExit?: () => void;
  onRecordLink?: (href: string) => boolean;
  onCheckRecorded?: (check: GoalCheck) => void;
  paymentHistory?: CrewRequestState["payment"];
  paymentTransfer?: CrewRequestState["transfers"]["R-33"];
  onPaymentRecorded?: (verb: string, reason?: string) => void;
  ownership?: { offering: string; recipient: string; onAccept?: () => void };
  recordAccess?: SpaceAccess;
  requestMembers?: MemberState;
  recordViewer?: React.ComponentProps<typeof SampleAppFrame>["viewer"];
  recordFrame?: Pick<
    React.ComponentProps<typeof SampleAppFrame>,
    "spaces" | "counts"
  >;
}

const goalMarks = {
  on: Check,
  risk: TriangleAlert,
  off: X,
  neutral: Circle,
  quiet: Circle,
  info: CircleAlert,
};

function goalWork(
  sample: ReturnType<typeof goalSample>,
  state: string,
  record?: GoalListGoal,
) {
  const work = sampleWork(sample, state);
  if (!record) return work;
  const results = record.workResults?.map(({ id, title, about }) => ({
    title,
    line: about,
    href: taskAddress({ space: sample.space, key: id }) + "#result",
  }));
  const changes = goalWorkTaskChanges(record);
  if (!changes)
    return !sample.hasAgent && results?.length ? { ...work, results } : work;

  const canceled = Object.entries(changes).flatMap(([href, change]) => {
    return change?.task.status === "canceled"
      ? [
          {
            title: change.task.title,
            href,
            line: `${change.label} · ${change.task.reason}`,
          },
        ]
      : [];
  });
  const lanes = work.lanes.map((lane) => ({
    ...lane,
    tasks: lane.tasks.flatMap((item) => {
      const change = item.href && changes[item.href];
      if (!change) return [item];
      if (change.task.status === "canceled" || change.task.status === "planned")
        return [];
      return [
        {
          ...item,
          line:
            change.task.status === "waiting"
              ? `${change.label} · ${change.task.reason}`
              : change.label,
        },
      ];
    }),
  }));
  const currentResults = new Map(
    results
      ?.filter(({ href }) => href && changes[href.replace(/#result$/u, "")])
      .map((item) => [item.href, item] as const),
  );
  const keptResults = work.results?.map((item) => {
    const current = item.href && currentResults.get(item.href);
    if (item.href) currentResults.delete(item.href);
    return current || item;
  });
  return {
    lanes,
    finished: canceled.length
      ? [...(work.finished ?? []), ...canceled]
      : work.finished,
    results: !sample.hasAgent
      ? results
      : currentResults.size
        ? [...(keptResults ?? []), ...currentResults.values()]
        : keptResults,
  };
}

function recordedWords(words: RecordedWords) {
  return "quote" in words ? (
    <>
      <q>{words.quote}</q> ({words.author})
    </>
  ) : (
    <>
      {words.text}
      {words.inferred && <small> · Inferred</small>}
    </>
  );
}

function recordedTerms(
  t: Translate,
  owner: string,
  proposal?: RecordedProposal,
  record?: GoalListGoal,
) {
  const ownership = { id: "owner" as const, label: "Owner", value: owner };
  if (!proposal) {
    if (!record) return [ownership];
    const { budget, checks, due, cadence, outcome, constraints } = record;
    const gates = goalGates(record);
    return [
      ownership,
      ...(budget === undefined
        ? []
        : [{ label: "Budget", value: money("en", budget) }]),
      ...(gates.length
        ? [
            {
              id: "ask_before" as const,
              label: "Ask before",
              value: gates.map((gate) => gateWords(t, gate)).join(" · "),
            },
          ]
        : []),
      ...(checks.length
        ? [
            {
              label: "Checks",
              value: (
                <ul>
                  {checks.map(({ id, title }) => (
                    <li key={id}>
                      {id} · {title}
                    </li>
                  ))}
                </ul>
              ),
            },
          ]
        : []),
      ...(due
        ? [
            {
              id: "due" as const,
              label: "Due",
              value: formats("en", "UTC").monthDay(due),
            },
          ]
        : []),
      ...(cadence
        ? [{ id: "check_in" as const, label: "Check-in", value: cadence }]
        : []),
      ...(outcome ? [{ label: "Outcome", value: outcome }] : []),
      ...(constraints ? [{ label: "Constraints", value: constraints }] : []),
    ];
  }
  const { budget, gate, checks, due, cadence, outcome, constraints } = proposal;
  return [
    ownership,
    ...(budget
      ? [{ label: "Budget", value: recordedWords(budget.words) }]
      : []),
    ...(gate
      ? [
          {
            id: "ask_before" as const,
            label: "Ask before",
            value: recordedWords(gate),
          },
        ]
      : []),
    {
      label: "Checks",
      value: (
        <ul>
          {checks.map(({ id, wording, evidence }) => (
            <li key={id}>
              {id} · {recordedWords(wording)}
              {evidence && <> · Evidence: {recordedWords(evidence)}</>}
            </li>
          ))}
        </ul>
      ),
    },
    ...(due
      ? [
          {
            label: "Due",
            value: formats("en", "UTC").monthDay(due.date),
            inferred: due.inferred,
          },
        ]
      : []),
    ...(cadence ? [{ label: "Check-in", value: recordedWords(cadence) }] : []),
    { label: "Outcome", value: recordedWords(outcome) },
    ...(constraints
      ? [{ label: "Constraints", value: recordedWords(constraints) }]
      : []),
  ];
}

function GoalRecordStory({
  state,
  phone = false,

  record,
  initialCheck,
  onExit,
  onRecordLink,
  onCheckRecorded,
  paymentHistory,
  paymentTransfer,
  onPaymentRecorded,
  ownership,
  recordAccess,
  requestMembers,
  recordViewer,
  recordFrame,
  commentCount,
}: GoalStoryProps) {
  const t = useTranslations();
  const webBase = useContext(FrameWebBase);
  const clipboard = useSampleCopy(phone);
  const sample = goalSample(state);
  const [currentState, setCurrentState] = useState(state);
  const [tab, setTab] = useState<GoalTab>(
    record?.health === "Proposed" ? "details" : sample.firstTab,
  );
  const [openCheck, setOpenCheck] = useState<string | undefined>(
    initialCheck ??
      // On a phone an open check is a page of its own, so the list comes first.
      (phone && (record || state === "target")
        ? undefined
        : {
            target: "C-4",
            judgment: "C-3",
            finding: "C-1",
            cleared: "C-2",
          }[state]) ??
      (!phone &&
      ["default", "active", "question", "two", "three"].includes(state)
        ? sample.checks.find(({ state }) => state === "failed")?.id
        : undefined),
  );
  const goalFormStory =
    !record &&
    ["new-goal", "new-goal-settings", "new-goal-errors"].includes(state);
  const [createGoal, setCreateGoal] = useState(goalFormStory);
  const [openedDialog, setDialog] = useState<GoalSampleDialog | undefined>(() =>
    startDialog(state),
  );
  const termsOwner = useContext(GoalTermsOwner);
  const [draft, setDraft] = useState<
    SavedGoalTerms & {
      savedChecks: GoalCheck[];
      recordedProposal?: RecordedProposal;
    }
  >();
  const [findings, setFindings] = useState<
    Readonly<Record<string, Partial<GoalCheck>>>
  >({});
  const [goalChange, setGoalChange] = useState<{
    checkId: string;
    wordingVersion: string;
    wording: string;
    due: string;
  }>();
  const [reason, setReason] = useState("");
  const deferredReason = record?.deferredReason;
  const [waitingForm, setWaitingForm] = useState<"proposal" | "release">();
  const [offer, setOffer] = useState<string>();
  const [addedGates, setAddedGates] = useState<readonly GoalGate[]>([]);
  const addressedRequest = record?.request;
  const addressedQueue = !record
    ? undefined
    : addressedRequest?.mayDecide &&
        (addressedRequest.deciderId
          ? addressedRequest.deciderId ===
            (recordAccess?.id ?? world.me.personal)
          : addressedRequest.decider ===
            (recordViewer?.name ?? world.me.name)) &&
        addressedRequest.approval
      ? [
          {
            ...addressedRequest.approval,
            assignedToId:
              addressedRequest.deciderId ??
              addressedRequest.approval.assignedToId,
            askerId:
              addressedRequest.askerId ??
              agent(addressedRequest.approval.asker)?.id,
            question: addressedRequest.question,
            target: {
              ...addressedRequest.approval.target,
              objectKey: record.key,
              title: record.title,
              href: record.href,
            },
          },
        ]
      : [];
  const queue = useGoalQueueStory(state, addressedQueue);
  const [receipt, setReceipt] = useState<string>();
  const [shortcuts, setShortcuts] = useState(true);
  const [location, setLocation] = useState<string>();
  const { request, held, decide, closeRequest } = queue;
  function settleRequest(...args: Parameters<typeof decide>) {
    const [verb, answer, pointer, details] = args;
    if (
      request?.amount &&
      request.payee &&
      (verb === "Approved" || verb === "Declined")
    ) {
      const reason =
        verb === "Declined"
          ? (details ? details.reason : answer)?.trim() || undefined
          : undefined;
      void decide(
        verb,
        verb === "Approved" ? request.payee : (reason ?? ""),
        pointer,
        details,
      );
      if (verb === "Approved") setReceipt("Payment approved");
      onPaymentRecorded?.(verb, reason);
      return;
    }
    void decide(...args);
  }
  const visible = goalSample(currentState);
  const proposed =
    currentState.startsWith("proposed") || record?.health === "Proposed";
  const recordedProposal =
    proposed && record
      ? crewProposals.find(({ key }) => key === record.key)
      : undefined;
  const goalListHref =
    record?.href.slice(0, record.href.lastIndexOf("/")) ?? goalHome;
  const recordSpaceHref = record
    ? goalListHref.replace(/\/goals$/u, "")
    : undefined;
  const recordSpace = recordSpaceHref
    ? recordFrame?.spaces.find(
        ({ href }) => href === recordSpaceHref || href === goalListHref,
      )
    : undefined;
  if (record) {
    const reader = recordViewer?.name ?? world.me.name;
    const readerId = recordAccess?.id;
    const source = record.agent
      ? record.agent.id
        ? world.agents.find(({ id }) => id === record.agent?.id)
        : agent(record.agent.name)
      : undefined;
    const path = record.href.split("/");
    const canWriteRecord = recordAccess
      ? contentWritable(recordAccess)
      : Boolean(record.mayCheck);
    const isOwner = readerId
      ? record.ownerId === readerId
      : record.owner === reader;
    const selectedChecks = record.checks.map((check) => ({
      ...check,
      canCheck: Boolean(
        canWriteRecord &&
        record.mayCheck &&
        !record.finished &&
        !proposed &&
        check.canCheck,
      ),
    }));
    Object.assign(visible, {
      key: record.key,
      title: record.title,
      outcome: record.outcome ?? "",
      href: record.href,
      space: recordSpace?.id ?? path.at(-3) ?? visible.space,
      spaceName: recordSpace?.name,
      owner: record.owner,
      reader,
      agent: record.agent?.name ?? "",
      source,
      hasAgent: Boolean(record.agent),
      checks: selectedChecks,
      closed: Boolean(record.finished),
      canCheck: Boolean(
        canWriteRecord && record.mayCheck && !record.finished && !proposed,
      ),
      canConfirm: Boolean(
        canWriteRecord &&
        record.mayCheck &&
        isOwner &&
        !record.finished &&
        !proposed,
      ),
      viewOnly: !canWriteRecord || !record.mayCheck,
      spend:
        record.budget == null
          ? undefined
          : { used: record.spend ?? 0, limit: record.budget },
      spendReports: visible.key === record.key ? visible.spendReports : [],
      due: {
        ...visible.due,
        date: goalDate(record.due, goalNow) ?? visible.due.date,
      },
      constraints: record.constraints ?? "",
      cadence: record.cadence ?? "Weekly",
      period: record.period,
      gate: record.gate,
      editorTerms: termsOwner?.terms.get(
        goalStateKey(record, termsOwner.orgId),
      ),
    });
  }
  const canEditTerms = record
    ? Boolean(
        termsOwner &&
        !visible.viewOnly &&
        !visible.closed &&
        (recordAccess
          ? record.ownerId === recordAccess.id
          : visible.owner === visible.reader),
      )
    : visible.canConfirm;
  const dialog =
    record && openedDialog?.kind === "edit" && !canEditTerms
      ? undefined
      : openedDialog;
  if (!record && sample.constraints) visible.constraints = sample.constraints;
  if (draft) {
    visible.title = draft.title;
    visible.outcome = draft.outcome;
    visible.due.date = draft.due;
    visible.constraints = draft.constraints;
    visible.cadence = draft.cadence;
    visible.period = draft.period;
    visible.gate = draft.gate;
    visible.editorTerms = draft;
    visible.spend =
      draft.budget === null
        ? undefined
        : { used: visible.spend?.used ?? 0, limit: draft.budget };
    visible.checks = draft.savedChecks;
  }
  if (visible.closed) visible.canCheck = false;
  if (goalChange) visible.due.date = goalChange.due;
  visible.checks = visible.checks.map((check) => {
    const current =
      goalChange?.checkId === check.id
        ? {
            ...check,
            title: goalChange.wording,
            wordingVersion: goalChange.wordingVersion,
            state: "cleared" as const,
            finding: "Its wording changed when you approved the change.",
            summary: "Check again",
          }
        : check;
    const saved = findings[check.id];
    return saved &&
      (!saved.id ||
        (saved.wordingVersion ?? "1") === (current.wordingVersion ?? "1"))
      ? { ...current, ...saved, canCheck: !visible.closed && current.canCheck }
      : { ...current, canCheck: !visible.closed && current.canCheck };
  });
  if (record || draft || goalChange || Object.keys(findings).length) {
    visible.isReady =
      visible.checks.length > 0 &&
      visible.checks.every(({ state }) => state === "passed");
    visible.isReview =
      !visible.isReady &&
      visible.checks.length > 0 &&
      visible.checks.every(
        ({ state, proof }) =>
          state === "passed" || (state === "claimed" && proof),
      );
  }
  const systemState =
    state === "loading" || state === "not-found" || state === "no-access"
      ? state
      : undefined;
  const routedPinReader = useSpaceStoryReader();
  const pinSession = useSpaceStorySession();
  const [destination, setDestination] = useSpaceStoryNavigation(visible.href);
  const pinReader = storyPinReader(
    routedPinReader?.access.id ?? recordAccess?.id,
    visible.reader,
  );
  const shareRole =
    routedPinReader?.access.role ??
    recordAccess?.role ??
    (pinReader.id === "elena" ? "Owner" : "Viewer");
  const pinRecord = goalPin(
    {
      key: visible.key,
      title: visible.title,
      href: visible.href,
      health: record?.health,
      finished: record?.finished,
      checks: visible.checks,
    },
    routedPinReader?.spaceId ?? visible.space,
  );
  const pin = useStoryRecordPin(
    pinRecord,
    pinReader,
    {
      readable: !systemState,
      writable:
        routedPinReader?.writable ??
        (recordAccess && contentWritable(recordAccess)) ??
        (!visible.viewOnly && state !== "offline"),
      lead: shareRole === "Owner" || shareRole === "Admin",
    },
    currentState === "viewer" ? colleaguePin(pinRecord) : undefined,
  );
  const [online, setOnline] = useState(state !== "offline");
  const updatedFailure = Object.values(findings).some(
    (finding) => finding.state === "failed",
  );
  const status =
    updatedFailure && !record && !visible.closed
      ? {
          word: "Off track",
          reason: `A check failed ${formats("en", "UTC").monthDay(new Date(goalNow).toISOString())}`,
          tone: "off" as const,
        }
      : record
        ? {
            word: record.finished ?? record.health ?? "New",
            reason:
              (!record.finished &&
                confirmationStatusWords(record, recordAccess?.id)) ||
              record.reason,
            tone:
              record.health === "Off track"
                ? ("off" as const)
                : record.health === "At risk"
                  ? ("risk" as const)
                  : record.health === "On track"
                    ? ("on" as const)
                    : ("neutral" as const),
          }
        : sampleStatus(
            queue.resolvedBlocked ? "on-track" : currentState,
            visible,
          );
  const navigate = (href: string) => {
    if (href === goalListHref && onExit) {
      onExit();
      return;
    }
    if (onRecordLink?.(href)) return;
    const route = sampleNavigationAddress(webBase, href, {});
    const params = new URLSearchParams(route?.href.split("?", 2)[1]);
    if (
      route?.id === "tasks" &&
      route.params.space === visible.space &&
      params.get("goal") === visible.key
    ) {
      setDestination(route.href);
      return;
    }
    const overview = routePath("space", {
      namespace: "rowanfield",
      space: visible.space,
    });
    if (
      state === "pins" &&
      (href === overview || href === overview + "/overview")
    ) {
      pinSession.setLayouts((current) =>
        current["crew:overview"]
          ? current
          : {
              ...current,
              "crew:overview": [widget("pinned", "L"), ...arranged],
            },
      );
      setDestination(href);
      return;
    }
    if (href.startsWith(visible.href + "#")) {
      setLocation(href.split("#").at(-1));
      return;
    }
    setLocation(href);
  };
  const navigateDecisionLink = useEffectEvent((event: MouseEvent) => {
    if (
      event.defaultPrevented ||
      event.button !== 0 ||
      event.metaKey ||
      event.ctrlKey ||
      event.altKey ||
      event.shiftKey ||
      !(event.target instanceof Element)
    )
      return;
    const link = event.target.closest<HTMLAnchorElement>("a[href]");
    const href = link?.getAttribute("href");
    if (
      !href ||
      (link?.target && link.target !== "_self") ||
      link?.hasAttribute("download")
    )
      return;
    const decisionOpen = Boolean(
      link?.closest('[role="dialog"]') &&
      (dialog?.kind === "check" ||
        dialog?.kind === "confirm" ||
        dialog?.kind === "review"),
    );
    if (
      decisionOpen &&
      visible.checks.some(({ proof }) => proof?.href === href)
    ) {
      event.preventDefault();
      navigate(href);
    }
  });
  useEffect(() => {
    document.addEventListener("click", navigateDecisionLink);
    return () => {
      document.removeEventListener("click", navigateDecisionLink);
    };
  }, []);
  const requester = request
    ? request.askerId
      ? world.agents.find(({ id }) => id === request.askerId)
      : agent(request.asker)
    : record?.agent?.id
      ? world.agents.find(({ id }) => id === record.agent?.id)
      : agent(visible.agent);
  const displayBusy =
    currentState === "miles" || (currentState === "split" && !request)
      ? "Miles Carter"
      : currentState === "viewer" || currentState === "member"
        ? visible.owner
        : undefined;
  const show = (kind: GoalDialog["kind"]) => () => {
    setDialog({ kind });
  };
  const requesterTitle = request?.asker ?? visible.agent;
  const chatHint =
    request && !held && online && !visible.viewOnly && !visible.closed
      ? sampleRequestChatHint({
          request,
          connections:
            routedPinReader || requestMembers
              ? spaceRequestConnections(
                  pinSession,
                  visible.space,
                  requestMembers,
                )
              : sampleRequestConnections(visible.space),
          recipientId: request.assignedToId ?? record?.ownerId ?? "elena",
          readerId:
            routedPinReader?.access.id ?? recordAccess?.id ?? visible.readerId,
          askerId: request.askerId,
          stepsUp: request.id === proposedChange.id,
          authoringAgents: record?.agent?.id
            ? [record.agent.id]
            : [visible.agentId],
        })
      : undefined;
  const actor = (name: string, size: "sm" | "md" = "sm") => {
    const source = agent(name);
    return (
      <Tile
        size={size}
        letter={name[0] ?? ""}
        tone={
          source?.tint === 1
            ? "tint-1"
            : source?.tint === 3
              ? "tint-3"
              : "tint-2"
        }
      />
    );
  };
  const requesterName = (
    <>
      {requesterTitle}
      {requester && (
        <>
          {" "}
          <HarnessLogo
            harness={requester.harness}
            namedBy={requesterTitle}
            presentation="nested"
          />
        </>
      )}
    </>
  );
  let waiting: WaitingAction | undefined;
  if (waitingForm) {
    const releasePursuit = waitingForm === "release";
    const title = releasePursuit
      ? `Take ${visible.agent} off this goal?`
      : "Decline this proposal";
    waiting = {
      id: waitingForm,
      heading: "Waiting on you",
      title,
      short: title,
      openLabel: "Review",
      actor: actor(visible.agent, phone ? "md" : "sm"),
      lead: requesterName,
      detail: releasePursuit
        ? "The goal stays active."
        : `Give ${visible.agent} a reason.`,
      actions: (
        <WaitingReason
          phone={phone}
          submit={releasePursuit ? "Release pursuit" : "Decline proposal"}
          onCancel={() => {
            setWaitingForm(undefined);
            requestAnimationFrame(() => {
              const selector = releasePursuit
                ? "[data-goal-actions]"
                : "[data-decline-proposal]";
              document.querySelector<HTMLElement>(selector)?.focus({
                preventScroll: true,
              });
            });
          }}
          onSend={(reason) => {
            if (record && (!termsOwner || !visible.canConfirm)) return;
            setWaitingForm(undefined);
            if (releasePursuit && record)
              termsOwner?.act(record.id, { kind: "release", reason });
            else {
              setReason(reason);
              setCurrentState(releasePursuit ? "new" : "dropped");
            }
            setReceipt(
              releasePursuit
                ? `Pursuit released · ${reason}`
                : "Proposal declined",
            );
            queue.clear();
            setTab("checks");
          }}
        />
      ),
    };
  } else if (request && !visible.viewOnly) {
    const reviewRequest = Boolean(
      request.changes ||
      request.review ||
      request.result ||
      request.id === proposedChange.id,
    );
    waiting = waitingRequest(t, {
      navigation: sampleNavigation(
        { ...sharedFrame, ...recordFrame },
        navigate,
        !visible.viewOnly,
      ),

      request,
      actor: (
        <Tile
          size="md"
          letter={request.asker[0] ?? ""}
          tone={
            requester?.tint === 1
              ? "tint-1"
              : requester?.tint === 3
                ? "tint-3"
                : "tint-2"
          }
        />
      ),
      byline: requesterName,
      tint: requester?.tint,
      phone,
      shortcuts,
      onDecision: settleRequest,
      held,
      onUndo: queue.undo,
      onReview: reviewRequest ? show("change") : undefined,
      goalChange: request.id === proposedChange.id,
      initialWrite: state === "own-answer",
      initialForm: state === "decline-payment" ? 0 : undefined,
      chatHint: dialog?.kind === "change" ? undefined : chatHint,
      short: request.options ? `${request.asker} needs a send date` : undefined,
      detail: request.amount
        ? "The print order waits on you."
        : request.id === proposedChange.id
          ? "The due date and the launch asset check would change."
          : undefined,
    });
  } else if (
    !visible.period &&
    visible.canConfirm &&
    (visible.isReady || visible.isReview)
  ) {
    const review = visible.isReview;
    if (currentState === "deferred" || deferredReason) {
      const checkAgain = () => {
        setTab("checks");
        setOpenCheck(visible.checks[0]?.id);
      };
      waiting = {
        id: "confirmation",
        heading: "Waiting on you",
        title: "You said not yet",
        short: "You said not yet",
        openLabel: "Check again",
        openDirect: checkAgain,
        detail: `“${deferredReason || reason || "Make sure the help articles reflect the shipped limits."}” · Nov 25`,
        actions: (
          <Button
            variant="primary"
            size={phone ? "touch" : "lg"}
            onClick={checkAgain}
          >
            Check again
          </Button>
        ),
      };
    } else {
      const reporting = !record || record.request?.kind === "confirm";
      const reportingAgent = reporting ? visible.agent : "";
      waiting = waitingConfirmation(t, {
        goal: visible.title,
        agent: reportingAgent,
        actor: reportingAgent
          ? actor(reportingAgent, phone ? "md" : "sm")
          : undefined,
        byline: reportingAgent ? requesterName : undefined,
        age: record ? (reporting ? record.request?.age : undefined) : "20 min",
        checkCount: visible.checks.length,
        unconfirmed: review
          ? visible.checks.filter(({ state }) => state !== "passed").length
          : 0,
        phone,
        onReview: show(review ? "review" : "confirm"),
        onNotYet: show("not-yet"),
      });
    }
  } else if (currentState === "proposed") {
    waiting = {
      id: "proposal",
      heading: "Waiting on you",
      title: "Make this a goal?",
      detail: (
        <>
          <p>Outcome, checks and budget are in Details.</p>
          <Button variant="ghost" size="sm" onClick={show("edit")}>
            Edit
          </Button>
        </>
      ),
      short: "Proposed goal",
      openLabel: "Review",
      actor: actor(visible.agent, phone ? "md" : "sm"),
      lead: <>{requesterName} proposes a goal</>,
      actions: phone ? (
        <>
          <Button
            variant="primary"
            size="touch"
            onClick={() => {
              setDraft(
                (previous) =>
                  previous && {
                    ...previous,
                    savedChecks: approvedProposalChecks(
                      previous.savedChecks,
                      previous,
                    ),
                  },
              );
              setCurrentState("new");
              setTab("checks");
            }}
          >
            Approve
          </Button>
          <Button
            size="touch"
            data-decline-proposal=""
            onClick={() => {
              setWaitingForm("proposal");
            }}
          >
            Decline…
          </Button>
        </>
      ) : (
        <>
          <Button
            size="lg"
            data-decline-proposal=""
            onClick={() => {
              setWaitingForm("proposal");
            }}
          >
            Decline…
          </Button>
          <Button
            variant="primary"
            size="lg"
            onClick={() => {
              setDraft(
                (previous) =>
                  previous && {
                    ...previous,
                    savedChecks: approvedProposalChecks(
                      previous.savedChecks,
                      previous,
                    ),
                  },
              );
              setCurrentState("new");
              setTab("checks");
            }}
          >
            Approve
          </Button>
        </>
      ),
    };
  } else if (
    !visible.hasAgent &&
    !visible.viewOnly &&
    !visible.closed &&
    !proposed
  ) {
    const connectedAgents = world.agents.filter(
      ({ sponsor, space }) =>
        sponsor === visible.reader && space === visible.space,
    );
    const noTools = currentState === "new-none" || connectedAgents.length === 0;
    const manyTools =
      currentState === "new-several" || connectedAgents.length > 1;
    const singleAgent = !noTools && !manyTools ? connectedAgents[0] : undefined;
    const copy = (text: string, message: string) => {
      void clipboard.copy(text).then((copied) => {
        if (copied) setReceipt(message);
      });
    };
    const run = () => {
      if (noTools) {
        setLocation(routePath("agent", { name: "connect" }));
        return;
      }
      copy(
        record?.prompt?.text ??
          `Work on ${visible.key} ${visible.title}. ${visible.outcome} ${visible.href}`,
        "Prompt copied",
      );
    };
    const title = noTools
      ? "Connect a tool to take this goal"
      : "Give this goal to an agent";
    const promptLabel = singleAgent
      ? `Copy a prompt for ${singleAgent.name}`
      : "Copy a prompt for your agent";
    waiting = {
      id: "prompt",
      heading: "Waiting on you",
      title,
      short: title,
      openLabel: noTools ? "Connect tool" : promptLabel,
      openDirect: noTools ? undefined : run,
      actor: singleAgent && actor(singleAgent.name, phone ? "md" : "sm"),
      detail: noTools
        ? "A teammate can also pick it up."
        : "Paste the prompt in your agent’s chat.",
      actions: (
        <>
          <Button variant="primary" onClick={run}>
            {noTools ? "Connect your tool" : promptLabel}
          </Button>
          {noTools ? (
            <Button
              onClick={() => {
                copy(visible.href, "Link copied");
              }}
            >
              Copy link to ask a teammate
            </Button>
          ) : null}
        </>
      ),
    };
  }
  if (
    ownership &&
    (ownership.onAccept || !waiting || waiting.id === "prompt")
  ) {
    const title = `${ownership.offering} asks ${ownership.onAccept ? "you" : ownership.recipient} to own ${visible.title}`;
    const waiter = ownership.onAccept
      ? "Waiting on you"
      : `Waiting on ${ownership.recipient}`;
    waiting = {
      id: "ownership",
      heading: waiter,
      subtitle: waiter,
      lead: ownership.offering,
      actor: (
        <Avatar size="sm">
          <AvatarFallback>{ownership.offering[0]}</AvatarFallback>
        </Avatar>
      ),
      title,
      short: title,
      openLabel: ownership.onAccept ? "Review ownership" : "Ownership request",
      detail: ownership.onAccept
        ? "Accept to become the goal’s owner."
        : `Waiting on ${ownership.recipient} · ${ownership.offering} owns the goal until then.`,
      actions: ownership.onAccept && (
        <Button
          size={phone ? "touch" : "lg"}
          variant="primary"
          onClick={ownership.onAccept}
        >
          Accept ownership
        </Button>
      ),
    };
  }
  const baseFrame = sharedFrame;
  const frame = {
    ...baseFrame,
    ...recordFrame,
    viewer: recordViewer ?? baseFrame.viewer,
  };
  const currentSpace =
    recordSpace ?? world.spaces.find(({ id }) => id === visible.space);
  const readyTab =
    visible.isReady || visible.closed || currentState.startsWith("standing")
      ? "Checks"
      : undefined;
  const details = sampleDetails(
    visible,
    currentState,
    offer ?? ownership?.recipient,
  );
  if (record) {
    const keepSampleTerms = record.key === "G-1" && !visible.editorTerms;
    details.terms = details.terms.filter(({ id }) => {
      if (id === "due") return !visible.period && Boolean(record.due);
      if (id === "ownership_offer") return Boolean(ownership);
      if (id === "check_in") return keepSampleTerms && !record.cadence;
      if (id === "ask_before") return false;
      return keepSampleTerms || id === "owner" || id === "key";
    });
    details.terms = [
      ...details.terms,
      ...(visible.period
        ? [{ label: "Period", value: `Every ${visible.period}` }]
        : []),
      ...(visible.period && visible.spend
        ? [
            {
              label: "Budget",
              value: `${money("en", visible.spend.limit)} per ${visible.period}${details.spend?.reports.length ? "" : " · nothing reported"}`,
            },
          ]
        : []),
      ...(record.cadence
        ? [
            {
              id: "check_in" as const,
              label: "Check-in",
              value: record.cadence,
            },
          ]
        : []),
      ...(visible.constraints
        ? [{ label: "Constraints", value: visible.constraints }]
        : []),
    ];
    if (record.key !== "G-1") details.history = [];
    if (visible.period && details.spend)
      details.spend = details.spend.reports.length
        ? { ...details.spend, due: undefined }
        : undefined;
  }
  if (proposed) {
    const proposal = record
      ? recordedProposal && visible.editorTerms
        ? proposalWithDraft(recordedProposal, visible.editorTerms)
        : recordedProposal
      : (draft?.recordedProposal ?? launchProposal);
    details.recorded = true;
    details.spend = undefined;
    details.terms = recordedTerms(t, visible.owner, proposal, record);
    if (record && proposal) {
      details.history = [
        {
          title: `${proposal.asker} proposed version 1`,
          detail: `${proposal.age} ago · waiting on ${visible.owner}`,
        },
      ];
    }
  } else {
    const gates = goalGates({
      gate: visible.gate,
      addedGates: record ? record.addedGates : addedGates,
    });
    const gateTerms =
      gates.length === 1 && gates[0] !== undefined ? (
        gateWords(t, gates[0])
      ) : (
        <ul>
          {gates.map((gate) => {
            const words = gateWords(t, gate);
            return <li key={words}>{words}</li>;
          })}
        </ul>
      );
    const askBefore = gates.length
      ? [{ id: "ask_before" as const, label: "Ask before", value: gateTerms }]
      : [];
    details.terms = [
      ...details.terms.filter(({ id }) => id !== "ask_before"),
      ...askBefore,
    ];
    const mayChangeGates =
      online &&
      (record && recordAccess
        ? record.ownerId === recordAccess.id
        : visible.owner === visible.reader) &&
      !visible.closed &&
      (record ? record.mayCheck && !!termsOwner : !visible.viewOnly);
    if (mayChangeGates) {
      const members =
        termsOwner?.offerMembers ??
        rosterFixtures("menu-members", visible.space).filter(
          ({ left, role }) => !left && role !== "Viewer",
        );
      details.addGate = {
        approvers: [
          ...new Set([visible.owner, ...members.map(({ name }) => name)]),
        ],
        onAdd: (gate) => {
          const words = gateWords(englishTranslator, gate);
          if (record) termsOwner?.act(record.id, { kind: "add-gate", gate });
          else
            setAddedGates((current) =>
              (visible.gate !== undefined &&
                words === gateWords(englishTranslator, visible.gate)) ||
              current.some(
                (existing) => gateWords(englishTranslator, existing) === words,
              )
                ? current
                : [...current, gate],
            );
        },
      };
    }
  }
  const copyGoalText = (text: string, message: string) => {
    void clipboard.copy(text).then((copied) => {
      if (copied) setReceipt(message);
    });
  };
  const menu = [
    ...(visible.hasAgent && !visible.closed
      ? [
          {
            label: "Open live view",
            run: () => {
              navigate(visible.href + "/live");
            },
          },
        ]
      : []),
    ...(visible.canConfirm && visible.hasAgent && !visible.closed
      ? [
          {
            label: `Take ${visible.agent} off this goal…`,
            run: () => {
              setWaitingForm("release");
            },
          },
        ]
      : []),
    ...(canEditTerms
      ? [
          {
            label: "Edit goal",
            run: show("edit"),
          },
        ]
      : []),
    ...(visible.canConfirm
      ? [
          ...(!record ||
          (termsOwner?.offerMembers.length &&
            !ownership &&
            record.request?.kind !== "offer")
            ? [{ label: "Offer to a new owner", run: show("offer") }]
            : []),
          { label: "Drop this goal…", run: show("drop") },
        ]
      : []),
    ...((
      record
        ? record.finished &&
          record.mayCheck &&
          (recordAccess
            ? record.ownerId === recordAccess.id
            : visible.owner === visible.reader)
        : currentState === "achieved-owner"
    )
      ? [
          {
            label: "Reopen",
            run: () => {
              if (record) termsOwner?.act(record.id, { kind: "reopen" });
              else setCurrentState("active");
            },
          },
        ]
      : []),
    {
      id: "copy_link" as const,
      label: "Copy link",
      run: () => {
        copyGoalText(visible.href, "Link copied");
      },
    },
    {
      id: "copy_done_condition" as const,
      label: "Copy the done condition",
      run: () => {
        copyGoalText(
          visible.checks.map(({ title }) => title).join("\n"),
          "Done condition copied",
        );
      },
    },
    {
      label: "History",
      run: () => {
        setTab("details");
        requestAnimationFrame(() => {
          document
            .querySelector("[data-goal-history]")
            ?.scrollIntoView({ block: "nearest" });
        });
      },
    },
  ];
  const decisionNavigation = location && (
    <Notice role="status">Opened {location}</Notice>
  );
  const scope = {
    navigation: sampleNavigation(frame, navigate, !visible.viewOnly && online),
    namespace: world.org.slug,
    spaceId: record?.spaceId ?? visible.space,
    spaceSlug:
      matchRoute(record?.href ?? visible.href)?.params.space ?? visible.space,
  };
  const goalId = record?.id ?? visible.key;
  const decisions = (
    <GoalDecisionStory
      key={dialog ? dialog.kind + ":" + (dialog.checkId ?? "") : "initial"}
      state={state}
      scope={scope}
      goalId={goalId}
      phone={phone}
      create={createGoal}
      dialog={dialog}
      sample={visible}
      proposal={recordedProposal}
      request={request}
      confirmationRequest={
        record?.request?.kind === "confirm" && record.request.confirmation
          ? {
              id: record.request.id,
              revision: record.request.confirmation.revision,
              preview: record.request.confirmation.preview,
            }
          : undefined
      }
      chatHint={chatHint}
      navigation={decisionNavigation}
      onClose={() => {
        setDialog(undefined);
        setCreateGoal(false);
        setLocation(undefined);
      }}
      onSave={(next) => {
        if (record) {
          if (!canEditTerms) return;
          termsOwner?.save(record.id, next);
        } else
          setDraft((previous) => ({
            ...next,
            recordedProposal: proposed
              ? proposalWithDraft(
                  previous?.recordedProposal ?? launchProposal,
                  next,
                )
              : undefined,
            savedChecks: editedGoalChecks(
              createGoal ? [] : visible.checks,
              next,
              visible.canCheck,
              visible.editorTerms?.checks,
            ),
          }));
        setDialog(undefined);
        setCreateGoal(false);
        setReceipt("Terms saved");
      }}
      onFind={(finding) => {
        if (visible.closed || !visible.canCheck) return;
        const previous = visible.checks.find(
          ({ id }) => id === finding.checkId,
        );
        const updated =
          previous && applyCheckFinding(previous, finding, visible.reader);
        if (!updated) return;
        if (record && onCheckRecorded) onCheckRecorded(updated);
        else {
          setFindings((old) => ({ ...old, [updated.id]: updated }));
          if (
            updated.state === "passed" &&
            updated.by !== previous.by &&
            currentState === "deferred"
          ) {
            setCurrentState("ready");
            setReason("");
          }
        }
        setOpenCheck(updated.id);
        setDialog(undefined);
      }}
      onAchieve={(reviewedChecks, checked) => {
        if (
          visible.period ||
          visible.closed ||
          !visible.canConfirm ||
          !sameCheckReview(reviewedChecks, visible.checks)
        )
          return;
        if (record) {
          termsOwner?.act(record.id, {
            kind: "achieve",
            checks: reviewedChecks,
            checked,
            requestId:
              record.request?.kind === "confirm"
                ? record.request.id
                : undefined,
          });
          setLocation(undefined);
          setDialog(undefined);
          queue.clear();
          setTab("checks");
          return;
        }
        const observedOn = formats("en", "UTC").monthDay(
          new Date(goalNow).toISOString(),
        );
        setFindings((old) => ({
          ...old,
          ...Object.fromEntries(
            visible.checks
              .filter(
                ({ id, state, proof }) =>
                  state === "claimed" && proof && checked.includes(id),
              )
              .map(({ id, proof }) => [
                id,
                {
                  state: "passed",
                  proof,
                  finding: `${visible.owner} checked this · ${observedOn} · ${proof?.label ?? ""}`,
                  observedOn,
                  by: { kind: "text", text: visible.owner },
                  badge: { name: visible.owner },
                  summary: observedOn,
                } satisfies Partial<GoalCheck>,
              ]),
          ),
        }));
        setLocation(undefined);
        setCurrentState("achieved-owner");
        setDialog(undefined);
        queue.clear();
        setTab("checks");
      }}
      onReason={(action, words) => {
        if (record && (!termsOwner || !visible.canConfirm)) return;
        if (record)
          termsOwner?.act(
            record.id,
            action === "drop"
              ? { kind: "drop", reason: words }
              : {
                  kind: "defer",
                  reason: words,
                  requestId:
                    record.request?.kind === "confirm"
                      ? record.request.id
                      : undefined,
                },
          );
        else {
          setReason(words);
          setCurrentState(action === "drop" ? "dropped" : "deferred");
        }
        queue.clear();
        setDialog(undefined);
      }}
      onOffer={(id) => {
        if (record) termsOwner?.offer(record.id, id);
        else
          setOffer(world.people.find((person) => person.id === id)?.name ?? id);
        setDialog(undefined);
        setTab("details");
      }}
      onChange={(edits) => {
        if (edits) {
          setGoalChange(edits);
          setFindings((old) =>
            Object.fromEntries(
              Object.entries(old).filter(([id]) => id !== edits.checkId),
            ),
          );
        }
        if (request)
          closeRequest({
            verb: edits ? "Approved" : "Declined",
            answer: "goal change",
          });
        setDialog(undefined);
      }}
      onRequest={(...args) => {
        settleRequest(...args);
        setDialog(undefined);
      }}
      onStop={() => {
        setReceipt(
          `Asked ${visible.source?.sponsor ?? visible.owner} to stop ${visible.agent}`,
        );
        setDialog(undefined);
      }}
    />
  );
  const workTask =
    record && location
      ? goalWorkTaskChanges(record)?.[location]?.task
      : undefined;
  if (location && workTask?.status === "canceled")
    return (
      <AddressedTaskStory
        href={location}
        phone={phone}

        authority={{ name: visible.reader, role: "Viewer", writable: false }}
        records={[workTask]}
        readerFrame={{
          viewer: frame.viewer,
          spaces: frame.spaces,
          counts: frame.counts,
        }}
        onBack={() => {
          setLocation(undefined);
        }}
        onNavigate={(href) => {
          if (href === visible.href) setLocation(undefined);
          else navigate(href);
        }}
      />
    );
  if (destination)
    return (
      <SpaceStoryDestination
        href={destination}
        phone={phone}

        session={pinSession}
        onBack={() => {
          setDestination(undefined);
        }}
        navigate={setDestination}
      />
    );
  const addressUnavailable = systemState && systemState !== "loading";
  const page = (
    <SampleAppFrame
      origin={{
        session: pinSession,
        access: recordAccess ?? {
          id: pinReader.id,
          role: shareRole,
          availability:
            state === "offline"
              ? "offline"
              : state === "read-only"
                ? "read-only"
                : "ready",
        },
        phone,
      }}
      {...frame}
      spaceId={addressUnavailable ? undefined : visible.space}
      section={addressUnavailable ? undefined : "goals"}
      breadcrumb={
        addressUnavailable
          ? undefined
          : {
              ancestors: [
                {
                  label: currentSpace?.name ?? "Goals",
                  href:
                    recordSpaceHref ??
                    routePath("space", {
                      namespace: "rowanfield",
                      space: visible.space,
                    }),
                },
                { label: "Goals", href: goalListHref },
              ],
              current: goalFormStory
                ? "Goals"
                : systemState
                  ? "Goal"
                  : visible.title,
            }
      }

      spacePageLayout
      phonePage={phone ? "full" : undefined}
      scrollPhoneWorkspace={phone}
      singleKeyShortcuts={shortcuts}
      onSingleKeyShortcutsChange={setShortcuts}
      onNavigate={navigate}
      onSignOut={() => {
        setLocation("Signed out");
      }}
    >
      {onExit && (
        <div>
          <Button
            variant="ghost"
            size={phone ? "touch" : "lg"}
            onClick={onExit}
          >
            Back
          </Button>
        </div>
      )}
      {paymentTransfer && (
        <Notice>
          R-33 · Passed to {paymentTransfer.name} from {paymentTransfer.from} ·{" "}
          {paymentTransfer.reason}
        </Notice>
      )}
      {paymentHistory && !receipt && (
        <Notice>
          R-33 · {paymentHistory.verb} by {paymentHistory.actor} ·{" "}
          <time dateTime={paymentHistory.at}>
            {new Intl.DateTimeFormat("en-US", {
              month: "short",
              day: "numeric",
              hour: "numeric",
              minute: "2-digit",
            }).format(new Date(paymentHistory.at))}
          </time>{" "}
          · on the {paymentHistory.channel}
          {paymentHistory.reason && ` · ${paymentHistory.reason}`}
        </Notice>
      )}
      {systemState ? (
        <GoalSystemState
          state={systemState}
          phone={phone}
          onBack={() => {
            navigate(routePath("namespace", { namespace: "rowanfield" }));
          }}
        />
      ) : (
        !goalFormStory && (
          <GoalPageView
            {...scope}
            goalId={goalId}
            goalKey={visible.key}
            record={{ id: goalId, key: visible.key, spaceId: scope.spaceId }}
            spaceName={currentSpace?.name}
            periods={details.periods}
            readyInfo={
              waiting?.id === "confirm"
                ? {
                    agent: visible.agent,
                    checkedCount: visible.checks.filter(
                      ({ state }) => state === "passed",
                    ).length,
                    claimCount: visible.checks.filter(
                      ({ state }) => state === "claimed" || state === "says",
                    ).length,
                    totalCount: visible.checks.length,
                  }
                : undefined
            }
            pin={pin}

            phone={phone}
            now={goalNow}
            title={visible.title}
            status={{
              ...status,
              icon: goalMarks[status.tone ?? "neutral"],
              word: displayBusy ? (
                `Waiting on ${shortName(displayBusy)}`
              ) : currentState === "reported" ||
                (visible.isReview && !visible.isReady) ? (
                <>{requesterName} reports done</>
              ) : (
                status.word
              ),
              reason: displayBusy
                ? currentState === "miles" || currentState === "split"
                  ? "Asked 14 h ago for a send date."
                  : "Asked 2 h ago to approve a payment."
                : currentState === "dropped" && reason
                  ? `“${reason}” · Elena, Nov 25`
                  : status.reason,
              mark: displayBusy ? actor(displayBusy) : undefined,
              tone: displayBusy ? "quiet" : status.tone,
              additionalLabel: "and 1 more reason",
              additional:
                currentState === "budget"
                  ? "A check failed Nov 20"
                  : currentState === "missing"
                    ? "78% of budget spent, 60% of time gone."
                    : undefined,
            }}
            due={record && !record.due ? undefined : visible.due}
            deadlineFact={
              details.periods
                ? {
                    label: "Period",
                    value: "Weekly",
                    figure: (
                      <CheckPipsTrack
                        variant="pips"
                        name="Weekly outcomes"
                        items={details.periods.map(({ name, outcome }) => ({
                          key: name,
                          label: `${name} · ${standingPeriodWords[outcome]}`,
                          state:
                            outcome === "held"
                              ? "passed"
                              : outcome === "failed"
                                ? "failed"
                                : "unchecked",
                        }))}
                      />
                    ),
                  }
                : visible.period
                  ? { label: "Period", value: `Every ${visible.period}` }
                  : currentState.startsWith("achieved")
                    ? {
                        label: "Landed",
                        value:
                          currentState === "achieved-owner"
                            ? "Due Dec 10"
                            : "On its due date",
                      }
                    : currentState === "dropped"
                      ? {
                          label: "Due",
                          value: formats("en", "UTC").monthDay(
                            visible.due.date,
                          ),
                        }
                      : !visible.hasAgent && (!record || record.due)
                        ? {
                            label: "Due",
                            value: formats("en", "UTC").monthDay(
                              visible.due.date,
                            ),
                            detail: `${String(elapsedDays(goalNow, visible.due.date))} days left`,
                            figure: <FactMeter share={0} />,
                          }
                        : undefined
            }
            spend={
              visible.spend && {
                ...visible.spend,
                used: visible.hasAgent ? visible.spend.used : undefined,
              }
            }
            working={
              visible.hasAgent
                ? {
                    label: visible.closed ? "Pursued by" : "Working",
                    figure: actor(visible.agent),
                    liveHref: visible.closed
                      ? undefined
                      : visible.href + "/live",
                    value: (
                      <>
                        {visible.agent}{" "}
                        <HarnessLogo
                          harness={visible.source?.harness}
                          namedBy={visible.agent}
                          presentation="nested"
                        />
                      </>
                    ),
                  }
                : undefined
            }
            waiting={waiting && { ...waiting, goalId, spaceId: scope.spaceId }}
            waitingPosition={
              request && {
                index: queue.index,
                size: queue.length,
                onMove: queue.move,
              }
            }
            receipt={
              receipt || queue.recorded
                ? {
                    goalId,
                    spaceId: scope.spaceId,
                    text:
                      receipt ??
                      queue.recorded?.message ??
                      [queue.recorded?.verb, queue.recorded?.answer]
                        .filter(Boolean)
                        .join(" "),
                  }
                : undefined
            }
            menu={menu}
            commentCount={commentCount ?? (visible.hasAgent ? 2 : 0)}
            onComments={() => {
              setLocation(visible.href + "#comments");
            }}
            availability={
              !online ? (
                <OfflineNotice
                  onRetry={() => {
                    setOnline(true);
                    setCurrentState("active");
                    setReceipt("Connection restored");
                  }}
                >
                  You’re offline. This is the last saved copy.
                </OfflineNotice>
              ) : state === "read-only" ? (
                <CapabilityLine cause="read-only">
                  This space is read-only. Its goal is still available.
                </CapabilityLine>
              ) : undefined
            }
            tab={tab}
            onTab={setTab}
            dialog={dialog?.kind === "payment" ? undefined : dialog}
            onDialog={setDialog}
            checkTabLabel={readyTab}
            checks={{
              checks: visible.checks,
              openCheck,
              onOpenCheck: setOpenCheck,
              finalStep:
                visible.closed ||
                Boolean(visible.period) ||
                ((visible.isReady || visible.isReview) && visible.canConfirm) ||
                currentState.startsWith("standing") ||
                proposed
                  ? undefined
                  : visible.canConfirm
                    ? visible.isReady
                      ? "You to confirm"
                      : "You, when all pass"
                    : `${shortName(visible.owner)}, when all pass`,
            }}
            work={goalWork(visible, currentState, record)}
            updates={
              record
                ? (record.updates ?? { updates: [] })
                : sampleUpdates(visible)
            }
            details={{
              ...details,
              terms: details.terms.map((term) =>
                term.id === "owner"
                  ? {
                      ...term,
                      value: (
                        <span>
                          <Avatar size="sm" aria-hidden="true">
                            <AvatarFallback>{visible.owner[0]}</AvatarFallback>
                          </Avatar>{" "}
                          {visible.owner}
                        </span>
                      ),
                    }
                  : term,
              ),
              onStop:
                visible.hasAgent && !visible.closed ? show("stop") : undefined,
            }}
            onNavigate={navigate}
          />
        )
      )}
      {goalFormStory && (
        <article>
          <PageHeader
            variant="list"
            title="Goals"
            actions={
              <Button
                variant={createGoal ? "secondary" : "primary"}
                onClick={() => {
                  setCreateGoal(true);
                }}
              >
                New goal
              </Button>
            }
          />
          <ul>
            {draft && <li>{draft.title}</li>}
            {world.goals
              .filter(({ space }) => space === visible.space)
              .map((goal) => (
                <li key={goal.key}>
                  <Link
                    render={<button type="button" />}
                    onClick={() => {
                      navigate(goalHome + "/" + goal.key);
                    }}
                  >
                    <GoalStatus
                      goal={{
                        name: goal.name,
                        due: goal.due,
                        state: goal.state,
                        checks: {
                          passed: goal.passed,
                          says: goal.says,
                          total: goal.total,
                          failed: goal.checks.filter(
                            ({ state }) => state === "failed",
                          ).length,
                        },
                      }}
                    />
                  </Link>
                </li>
              ))}
          </ul>
        </article>
      )}
      {clipboard.fallback}
      {(!goalFormStory || createGoal) && decisions}

      {location &&
        dialog?.kind !== "check" &&
        dialog?.kind !== "confirm" &&
        dialog?.kind !== "review" && (
          <Notice title={location}>
            <Button
              size="sm"
              onClick={() => {
                setLocation(undefined);
              }}
            >
              Close
            </Button>
          </Notice>
        )}
    </SampleAppFrame>
  );
  return <SpaceStoryLinks navigate={navigate}>{page}</SpaceStoryLinks>;
}

export const GoalStory = withStoryPins(GoalRecordStory);
