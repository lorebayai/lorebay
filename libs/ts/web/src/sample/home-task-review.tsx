"use client";

import { world } from "@lorebay/ui/story-data";
import { FrameWebBase } from "../shell/app-frame";
import { allowedRouteHref } from "../shell/route-navigation";
import { sampleNavigation, sharedFrame } from "./frame";

import type { Request } from "../views/spaces/requests/request";
import { TaskReviewSheet } from "../views/spaces/tasks/task-page/task-review-sheet";
import type {
  Mode,
  TabId,
  TaskPageViewProps,
  Verdict,
} from "../views/spaces/tasks/task-page/use-task";
import { useContext, useState } from "react";
import { stepUpRecords } from "./people-step-up";
import { SampleRouteScope } from "./sample-destination";
import { roomTaskRecords } from "./space-story-route";
import { useSpaceStoryReader } from "./story-reader";
import type { StorySession } from "./story-session";
import { taskSample } from "./task";

export function HomeTaskReview({
  request,
  session,
  phone,
  onClose,
  onNavigate,
  onVerdict,
}: {
  request: Request;
  session: StorySession;
  phone: boolean;
  onClose: () => void;
  onNavigate: (href: string) => void;
  onVerdict: (...decision: Parameters<TaskPageViewProps["onVerdict"]>) => void;
}) {
  const scope = useContext(SampleRouteScope);
  const webBase = useContext(FrameWebBase);
  const writable = useSpaceStoryReader()?.writable ?? true;
  const [sample] = useState(() =>
    taskSample("review", phone, false, false, ["review"]),
  );
  const [tab, setTab] = useState<TabId>(sample.tab);
  const [version, setVersion] = useState(sample.version);
  const [mode, setMode] = useState<Mode>(sample.mode);
  const [decisionOpen, setDecisionOpen] = useState(false);
  const [previewFile, setPreviewFile] = useState<string | null>(null);
  const [resultFile, setResultFile] = useState<string>();
  const [chapter, setChapter] = useState<number>();
  const [dialog, setDialog] = useState<Verdict | null>(null);
  const [showComments, setShowComments] = useState(false);
  const [tested, setTested] = useState(sample.tested);
  const { id: requestId, namespace, target, subject } = stepUpRecords.result;
  const { id: taskId, key: taskKey, spaceId } = sample.scene;
  const result =
    request.id === requestId &&
    request.kind === "Review" &&
    request.target.section === "tasks" &&
    request.target.spaceId === spaceId &&
    request.target.objectKey === taskKey &&
    request.target.href === sample.taskHref &&
    request.submittedVersion === sample.version &&
    namespace === world.org.slug &&
    target.section === "tasks" &&
    target.spaceId === spaceId &&
    target.objectId === taskId &&
    target.objectKey === taskKey &&
    subject.taskId === taskId &&
    subject.boundVersion === sample.version &&
    subject.result.task.result.version === sample.version
      ? { spaceId, taskId, review: subject.result }
      : undefined;
  const navigation = sampleNavigation(
    { ...sharedFrame, ...scope },
    onNavigate,
    writable,
  );
  const duplicateTaskKeys =
    result && writable
      ? new Set(
          roomTaskRecords(session, spaceId).flatMap((task) =>
            task.spaceId === spaceId &&
            task.id &&
            allowedRouteHref(webBase, navigation, task.href, "task", {
              spaceId,
              params: { namespace, space: sample.scene.space, key: task.key },
            })
              ? [task.key]
              : [],
          ),
        )
      : undefined;
  return (
    <TaskReviewSheet
      {...sample}
      availability={result ? sample.availability : "no-access"}
      navigation={navigation}
      duplicateTaskKeys={duplicateTaskKeys}
      namespace={world.org.slug}
      spaceId={spaceId}
      spaceSlug={sample.scene.space}
      taskId={taskId}
      taskKey={taskKey}
      result={result}
      onClose={onClose}
      canDecideResult={writable}
      nameVerdictVersion
      tab={tab}
      onTabChange={setTab}
      version={version}
      tested={version === 1 ? sample.earlierTested : tested}
      onVersionChange={setVersion}
      mode={mode}
      onModeChange={setMode}
      decisionOpen={decisionOpen}
      onDecisionOpenChange={setDecisionOpen}
      previewFile={previewFile}
      onPreviewFileChange={setPreviewFile}
      resultFile={resultFile}
      onResultFileChange={setResultFile}
      chapter={chapter}
      onChapterChange={setChapter}
      dialog={dialog}
      onDialogChange={setDialog}
      showComments={showComments}
      onShowCommentsChange={setShowComments}
      onStepUpChange={() => undefined}
      navigate={onNavigate}
      onBack={onClose}
      onRetry={() => undefined}
      onLatest={() => {
        setVersion(sample.version);
      }}
      onVerdict={(verdict, readVersion, reason, details) => {
        if (!result || readVersion !== sample.version) return false;
        onVerdict(verdict, readVersion, reason, details);
        onClose();
        return true;
      }}
      onAnswer={() => undefined}
      onUndoAnswer={() => undefined}
      onReview={() => undefined}
      onTest={(id, state, evidence) => {
        setTested((items) =>
          items.map((item) =>
            item.id === id
              ? {
                  ...item,
                  state,
                  who: sample.scene.viewer,
                  when: "just now",
                  words: evidence,
                }
              : item,
          ),
        );
      }}
      onCancel={() => undefined}
    />
  );
}
