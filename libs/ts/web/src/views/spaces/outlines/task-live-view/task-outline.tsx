"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { Icon } from "@lorebay/ui/icon";
import {
  GoalOutline,
  type Chapter,
  type GoalOutlineProps,
  type LiveNowStep,
  type LiveQuietState,
  type LiveStep,
  type RoadActor,
} from "@lorebay/ui/goal-live-road";
import { ChevronRight, CircleCheck, CircleDashed, CircleX } from "lucide-react";
import { useState, type ReactNode } from "react";
import type { SceneNavigation } from "../../../../shell/route-navigation";
import { PromptCopyAction } from "../../prompt-copy-action";
import { ChecksFold } from "../../tasks/task-page/checks-fold";
import { checkedWords } from "../../tasks/task-page/use-task";
import { TaskFold } from "../../tasks/tasks-list/task-fold";
import { ChapterBody } from "./chapter-body";
import {
  checkpointTally,
  isStopped,
  type TaskLiveChapter,
  type TaskLiveScene,
} from "./model";
import { TaskShelf, type OpenTaskRecord } from "./task-now";
import css from "./task-live-view.module.css";

export function TaskOutline({
  scene,
  chapters,
  byId,
  actor,
  phone,
  open,
  active,
  atEarlier,
  onChapter,
  onOpenChapter,
  order,
  more,
  lead,
  questions = 0,
  quietPrompt,
  askSponsor,
}: {
  scene: TaskLiveScene;
  chapters: readonly Chapter[];
  byId: ReadonlyMap<string, TaskLiveChapter>;
  actor: (name: string) => RoadActor;
  phone: boolean;
  open: OpenTaskRecord;
  active?: string;
  atEarlier: boolean;
  onChapter: (id?: string) => void;
  onOpenChapter: (id?: string) => void;
  lead?: ReactNode;
  questions?: number;
  quietPrompt?: string;
  askSponsor?: {
    label: string;
    onClick: (trigger: HTMLElement) => void;
    receipt?: string;
  };
  spaceId?: string;
  webBase?: string;
  navigation?: SceneNavigation["navigation"];
  onNavigate?: (href: string) => void;
  onCopyLink?: (href: string) => void;
} & Pick<GoalOutlineProps, "order" | "more">) {
  const t = useTranslations();
  const [nowOpen, setNowOpen] = useState(false);
  const latest = scene.chapters.at(-1);
  const isTerminal = Boolean(scene.terminal || isStopped(scene));
  const anchor = latest?.records[0];
  const latestFile = scene.files.at(0);
  const isQuiet = scene.status === "Quiet";

  const chapterActions = (chapter: TaskLiveChapter) => {
    const index = scene.chapters.findIndex(({ id }) => id === chapter.id);
    const previous = index > 0 ? scene.chapters[index - 1] : undefined;
    const next =
      index >= 0 && index < scene.chapters.length - 1
        ? scene.chapters[index + 1]
        : undefined;
    return (
      <div className={css.chapterNav}>
        <Button
          variant="ghost"
          size={phone ? "touch" : "page-action"}
          onClick={() => {
            open({ kind: "chapter", id: chapter.id });
          }}
        >
          {t("web.outlines.menu.openChapter")}
        </Button>
        {previous && (
          <Button
            variant="ghost"
            size={phone ? "touch" : "page-action"}
            onClick={() => {
              onOpenChapter(previous.id);
            }}
          >
            {t("web.outlines.menu.previousChapter")}
          </Button>
        )}
        {next && (
          <Button
            variant="ghost"
            size={phone ? "touch" : "page-action"}
            onClick={() => {
              if (!isTerminal && next.id === latest?.id) {
                setNowOpen(true);
                onOpenChapter(undefined);
                return;
              }
              onOpenChapter(next.id);
            }}
          >
            {t("web.outlines.menu.nextChapter")}
          </Button>
        )}
      </div>
    );
  };

  const chapterBody = (chapter: TaskLiveChapter) => (
    <>
      <ChapterBody
        chapter={chapter}
        actor={actor}
        open={open}
        childrenAtChapter={scene.children.filter(
          ({ chapter: id }) => id === chapter.id,
        )}
      />
      {phone && chapterActions(chapter)}
    </>
  );

  const latestHasFailure = Boolean(
    latest &&
    (latest.failed ||
      chapters.find(({ id }) => id === latest.id)?.hasFailure ||
      scene.children.some(
        (child) => child.chapter === latest.id && child.status === "Failed",
      )),
  );

  const nowStep: LiveNowStep | undefined =
    latest && !isTerminal
      ? {
          id: latest.id,
          title: latest.title,
          failed: latestHasFailure,
          progress: scene.steps,
          age: scene.liveAge
            ? t("web.outlines.live.ageAgo", { age: scene.liveAge })
            : undefined,
          file:
            !phone && latestFile
              ? {
                  name: latestFile.title,
                  actionLabel: t("web.outlines.live.openAction"),
                  onOpen: () => {
                    open({
                      kind: "file",
                      id: latestFile.id,
                      version: latestFile.version,
                    });
                  },
                }
              : undefined,
          open: nowOpen || active === latest.id,
          onOpenChange: (next) => {
            setNowOpen(next);
            if (!next && active === latest.id) onChapter(undefined);
          },
          body: (
            <>
              {chapterBody(latest)}
              {scene.canSuggest && anchor && (
                <Button
                  className={css.outlineSuggest}
                  size="page-action"
                  density="compact"
                  variant="ghost"
                  trailingIcon={ChevronRight}
                  onClick={() => {
                    open({
                      kind: "suggest",
                      id: anchor.id,
                      revision: anchor.revision,
                    });
                  }}
                >
                  {t("web.outlines.task.suggestEllipsis")}
                </Button>
              )}
            </>
          ),
        }
      : undefined;

  const doneChapters = isTerminal ? chapters : chapters.slice(0, -1);
  const orderedDone =
    order?.value === "oldest" ? doneChapters : [...doneChapters].reverse();
  const doneSteps: LiveStep[] = orderedDone.map((chapter) => {
    const record = byId.get(chapter.id);
    return {
      id: chapter.id,
      title: chapter.name,
      age: chapter.dates,
      failed:
        Boolean(record?.failed || chapter.hasFailure) ||
        (scene.terminal === "failed" && chapter.id === latest?.id),
      open: active === chapter.id,
      onOpenChange: (next) => {
        onChapter(next ? chapter.id : undefined);
      },
      body: record ? (
        <>
          {chapterBody(record)}
          <p className={css.muted}>
            {checkpointTally(t, record) || t("web.outlines.task.noRecordsYet")}
          </p>
        </>
      ) : null,
    };
  });

  const checksStates = scene.tested.map((item) =>
    item.state === "claimed" ? ("says" as const) : item.state,
  );
  const showFilesFold = !phone && scene.files.length > 0;
  const hasFolds =
    scene.tested.length > 0 ||
    showFilesFold ||
    Boolean(scene.proposal) ||
    questions > 0;
  const folds = hasFolds ? (
    <>
      {scene.tested.length > 0 && (
        <ChecksFold
          states={checksStates}
          summary={checkedWords(scene.tested, t)}
        >
          <ul className={css.checkList}>
            {scene.tested.map((item) => (
              <li key={item.id} className={css.checkItem}>
                <Button
                  className={css.checkRow}
                  variant="ghost"
                  size={phone ? "touch" : "md"}
                  onClick={() => {
                    open({ kind: "result" });
                  }}
                >
                  <span className={css.checkRowContent}>
                    <Icon
                      icon={
                        item.state === "passed"
                          ? CircleCheck
                          : item.state === "failed"
                            ? CircleX
                            : CircleDashed
                      }
                      className={
                        item.state === "passed"
                          ? css.checkIconPassed
                          : item.state === "failed"
                            ? css.checkIconFailed
                            : css.checkIconOther
                      }
                    />
                    <span className={css.checkText}>
                      <strong>{item.title}</strong>
                      {item.stateLine && (
                        <span className={css.muted}>{item.stateLine}</span>
                      )}
                    </span>
                  </span>
                </Button>
              </li>
            ))}
          </ul>
        </ChecksFold>
      )}
      {questions > 0 && (
        <Button
          className={css.waitingLink}
          variant="ghost"
          size={phone ? "touch" : "md"}
          onClick={() => {
            open({ kind: "outstanding" });
          }}
        >
          {t(
            scene.requests.every(({ options }) => options.length > 0)
              ? "web.outlines.live.questionsWaiting"
              : "web.outlines.live.requestsWaiting",
            { count: questions },
          )}
        </Button>
      )}
      {showFilesFold && (
        <TaskFold
          label={t("web.outlines.live.filesLabel")}
          count={scene.files.length}
        >
          <TaskShelf
            scene={scene}
            actor={actor(scene.agent)}
            open={open}
            outline
          />
        </TaskFold>
      )}
      {scene.proposal && (
        <TaskFold label={t("web.outlines.live.proposalLabel")} count={1}>
          <Button
            variant="ghost"
            size={phone ? "touch" : "md"}
            onClick={() => {
              open({ kind: "proposal" });
            }}
          >
            {scene.proposal.title}
          </Button>
        </TaskFold>
      )}
    </>
  ) : undefined;

  const quietAction = quietPrompt ? (
    <PromptCopyAction
      text={quietPrompt}
      label={t("web.outlines.live.copyPromptFor", { agent: scene.agent })}
      fallbackLabel={t("web.outlines.live.copyPromptFallback")}
      variant="primary"
      size={phone ? "touch" : "md"}
    />
  ) : askSponsor ? (
    <>
      <Button
        variant="primary"
        size={phone ? "touch" : "md"}
        aria-haspopup="dialog"
        onClick={(event) => {
          askSponsor.onClick(event.currentTarget);
        }}
      >
        {askSponsor.label}
      </Button>
      {askSponsor.receipt && (
        <small role="status" className={css.muted}>
          {askSponsor.receipt}
        </small>
      )}
    </>
  ) : undefined;

  const quiet: LiveQuietState | undefined = isQuiet
    ? {
        actor: { ...actor(scene.agent), harness: scene.harness },
        title: scene.quietWords ?? t("web.outlines.live.quietFallback"),
        quote: latest
          ? t("web.outlines.live.agentLastWrote", {
              agent: scene.agent,
              headline: latest.title,
            })
          : "",
        primaryAction: quietAction,
        seeStepsLabel: t("web.outlines.live.seeSteps"),
      }
    : undefined;

  return (
    <GoalOutline
      label={t("web.outlines.live.taskOutlineLabel")}
      next={
        scene.next
          ? t("web.outlines.live.nextStep", { step: scene.next })
          : undefined
      }
      lead={lead}
      now={nowStep}
      done={doneSteps}
      order={order}
      more={more}
      folds={folds}
      quiet={quiet}
      phone={phone}
      atEarlier={atEarlier}
      hasSelectedChapter={Boolean(active)}
      hasFailure={checksStates.includes("failed")}
    />
  );
}
