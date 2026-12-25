import { useTranslations } from "#translator";
import { useState } from "react";
import { CopyButton } from "@lorebay/ui/copy-button";
import { ManualCopy } from "@lorebay/ui/manual-copy";
import { RecordList, RecordRow } from "@lorebay/ui/goal-live-road";
import { checkpointTally } from "./model";
import type { TaskPanelContext } from "./panel-context";
import { PanelFrame } from "./panel-frame";
import css from "./task-panel.module.css";

export function HistoryPanel({ view }: { view: TaskPanelContext }) {
  const t = useTranslations();
  const [manual, setManual] = useState<{ chapter: string; href: string }>();
  const [manualAttempt, setManualAttempt] = useState(0);
  const { scene } = view;
  const recent = scene.chapters.slice().reverse();
  return (
    <PanelFrame
      view={view}
      title={t("web.outlines.history.title")}
      context={scene.title}
    >
      {scene.terminal && scene.reason && <p dir="auto">{scene.reason}</p>}
      {recent.length ? (
        <div
          className={css.history}
          role="feed"
          aria-label={t("web.outlines.history.chaptersLabel")}
        >
          {recent.map((chapter, index) => {
            const href = chapter.href;
            return (
              <article
                key={chapter.id}
                className={css.historyItem}
                aria-label={chapter.title}
                aria-posinset={index + 1}
                aria-setsize={recent.length}
              >
                <RecordList>
                  <RecordRow
                    title={chapter.title}
                    line={[chapter.time, checkpointTally(t, chapter)]
                      .filter(Boolean)
                      .join(" · ")}
                    onClick={() => {
                      view.openChapter(chapter.id);
                    }}
                  />
                </RecordList>
                {href && (
                  <>
                    <CopyButton
                      className={css.historyCopy}
                      size="page-action"
                      variant="ghost"
                      text={href}
                      label={t("web.outlines.menu.copyLink")}
                      copiedLabel={t("web.outlines.menu.copied")}
                      failureAnnouncement=""
                      onResult={(result) => {
                        if (result === "failed")
                          setManualAttempt((attempt) => attempt + 1);
                        setManual(
                          result === "failed"
                            ? { chapter: chapter.id, href }
                            : undefined,
                        );
                      }}
                    />
                    {manual?.chapter === chapter.id && manual.href === href && (
                      <ManualCopy
                        key={manualAttempt}
                        label={t("web.outlines.menu.chapterLinkManual")}
                        value={href}
                      />
                    )}
                  </>
                )}
              </article>
            );
          })}
        </div>
      ) : (
        <p>{t("web.outlines.history.empty")}</p>
      )}
    </PanelFrame>
  );
}
