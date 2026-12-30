"use client";

import { FrameWebBase } from "../shell/app-frame";
import {
  intersectSampleRouteScope,
  sampleNavigationAddress,
  sampleStoryWebBase,
  SampleRouteScope,
} from "./sample-destination";

import { sampleCounts, sampleNavigation } from "./frame";
import { person, world } from "@lorebay/ui/story-data";
import {
  matchedQuestion,
  questionBindingKey,
  type QuestionBinding,
  type QuestionPick,
} from "../views/spaces/tasks/task-page/model";
import { taskQuestionBinding } from "../views/spaces/outlines/task-live-view/model";
import { matchRoute, routePath } from "../routes";

import {
  colleaguePin,
  storyPinReader,
  useStoryRecordPin,
  withStoryPins,
} from "./story-pin-controls";
import { taskLivePin } from "./story-pin-records";
import { SpaceStoryLinks, useSpaceStoryReader } from "./space-story-route";
import {
  TaskLiveView,
  type TaskLiveAddress,
} from "../views/spaces/outlines/task-live-view/task-live-view";
import type {
  ProposalOutcome,
  TaskLiveAnswer,
  TaskLiveRecord,
  TaskLiveScene,
  TaskLiveSuggestion,
  TaskLiveVerdict,
} from "../views/spaces/outlines/task-live-view/model";
import type { AnswerRecord } from "../views/spaces/tasks/task-page/use-task";
import { SampleAppFrame } from "./frame-search";
import { Button } from "@lorebay/ui/button";
import { useMedia } from "@lorebay/ui/goal-live-road";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { useContext, useEffect, useMemo, useState } from "react";
import { sharedFrame } from "./frame";
import {
  initialTaskAddress,
  initialTaskAnswer,
  initialTaskSuggestion,
  taskLiveActors,
  taskLiveSample,
  withHarnesses,
  type TaskLiveState,
} from "./task-live";

type StoryProps = {
  state: TaskLiveState;
  scene?: TaskLiveScene;
  linkedAnswers?: {
    records: Readonly<
      Record<string, (AnswerRecord & { pickedAt?: number }) | undefined>
    >;
    onPick: (
      subject: QuestionBinding,
      text?: string,
      optionId?: string,
    ) => void;
  };
  onLinkedVerdict?: (
    version: number,
    outcome: TaskLiveVerdict,
    reason?: string,
  ) => boolean;
  onLinkedNavigate?: (href: string) => void;
  onLinkedBack?: () => void;
  recordFrame?: Pick<typeof sharedFrame, "viewer" | "counts" | "spaces">;
  phone?: boolean;
  addressedChapter?: string;
  addressedRequest?: string;
  readOnly?: boolean;
  quietPrompt?: string;
  askSponsor?: {
    label: string;
    onClick: (trigger: HTMLElement) => void;
    receipt?: string;
  };
};

function receiptTime(at = Date.now()) {
  return new Date(at).toLocaleTimeString("en-US", {
    hour: "numeric",
    minute: "2-digit",
  });
}

type Held = TaskLiveAnswer & { until?: number };

function settleAnswer(answer: Held, at: number): Held {
  if (answer.status !== "held" || answer.until === undefined) return answer;
  const remainingSeconds = Math.ceil((answer.until - at) / 1000);
  if (remainingSeconds <= 0)
    return {
      ...answer,
      status: "recorded",
      remainingSeconds: undefined,
      when: receiptTime(answer.until),
      channel: "on the web",
    };
  return remainingSeconds === answer.remainingSeconds
    ? answer
    : { ...answer, remainingSeconds };
}

function questionFor(scene: TaskLiveScene, id: string) {
  const request = scene.requests.find((item) => item.id === id);
  return request && taskQuestionBinding(world.org.slug, request);
}

function savedAnswers(stored: string, scene: TaskLiveScene) {
  const saved = new Map<string, Held>();
  const at = Date.now();
  for (const [id, value] of new URLSearchParams(stored)) {
    const fields = new URLSearchParams(value);
    const status = fields.get("status");
    const text = fields.get("text");
    const when = fields.get("when");
    const until = Number(fields.get("until"));
    const subject = questionFor(scene, id);
    if (
      subject &&
      fields.get("subject") === questionBindingKey(subject) &&
      text &&
      when &&
      (status === "recorded" || (status === "held" && until > 0))
    ) {
      saved.set(
        id,
        settleAnswer(
          {
            subject,
            optionId: fields.get("option") ?? undefined,
            text,
            when,
            status,
            until: until || undefined,
            channel: fields.get("channel") ?? undefined,
          },
          at,
        ),
      );
    }
  }
  return Object.fromEntries(saved);
}

function encodeAnswers(answers: Readonly<Record<string, Held>>) {
  const stored = new URLSearchParams();
  for (const [id, answer] of Object.entries(answers)) {
    const fields = new URLSearchParams({
      subject: questionBindingKey(answer.subject),
      text: answer.text,
      status: answer.status,
      when: answer.when,
    });
    if (answer.optionId) fields.set("option", answer.optionId);
    if (answer.until) fields.set("until", String(answer.until));
    if (answer.channel) fields.set("channel", answer.channel);
    stored.set(id, fields.toString());
  }
  return stored.toString();
}

function initialStoryAnswers(
  state: TaskLiveState,
  scene: TaskLiveScene,
  storageKey?: string,
): Readonly<Record<string, Held>> {
  if (storageKey) {
    try {
      const stored = window.localStorage.getItem(storageKey);
      if (stored) return savedAnswers(stored, scene);
    } catch {}
  }
  return initialTaskAnswer(state);
}

function StoryView({
  state,
  scene: routedScene,
  linkedAnswers,
  onLinkedVerdict,
  onLinkedNavigate,
  onLinkedBack,
  recordFrame,
  phone: forcedPhone,

  addressedChapter,
  addressedRequest,
  readOnly,
  quietPrompt,
  askSponsor,
}: StoryProps) {
  const initial = useMemo(() => {
    const scene = routedScene ?? taskLiveSample(state);
    return readOnly
      ? { ...scene, canReview: false, canSuggest: false, requests: [] }
      : scene;
  }, [state, readOnly, routedScene]);
  const outlineKey = `lorebay:task-live-outline:${initial.viewer}`;
  const [outlineOrder, setOutlineOrder] = useState<"newest" | "oldest">(() => {
    try {
      if (window.localStorage.getItem(outlineKey) === "oldest") return "oldest";
    } catch {}
    return "newest";
  });
  const storageKey =
    linkedAnswers || ["held", "answered", "answer-race"].includes(state)
      ? undefined
      : `lorebay:task-live-answers:${state}:${initial.spaceId}:${initial.id}:${initial.viewer}`;
  const [address, setAddress] = useState<TaskLiveAddress>(() => ({
    ...initialTaskAddress(state, initial),
    ...(addressedChapter && { chapterId: addressedChapter }),
    ...(addressedRequest &&
      initial.requests.some(({ id }) => id === addressedRequest) && {
        selection: { kind: "request", id: addressedRequest },
      }),
  }));
  const [shortcuts, setShortcuts] = useState(true);
  const [ownAnswers, setAnswers] = useState<Readonly<Record<string, Held>>>(
    () =>
      linkedAnswers ? {} : initialStoryAnswers(state, initial, storageKey),
  );
  const [answerClock, setAnswerClock] = useState(Date.now);
  const sharedRecords = linkedAnswers?.records;
  const sharedAnswers = useMemo(
    () =>
      Object.fromEntries(
        Object.entries(sharedRecords ?? {}).flatMap(([id, record]) => {
          const subject = questionFor(initial, id);
          return record &&
            subject &&
            record.taskId === subject.recordId &&
            record.spaceId === subject.spaceId &&
            record.requestVersion === subject.version
            ? [
                [
                  id,
                  {
                    subject,
                    optionId: record.optionId,
                    text: record.words,
                    status: record.due === undefined ? "recorded" : "held",
                    when:
                      record.pickedAt === undefined
                        ? record.date
                        : receiptTime(record.pickedAt),
                    channel: record.channel,
                    remainingSeconds:
                      record.due === undefined
                        ? undefined
                        : Math.max(
                            1,
                            Math.ceil(
                              (record.due -
                                Math.max(answerClock, record.pickedAt ?? 0)) /
                                1000,
                            ),
                          ),
                  } satisfies TaskLiveAnswer,
                ] as const,
              ]
            : [];
        }),
      ),
    [answerClock, initial, sharedRecords],
  );
  const answers = linkedAnswers ? sharedAnswers : ownAnswers;
  const hasSharedHold = Object.values(sharedRecords ?? {}).some(
    (answer) => answer?.due !== undefined,
  );
  useEffect(() => {
    if (!hasSharedHold) return;
    const timer = window.setInterval(() => {
      setAnswerClock(Date.now());
    }, 250);
    return () => {
      window.clearInterval(timer);
    };
  }, [hasSharedHold]);
  const [verdict, setVerdict] = useState<{
    outcome: TaskLiveVerdict;
    reason?: string;
    when: string;
  }>();
  const [proposal, setProposal] = useState<ProposalOutcome | undefined>(() => {
    const binding = initial.proposal?.knowledge?.binding;
    return state === "proposal-decided" && binding
      ? { binding, outcome: "approved" }
      : undefined;
  });
  const [suggestion, setSuggestion] = useState<TaskLiveSuggestion | undefined>(
    () => initialTaskSuggestion(state),
  );
  const [arrivals, setArrivals] = useState(initial.newCheckpoints ?? 0);
  const [offline, setOffline] = useState(state === "offline");
  const [back, setBack] = useState(false);
  const [location, setLocation] = useState("");
  const [announcement, setAnnouncement] = useState("");
  const webBase = sampleStoryWebBase(useContext(FrameWebBase));
  const narrow = useMedia("(max-width: 700px)");
  const phone = forcedPhone || narrow;
  const missing = state === "not-found" || state === "no-access";
  const unavailable = missing || offline;

  useEffect(() => {
    if (storageKey) {
      try {
        window.localStorage.setItem(storageKey, encodeAnswers(ownAnswers));
      } catch {}
    }
    if (
      !Object.values(ownAnswers).some(
        ({ status, until }) => status === "held" && until !== undefined,
      )
    )
      return;
    const timer = window.setInterval(() => {
      const at = Date.now();
      setAnswers((current) => {
        const entries = Object.entries(current).map(
          ([id, answer]) => [id, settleAnswer(answer, at)] as const,
        );
        return entries.some(([id, answer]) => answer !== current[id])
          ? Object.fromEntries(entries)
          : current;
      });
    }, 250);
    return () => {
      window.clearInterval(timer);
    };
  }, [ownAnswers, storageKey]);

  const scene = useMemo<TaskLiveScene>(() => {
    const chapters = initial.chapters;
    const newest = chapters.at(-1);
    const routeParams = matchRoute(initial.href)?.params;
    const requestHref = (key: string) =>
      routeParams?.namespace && routeParams.space
        ? routePath("request", {
            namespace: routeParams.namespace,
            space: routeParams.space,
            key,
          })
        : undefined;
    const records = initial.requests.map<TaskLiveRecord>((question) => {
      const answer = answers[question.id];
      const keyHref = requestHref(question.id);
      return answer?.status === "recorded"
        ? {
            id: `answer:${question.id}`,
            key: question.id,
            keyHref,
            title: answer.text,
            kind: "answer",
            actor: question.answerer,
            mark: "Answered",
            revision: 1,
            when: answer.when,
            detail: `“${question.title}” · ${answer.channel ?? "on the web"}`,
          }
        : {
            id: `request:${question.id}`,
            key: question.id,
            keyHref,
            title: question.short,
            kind: "event",
            actor: question.asker,
            mark: "Question opened",
            revision: 1,
            when: newest?.time ?? initial.started,
            detail: question.title,
          };
    });
    if (proposal && initial.proposal)
      records.push({
        id: "P-1",
        key: "P-1",
        title: initial.proposal.target,
        kind: "proposal",
        revision: 1,
        actor: initial.proposal.approver,
        when: "11:02 AM",
        mark: proposal.outcome === "approved" ? "Approved" : "Declined",
        detail: initial.proposal.effect,
      });
    if (verdict)
      records.push({
        id: "E-15",
        key: "E-15",
        title:
          verdict.outcome === "returned"
            ? "Changes requested · Attempt 3"
            : `Version ${String(initial.version)} ${verdict.outcome}`,
        kind: verdict.outcome === "returned" ? "attempt" : "event",
        revision: 1,
        actor: initial.viewer,
        when: verdict.when,
        detail: verdict.reason,
      });
    if (suggestion && suggestion.status !== "Sent")
      records.push({
        id: "S-1",
        key: "S-1",
        title: suggestion.text,
        kind: "event",
        actor: initial.agent,
        revision: 1,
        when: suggestion.receipts.at(-1)?.when ?? "10:41 AM",
        mark: suggestion.status,
      });
    const outstanding = initial.requests.some(
      ({ id }) => answers[id]?.status !== "recorded",
    );
    const ended =
      verdict?.outcome === "accepted" || verdict?.outcome === "declined";
    return {
      ...initial,
      chapters:
        records.length && newest
          ? [
              ...chapters.slice(0, -1),
              { ...newest, records: [...newest.records, ...records] },
            ]
          : chapters,
      status: ended
        ? verdict.outcome === "accepted"
          ? "Done"
          : "Declined"
        : verdict?.outcome === "returned" ||
            (initial.status === "Waiting on a person" && !outstanding)
          ? "Working"
          : initial.status,
      newCheckpoints: arrivals,
      canReview: initial.canReview && !verdict,
      canSuggest: initial.canSuggest || verdict?.outcome === "returned",
      terminal: ended ? "done" : initial.terminal,
      attempt:
        verdict?.outcome === "returned" ? initial.attempt + 1 : initial.attempt,
      verdict: verdict?.outcome ?? initial.verdict,
      verdictReason: verdict?.reason ?? initial.verdictReason,
      verdictWhen: verdict?.when ?? initial.verdictWhen,
      verdictBy: verdict ? initial.viewer : initial.verdictBy,
    };
  }, [initial, answers, proposal, verdict, suggestion, arrivals]);

  function navigate(address: string) {
    const href = sampleNavigationAddress(webBase, address, frame)?.href;
    if (!href) return;
    if (onLinkedNavigate) {
      onLinkedNavigate(href);
      return;
    }
    setLocation(href);
    if (href === routePath("namespace", { namespace: "rowanfield" }))
      setBack(true);
    if (href === scene.notice?.destination?.href && state === "expired-version")
      setAddress((old) => ({ ...old, version: scene.version }));
  }

  function answer(subject: QuestionBinding, text: string, optionId?: string) {
    const id = subject.requestId;
    if (!matchedQuestion(questionFor(scene, id), subject, optionId)) return;
    if (linkedAnswers) {
      linkedAnswers.onPick(subject, text, optionId);
      return;
    }
    const at = Date.now();
    setAnswers((previous) =>
      previous[id]
        ? previous
        : {
            ...previous,
            [id]: {
              subject,
              optionId,
              text,
              status: optionId ? "held" : "recorded",
              when: receiptTime(at),
              remainingSeconds: optionId ? 10 : undefined,
              until: optionId ? at + 10_000 : undefined,
            },
          },
    );
  }
  function undo({ subject, optionId }: QuestionPick) {
    const id = subject.requestId;
    const current = answers[id];
    if (
      !current ||
      current.status !== "held" ||
      current.optionId !== optionId ||
      !matchedQuestion(questionFor(scene, id), subject, optionId)
    )
      return;
    if (linkedAnswers) {
      linkedAnswers.onPick(subject);
      return;
    }
    const at = Date.now();
    setAnswers((previous) => {
      const answer = previous[id];
      if (
        !answer ||
        answer.status !== "held" ||
        answer.optionId !== optionId ||
        !matchedQuestion(answer.subject, subject, optionId)
      )
        return previous;
      const settled = settleAnswer(answer, at);
      if (settled.status === "recorded") return { ...previous, [id]: settled };
      return Object.fromEntries(
        Object.entries(previous).filter(([key]) => key !== id),
      );
    });
  }
  const routedReader = useSpaceStoryReader();
  const readerId =
    routedReader?.access.id ??
    scene.viewerId ??
    person(scene.viewer)?.id ??
    scene.viewer;
  const ownsQuestion = (question: TaskLiveScene["requests"][number]) =>
    question.answererId
      ? question.answererId === readerId
      : question.answerer === scene.viewer;
  const count =
    scene.requests.filter(
      (question) =>
        ownsQuestion(question) && answers[question.id]?.status !== "recorded",
    ).length + Number(scene.canReview);
  const routeScope = useContext(SampleRouteScope);
  const writable =
    !readOnly &&
    (routedReader?.writable ?? (scene.canSuggest || scene.canReview)) &&
    !unavailable &&
    state !== "loading";
  const pinReader = storyPinReader(routedReader?.access.id, scene.viewer);
  const shareRole =
    routedReader?.access.role ??
    (pinReader.id === "elena" ? "Owner" : "Viewer");
  const livePinRecord = taskLivePin(scene, routedReader?.spaceId);
  const pin = useStoryRecordPin(
    livePinRecord,
    pinReader,
    {
      readable: !unavailable && state !== "loading",
      writable,
      lead: shareRole === "Owner" || shareRole === "Admin",
    },
    state === "viewer" ? colleaguePin(livePinRecord) : undefined,
  );
  const frame = {
    ...sharedFrame,
    ...recordFrame,
    ...intersectSampleRouteScope(routeScope, sharedFrame),
  };
  const story = (
    <>
      <TaskLiveView
        webBase={webBase}
        navigation={sampleNavigation(frame, navigate, writable)}
        namespace={world.org.slug}
        spaceId={scene.spaceId}
        spaceSlug={matchRoute(scene.href)?.params.space ?? scene.spaceId}
        taskId={scene.id}
        taskKey={scene.key}
        readerId={readerId}
        pin={pin}
        scene={withHarnesses(scene)}
        address={address}

        phone={phone}
        actors={taskLiveActors}
        shortcuts={shortcuts}
        availability={
          missing
            ? "unavailable"
            : offline
              ? "offline"
              : state === "loading"
                ? "loading"
                : undefined
        }
        answers={answers}
        proposalOutcome={proposal}
        suggestion={suggestion}
        initiallyPaused={state === "paused"}
        initiallyResumedCheckpoints={state === "resumed" ? arrivals : undefined}
        outlineOrder={outlineOrder}
        onOutlineOrderChange={(order) => {
          setOutlineOrder(order);
          try {
            window.localStorage.setItem(outlineKey, order);
          } catch {}
        }}
        onAddressChange={setAddress}
        onBack={() => {
          if (onLinkedBack) onLinkedBack();
          else navigate(routePath("namespace", { namespace: "rowanfield" }));
        }}
        onRetry={() => {
          setOffline(false);
        }}
        onNavigate={navigate}
        onCopyLink={() => {}}
        canAnswer={(id) =>
          scene.canSuggest &&
          scene.requests.some((ask) => ask.id === id && ownsQuestion(ask))
        }
        canDecideProposal={
          scene.canSuggest && scene.proposal?.approver === scene.viewer
        }
        quietPrompt={quietPrompt}
        askSponsor={askSponsor}
        onAnswer={answer}
        onUndo={undo}
        onProposal={({ binding, operation }) => {
          const outcome =
            operation === "approve_knowledge" ? "approved" : "declined";
          setProposal({ binding, outcome });
          setAnnouncement(`Proposal ${outcome}`);
        }}
        onVerdict={(version, outcome, reason) => {
          if (onLinkedVerdict) {
            if (!onLinkedVerdict(version, outcome, reason)) return;
          } else setVerdict({ outcome, reason, when: receiptTime() });
          setAnnouncement(`Version ${String(scene.version)} ${outcome}`);
        }}
        onSuggest={(id, revision, text) => {
          setSuggestion({
            id: "S-1",
            taskId: scene.id,
            spaceId: scene.spaceId,
            readerId,
            author: { id: readerId, name: scene.viewer, kind: "person" },
            canWithdraw: true,
            text,
            anchor: { id, revision },
            status: "Sent",
            receipts: [{ stage: "Sent", when: receiptTime() }],
          });
        }}
        onWithdraw={(subject) => {
          setSuggestion((current) =>
            current?.id === subject.id &&
            current.taskId === subject.taskId &&
            current.spaceId === subject.spaceId &&
            current.author.id === subject.authorId &&
            current.anchor.id === subject.anchor.id &&
            current.anchor.revision === subject.anchor.revision
              ? undefined
              : current,
          );
        }}
        onMarkSeen={(throughChapterId) => {
          const through = scene.chapters.findIndex(
            ({ id }) => id === throughChapterId,
          );
          setArrivals((current) =>
            Math.min(current, scene.chapters.length - through - 1),
          );
          setAnnouncement("");
        }}
      />
      {announcement && (
        <VisuallyHidden role="status">{announcement}</VisuallyHidden>
      )}
      {location && <output hidden>{location}</output>}
    </>
  );
  const spaceId = unavailable
    ? undefined
    : recordFrame
      ? (routedReader?.spaceId ??
        frame.spaces.find(({ href }) => scene.href.startsWith(href + "/"))?.id)
      : state === "moved"
        ? "ops"
        : "crew";
  const space = frame.spaces.find(({ id }) => id === spaceId);
  const framed = (
    <FrameWebBase.Provider value={webBase}>
      <SampleAppFrame
        {...frame}
        area="spaces"
        spaceId={spaceId}
        section={unavailable ? undefined : "tasks"}
        counts={
          unavailable
            ? sampleCounts(0)
            : (recordFrame?.counts ?? sampleCounts(count, frame.spaces))
        }
        spaces={
          recordFrame?.spaces ??
          frame.spaces.map((item) => ({
            ...item,
            waiting: item.id === spaceId && !unavailable ? count : 0,
          }))
        }
        breadcrumb={
          unavailable || !space
            ? undefined
            : {
                ancestors: [
                  { label: space.name, href: space.href },
                  { label: "Tasks", href: space.href + "/tasks" },
                  { label: scene.key, href: scene.href },
                ],
                current: "Live view",
              }
        }
        onNavigate={navigate}
        onSignOut={() => {
          navigate(routePath("sign_in"));
        }}
        singleKeyShortcuts={shortcuts}
        onSingleKeyShortcutsChange={setShortcuts}
        scrollPhoneWorkspace
        phonePage={phone ? "full" : undefined}
      >
        {back ? (
          <section>
            <h1>Spaces</h1>
            <Button
              onClick={() => {
                setBack(false);
              }}
            >
              Back to Live view
            </Button>
          </section>
        ) : (
          story
        )}
      </SampleAppFrame>
    </FrameWebBase.Provider>
  );
  return <SpaceStoryLinks navigate={navigate}>{framed}</SpaceStoryLinks>;
}

function TaskOutlineStory(props: StoryProps) {
  return <StoryView key={props.state} {...props} />;
}

export const TaskLiveStory = withStoryPins(TaskOutlineStory);
