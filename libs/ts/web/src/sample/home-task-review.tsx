"use client";

import { world } from "@lorebay/ui/story-data";
import { sampleNavigation, sharedFrame } from "./frame";

import { TaskReviewSheet } from "../views/spaces/tasks/task-page/task-review-sheet";
import type {
  Mode,
  TabId,
  Verdict,
} from "../views/spaces/tasks/task-page/use-task";
import { useContext, useState } from "react";
import { SampleRouteScope } from "./sample-destination";
import { useSpaceStoryReader } from "./story-reader";
import { taskSample } from "./task";

export function HomeTaskReview({
  phone,
  onClose,
  onNavigate,
  onVerdict,
}: {
  phone: boolean;
  onClose: () => void;
  onNavigate: (href: string) => void;
  onVerdict: (verdict: Verdict, version: number, reason?: string) => void;
}) {
  const scope = useContext(SampleRouteScope);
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
  return (
    <TaskReviewSheet
      {...sample}
      navigation={sampleNavigation(
        { ...sharedFrame, ...scope },
        onNavigate,
        writable,
      )}
      namespace={world.org.slug}
      spaceId={sample.scene.spaceId}
      spaceSlug={sample.scene.space}
      taskId={sample.scene.id}
      taskKey={sample.scene.key}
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
      onVerdict={(verdict, readVersion, reason) => {
        if (readVersion !== sample.version) return false;
        onVerdict(verdict, readVersion, reason);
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
