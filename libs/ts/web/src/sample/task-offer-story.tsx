import { useTranslations } from "#translator";
import { world } from "@lorebay/ui/story-data";
import { useState } from "react";
import { routePath } from "../routes";
import { ConnectAiCard } from "../views/agents/connect-ai/connect-ai";
import { claimOfferAction } from "../views/spaces/tasks/task-page/offer-claim";
import type { OfferDraft } from "../views/spaces/tasks/task-page/offer-dialog";
import { TaskPageView } from "../views/spaces/tasks/task-page/task-page-view";
import { sampleNavigation, sharedFrame } from "./frame";
import { SampleAppFrame } from "./frame-search";
import { requests } from "./inbox";
import { agentServer, joinTargets, joinTools } from "./people";
import { requiredFixture } from "./required-fixture";
import { taskSample } from "./task";
import { taskAddress, taskShortLink } from "./task-address";
import { sampleBases } from "./ways-in";

export type OfferStoryState =
  | "give"
  | "lapsed"
  | "empty"
  | "handover"
  | "offered"
  | "question"
  | "taken"
  | "connect";

const noop = () => {};
export const offerStoryPerson = {
  name: requiredFixture(
    world.people.find(({ id }) => id === "dana"),
    "a task recipient",
  ).name,
  id: "6596a94e-1f66-44bb-ab80-40e3e7d94aae",
  username: "dana-brooks",
};
const people = [
  offerStoryPerson,
  { ...world.worstCase.long, username: "alexandra" },
];
const question = requiredFixture(
  requests.find(({ kind }) => kind === "Question"),
  "a request question",
);

export function TaskOfferStory({
  state,
  phone = false,
}: {
  state: OfferStoryState;
  phone?: boolean;
}) {
  const t = useTranslations();
  const sample = taskSample(
    state === "lapsed"
      ? "claim-lapsed"
      : state === "handover"
        ? "working"
        : "planned",
    phone,
    false,
    false,
    [],
  );
  const waiting = taskSample("waiting", phone, false, false, []).scene.ask;
  const [decisionOpen, setDecisionOpen] = useState(false);
  const [sentTo, setSentTo] = useState<string>();
  const [draft, setDraft] = useState<OfferDraft>();
  const scene = {
    ...sample.scene,
    ask:
      state === "question" && waiting
        ? {
            ...waiting,
            taskId: sample.scene.id,
            spaceId: sample.scene.spaceId,
            kind: "answer" as const,
            forReader: true,
            canDecide: true,
            version: 1,
            blocking: false,
            title: `Will you take ${sample.scene.key}?`,
            who: sample.scene.sponsor,
            note: sample.content.planned?.brief,
            short: `Will you take ${sample.scene.key}?`,
            optionOnly: true,
            options: [
              { id: "take", label: "Take it" },
              { id: "decline", label: "No thanks" },
            ],
          }
        : undefined,
  };
  const taskHref = taskAddress({ key: scene.key, space: scene.space });
  const joinTarget = joinTargets().find(({ id }) => id === scene.spaceId);
  const link = taskShortLink(scene.key);
  const requestHref = `${taskHref}?request=${question.id}`;
  const taking = state === "taken" || state === "connect";
  const offerFact =
    state === "offered" || state === "question" || taking || sentTo
      ? {
          id: `wait-${question.id}`,
          label: taking ? "Taken by" : "Offered to",
          value: sentTo ?? offerStoryPerson.name,
          who: sentTo ?? offerStoryPerson.name,
          refParts: [question.id],
          href: requestHref,
          keepSub: true,
        }
      : undefined;
  const claim =
    state === "taken"
      ? claimOfferAction(
          t,
          { key: scene.key, id: scene.id, spaceId: scene.spaceId },
          link,
        )
      : undefined;
  return (
    <SampleAppFrame
      {...sharedFrame}
      section="tasks"
      spaceId={scene.spaceId}
      phonePage={phone ? "full" : undefined}
      scrollPhoneWorkspace
      singleKeyShortcuts={false}
      breadcrumb={{
        ancestors: [
          {
            label: "Tasks",
            href: routePath("tasks", {
              namespace: world.org.slug,
              space: scene.space,
            }),
          },
        ],
        current: scene.title,
      }}
      onNavigate={noop}
      onCreateSpace={noop}
      onSignOut={noop}
    >
      <TaskPageView
        {...sample}
        scene={{
          ...scene,
          facts: offerFact ? [...scene.facts, offerFact] : scene.facts,
        }}
        navigation={sampleNavigation(sharedFrame, undefined, true)}
        namespace={world.org.slug}
        webBase={sampleBases.web}
        spaceId={scene.spaceId}
        spaceSlug={scene.space}
        taskId={scene.id}
        taskKey={scene.key}
        taskHref={taskHref}
        layout="page"
        canAct
        canAnswer
        offer={
          state === "give" ||
          state === "lapsed" ||
          state === "empty" ||
          state === "handover"
            ? {
                mode: state === "handover" ? "by_agent" : "by_hand",
                people: state === "empty" ? [] : people,
                link,
                draft,
                pending: false,
                sentTo,
                open: (mode) => {
                  setDraft({ mode, note: "" });
                  setSentTo(undefined);
                },
                close: () => {
                  setDraft(undefined);
                },
                update: setDraft,
                retryPeople: noop,
                send: async ({ name }) => {
                  await Promise.resolve();
                  setDraft(undefined);
                  setSentTo(name);
                },
              }
            : undefined
        }
        decisionOpen={decisionOpen}
        onDecisionOpenChange={setDecisionOpen}
        onAnswer={async () => {
          await Promise.resolve();
          return { ok: true };
        }}
        claimOffer={claim}
        offerConnect={
          state === "connect" && (
            <ConnectAiCard
              organization={world.org.name}
              tools={joinTools(agentServer)}
              phone={phone}
              address={sampleBases.web.replace(/^https:\/\//u, "") + taskHref}
              prompt={joinTarget?.prompt}
              space={joinTarget?.name}
              onChoose={noop}
            />
          )
        }
        onTabChange={noop}
        onPreviewFileChange={noop}
        onResultFileChange={noop}
        onVersionChange={noop}
        onChapterChange={noop}
        onStepUpChange={noop}
        onDialogChange={noop}
        onUndoAnswer={() => Promise.resolve({ ok: true })}
        navigate={noop}
        onRetry={noop}
        onLatest={noop}
        onVerdict={() => false}
        onReview={noop}
        onTest={noop}
        onCancel={noop}
      />
    </SampleAppFrame>
  );
}
