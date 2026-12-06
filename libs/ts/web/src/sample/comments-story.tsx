"use client";
import { sampleNavigation } from "./frame";
import { routePath } from "../routes";
import { FrameWebBase } from "../shell/app-frame";
import { useSampleCopy } from "./frame-search";

import { withStoryPins } from "./story-pin-controls";
import { KnowledgeView } from "../views/spaces/knowledge/library/knowledge-view";
import {
  TaskPageView,
  type TaskPageViewProps,
} from "../views/spaces/tasks/task-page/task-page-view";
import { SampleAppFrame } from "./frame-search";
import { AddressStateView } from "../shell/not-found/address-state-view";
import { Button } from "@lorebay/ui/button";
import { world } from "@lorebay/ui/story-data";
import { useContext, useState, useSyncExternalStore } from "react";
import {
  commentExamples,
  useCommentsStory,
  type CommentHost,
  type CommentScenario,
} from "./comments";
import { FileViewStory } from "./file-view-story";
import { SpaceStoryLinks } from "./space-story-route";
import { sharedFrame } from "./frame";
import {
  knowledgeDate,
  knowledgeSample,
  sampleKnowledgeCopy,
} from "./knowledge";
import { requiredFixture } from "./required-fixture";
import { fileFixtures } from "./space-files";
import { taskSample } from "./task";
import styles from "./comments-story.module.css";

const crew = requiredFixture(
  world.spaces.find(({ id }) => id === "crew"),
  "Crew launch",
);
const spaceHref = routePath("space", {
  namespace: world.org.slug,
  space: crew.id,
});
const entry = knowledgeSample("reference");
const files = fileFixtures("default");
const faq = requiredFixture(
  files.find(({ id }) => id === "faq"),
  "Crew FAQ",
);
const phoneViewport =
  "(max-width: 640px), (max-width: 1024px) and (max-height: 480px)";
const noop = () => undefined;

function phoneSubscription(listener: () => void) {
  const query = matchMedia(phoneViewport);
  query.addEventListener("change", listener);
  return () => {
    query.removeEventListener("change", listener);
  };
}

function CommentsScenario({
  host,
  state,
}: {
  host: CommentHost;
  state: CommentScenario;
}) {
  const responsive = useSyncExternalStore(
    phoneSubscription,
    () => matchMedia(phoneViewport).matches,
    () => false,
  );
  return (
    <div data-comments-host={host} data-comments-state={state}>
      <StoryPage
        key={`${host}-${state}`}
        host={host}
        state={state}
        phone={responsive || state === "phone"}
      />
    </div>
  );
}

function StoryPage({
  host,
  state,
  phone,
}: {
  host: CommentHost;
  state: CommentScenario;
  phone: boolean;
}) {
  const example = commentExamples[host];
  const latest =
    host !== "file" && ["versions", "linked", "mention-inbox"].includes(state)
      ? 3
      : 2;
  const [version, setVersion] = useState(latest);
  const { record, viewer, canWriteInSpace, setLinked, update, quote } =
    useCommentsStory(host, state, version, latest);
  const [inbox, setInbox] = useState(state === "mention-inbox");
  const [wentBack, setWentBack] = useState(false);
  const [location, setLocation] = useState(entry.initial);
  const [query, setQuery] = useState("");
  const [tab, setTab] = useState<TaskPageViewProps["tab"]>("result");
  const [resultFile, setResultFile] = useState<string>();
  const [preview, setPreview] = useState<string | null>(null);
  const [chapter, setChapter] = useState<number>();
  const [fileCommentsOpen, setFileCommentsOpen] = useState(false);
  const [shortcuts, setShortcuts] = useState(true);
  const readingLocation =
    (state === "unavailable" || state === "hidden-link") && wentBack;
  const showInbox = inbox && update;
  const noRecord = Boolean(record.unavailableLink && !wentBack);
  const frame = sharedFrame;
  const staleEntryResponse =
    state === "previous-entry-link" && location.entryId !== example.id;
  const offeredRecord =
    readingLocation || staleEntryResponse
      ? { ...record, unavailableLink: staleEntryResponse }
      : record;

  const webBase = useContext(FrameWebBase);
  const copy =
    host === "entry" && !showInbox && !noRecord
      ? sampleKnowledgeCopy(webBase, crew.id, entry.root, location)
      : undefined;
  const clipboard = useSampleCopy(phone, copy);

  function onKnowledgeAction(action: string) {
    if (action === "/copy-link") {
      if (copy) void clipboard.copy(copy);
    } else navigate(action);
  }

  function navigate(href: string) {
    if (href.endsWith(routePath("inbox"))) setInbox(true);
    else if (href.startsWith(spaceHref)) setInbox(false);
  }

  if (host === "file" && !showInbox) {
    return (
      <FileViewStory
        state="default"

        phone={phone}
        recordHref={faq.href}
        records={files}
        context={{
          authority: {
            name: viewer.name,
            role:
              state === "viewer"
                ? "Viewer"
                : state.startsWith("owner")
                  ? "Owner"
                  : "Contributor",
            writable: canWriteInSpace,
          },
          readOnly: Boolean(record.readOnlyReason),
          onRetry: record.onRetry ?? noop,
        }}
        commentStory={{
          viewer,
          comments: { fileId: faq.id, record: offeredRecord },
          onVersionChange: setVersion,
        }}
      />
    );
  }

  const canceled = state === "canceled";
  const checkpoint = state === "checkpoint";
  const taskState = canceled
    ? "canceled"
    : checkpoint
      ? "working"
      : "accepted-others";
  const task = taskSample(taskState, phone, false, true, [taskState]);
  const resultComments =
    host === "result" && !checkpoint && !showInbox
      ? { ...offeredRecord, recordId: task.scene.id }
      : undefined;
  const earlier =
    version === latest
      ? task
      : taskSample("review-v1", phone, false, false, ["review-v1"]);
  const page = (
    <SampleAppFrame
      {...frame}
      viewer={{ ...viewer }}
      origin={{
        phone,
        access: {
          id: viewer.id,
          role:
            state === "viewer"
              ? "Viewer"
              : state.startsWith("owner")
                ? "Owner"
                : "Contributor",
          availability: canWriteInSpace ? "ready" : "read-only",
        },
      }}
      spaceId={noRecord || showInbox ? undefined : crew.id}
      section={host === "entry" ? "knowledge" : "tasks"}
      breadcrumb={
        noRecord || showInbox
          ? undefined
          : {
              ancestors:
                host === "result"
                  ? [
                      { label: crew.name, href: spaceHref },
                      { label: "Tasks", href: spaceHref + "/tasks" },
                    ]
                  : [{ label: crew.name, href: spaceHref }],
              current: host === "result" ? example.label : "Knowledge",
            }
      }
      spacePageLayout={host !== "result"}
      scrollPhoneWorkspace={
        tab !== "result" ||
        !resultComments ||
        Boolean(resultComments.unavailableLink)
      }

      singleKeyShortcuts={shortcuts}
      onSingleKeyShortcutsChange={setShortcuts}
      onNavigate={navigate}
      onSignOut={noop}
    >
      {showInbox ? (
        <section className={styles.inbox}>
          <h1>Inbox</h1>
          <Button
            variant="secondary"
            className={styles.update}
            onClick={() => {
              setInbox(false);
              setVersion(latest);
              setLinked(update.commentId);
            }}
          >
            <span className={styles.quote}>
              <b>Maya mentioned you on {example.named}</b>
              <span>{quote}</span>
            </span>
          </Button>
        </section>
      ) : host === "entry" ? (
        <KnowledgeView
          navigation={sampleNavigation(frame, navigate, canWriteInSpace)}
          namespace={world.org.slug}
          spaceId={crew.id}
          spaceSlug={crew.id}
          root={entry.root}
          location={location}
          query={query}
          phone={phone}

          asOf={knowledgeDate}
          canEdit={canWriteInSpace}
          canReview={canWriteInSpace}
          canFix={canWriteInSpace}
          canSeeProposed={canWriteInSpace}
          spacePageLayout
          spaceName={crew.name}
          entryComments={{ entryId: example.id, record: offeredRecord }}
          onLocation={setLocation}
          onQuery={setQuery}
          onReview={noop}
          onHealth={noop}
          onFix={noop}
          onAction={onKnowledgeAction}
          onBackToSpaces={() => {
            setWentBack(true);
          }}
        />
      ) : host === "result" ? (
        <TaskPageView
          navigation={sampleNavigation(frame, navigate, canWriteInSpace)}
          namespace={world.org.slug}
          spaceId={crew.id}
          spaceSlug={crew.id}
          {...task}
          taskId={task.scene.id}
          taskKey={task.scene.key}
          layout="page"
          scene={{
            ...task.scene,
            viewer: viewer.name,
            comments: state === "passage-notes" ? task.fileComments.length : 0,
          }}
          device={phone ? "phone" : "desktop"}
          version={version}
          latestVersion={latest}
          resultVersions={
            state === "versions" ? [latest, latest - 1] : undefined
          }
          resultComments={resultComments}
          canAct={false}
          canAccept={false}
          canDecideResult={false}
          canRequestReview={false}
          availability={record.readOnlyReason ? "read-only" : "ready"}
          documents={canceled ? task.documents : earlier.documents}
          reading={earlier.reading}
          content={{ ...task.content, history: undefined }}
          fileComments={state === "passage-notes" ? task.fileComments : []}
          showComments={fileCommentsOpen}
          tab={tab}
          onTabChange={setTab}
          resultFile={resultFile}
          onResultFileChange={setResultFile}
          previewFile={preview}
          onPreviewFileChange={setPreview}
          chapter={chapter}
          onChapterChange={setChapter}
          onLatest={() => {
            setVersion(latest);
          }}
          onVersionChange={setVersion}
          onStepUpChange={noop}
          onDecisionOpenChange={noop}
          onDialogChange={noop}
          onShowCommentsChange={setFileCommentsOpen}
          onTest={noop}
          onReview={noop}
          onCancel={noop}
          onAnswer={noop}
          onUndoAnswer={noop}
          onRetry={noop}
          onVerdict={() => false}
          onBack={() => {
            setWentBack(true);
          }}
          navigate={navigate}
        />
      ) : (
        <AddressStateView
          state="unknown"
          phone={phone}
          onBack={() => {
            setWentBack(true);
          }}
        />
      )}
      {clipboard.fallback}
    </SampleAppFrame>
  );
  return <SpaceStoryLinks navigate={navigate}>{page}</SpaceStoryLinks>;
}

export const CommentsStory = withStoryPins(CommentsScenario);
