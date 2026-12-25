"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import {
  GoalOutline,
  type Chapter,
  type RoadActor,
  type ShelfFile,
  type TaskOutlineProps,
} from "@lorebay/ui/goal-live-road";
import { ManualCopy } from "@lorebay/ui/manual-copy";
import { PhoneSheetAction } from "@lorebay/ui/phone-sheet";
import {
  ArrowUpRight,
  ChevronLeft,
  ChevronRight,
  Copy,
  Download,
  ExternalLink,
  Eye,
  EyeOff,
  FileText,
  FolderOpen,
  MessageSquarePlus,
  StickyNote,
} from "lucide-react";
import { useMemo, useState } from "react";
import { copyText } from "../../../../shell/copy-text";
import {
  allowedRouteHref,
  allowedSourceHref,
  type SceneNavigation,
} from "../../../../shell/route-navigation";
import { fileDownload } from "../../tasks/task-page/file-download";
import { OutlineActionMenu, OutlineCardMenu } from "../outline-menu";
import { ChapterBody, recordSelection } from "./chapter-body";
import { fileAtVersion } from "./files-panel";
import {
  checkpointTally,
  isStopped,
  type TaskLiveChapter,
  type TaskLiveChild,
  type TaskLiveRecord,
  type TaskLiveScene,
} from "./model";
import { TaskNow, TaskShelf, type OpenTaskRecord } from "./task-now";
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
  order,
  onOrderChange,
  more,
  spaceId,
  webBase = "",
  navigation,
  onNavigate,
  onCopyLink,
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
  spaceId?: string;
  webBase?: string;
  navigation?: SceneNavigation["navigation"];
  onNavigate?: (href: string) => void;
  onCopyLink?: (href: string) => void;
} & Pick<TaskOutlineProps["task"], "order" | "onOrderChange" | "more">) {
  const t = useTranslations();
  const [expanded, setExpanded] = useState(true);
  const [manualCopy, setManualCopy] = useState<{
    chapter: string;
    value: string;
    attempt: number;
  }>();
  const latest = scene.chapters.at(-1);
  // A phone reads one chapter at a time.
  const latestOpen =
    phone && active ? latest?.id === active : expanded || latest?.id === active;
  const anchor = latest?.records[0];

  const { latestRecords, fileIndex } = useMemo(() => {
    const latestMap = new Map<
      string,
      { record: TaskLiveRecord; chapter: TaskLiveChapter }
    >();
    for (const chapter of scene.chapters) {
      for (const record of chapter.records) {
        const previous = latestMap.get(record.id);
        if (!previous || previous.record.revision <= record.revision) {
          latestMap.set(record.id, { record, chapter });
        }
      }
    }
    const files = new Map(scene.files.map((file) => [file.id, file]));
    for (const file of scene.files) {
      if (file.filename && !files.has(file.filename)) {
        files.set(file.filename, file);
      }
    }
    return { latestRecords: latestMap, fileIndex: files };
  }, [scene.chapters, scene.files]);

  function copyChapterLink(chapter: TaskLiveChapter) {
    const href = chapter.href;
    if (!href) return;
    const value = new URL(href, document.baseURI).href;
    void copyText(value)
      .then(
        () => {
          setManualCopy(undefined);
          onCopyLink?.(href);
        },
        () => {
          setManualCopy((current) => ({
            chapter: chapter.id,
            value,
            attempt: (current?.attempt ?? 0) + 1,
          }));
        },
      )
      .catch(() => {});
  }

  function recordMenu(record: TaskLiveRecord) {
    if (!phone) return undefined;
    const test = scene.tested.find(({ id }) => id === record.id);
    const request = scene.requests.find(({ id }) => id === record.id);
    const related = record.linkTo
      ? latestRecords.get(record.linkTo)
      : undefined;
    const files = [...new Set([record.fileId, test?.evidence])].flatMap(
      (id) => {
        const file = id ? fileIndex.get(id) : undefined;
        return file
          ? [
              fileAtVersion(
                file,
                record.kind === "file" ? record.revision : undefined,
              ),
            ]
          : [];
      },
    );
    const canSuggest =
      scene.canSuggest && !scene.terminal && record.kind !== "break";
    return (
      <OutlineActionMenu
        label={t("web.outlines.menu.actionsFor", { title: record.title })}
        title={record.title}
        context={[record.actor, record.when].filter(Boolean).join(" · ")}
      >
        <PhoneSheetAction
          icon={FileText}
          onClick={() => {
            open(recordSelection(record));
          }}
        >
          {t("web.outlines.menu.openRecord")}
        </PhoneSheetAction>
        {canSuggest && (
          <PhoneSheetAction
            icon={MessageSquarePlus}
            onClick={() => {
              open({
                kind: "suggest",
                id: record.id,
                revision: record.revision,
              });
            }}
          >
            {t("web.outlines.menu.suggestTo", { agent: scene.agent })}
          </PhoneSheetAction>
        )}
        {files.map((file) => (
          <PhoneSheetAction
            key={file.id}
            icon={FileText}
            onClick={() => {
              open({ kind: "file", id: file.id, version: file.version });
            }}
          >
            {t("web.outlines.menu.openNamed", { title: file.title })}
          </PhoneSheetAction>
        ))}
        {related && (
          <PhoneSheetAction
            icon={ArrowUpRight}
            onClick={() => {
              open(recordSelection(related.record));
            }}
          >
            {t("web.outlines.menu.openNamed", { title: related.record.title })}
          </PhoneSheetAction>
        )}
        {request && (
          <PhoneSheetAction
            icon={ArrowUpRight}
            onClick={() => {
              open({ kind: "request", id: request.id });
            }}
          >
            {t("web.outlines.menu.openRequest")}
          </PhoneSheetAction>
        )}
      </OutlineActionMenu>
    );
  }

  function childMenu(child: TaskLiveChild) {
    if (!phone) return undefined;
    return (
      <OutlineActionMenu
        label={t("web.outlines.menu.actionsFor", { title: child.title })}
        title={child.title}
        context={[child.actor, child.status].filter(Boolean).join(" · ")}
      >
        <PhoneSheetAction
          icon={FileText}
          onClick={() => {
            open({ kind: "child", id: child.id });
          }}
        >
          {t("web.outlines.menu.openDetails")}
        </PhoneSheetAction>
        {child.href && onNavigate && (
          <PhoneSheetAction
            icon={ExternalLink}
            onClick={() => {
              if (child.href) onNavigate(child.href);
            }}
          >
            {t("web.outlines.menu.openLiveView")}
          </PhoneSheetAction>
        )}
      </OutlineActionMenu>
    );
  }

  function fileMenu(shelfFile: ShelfFile) {
    if (!phone) return undefined;
    const file = fileIndex.get(shelfFile.id);
    if (!file) return undefined;
    const paper = file.paper ?? file.document;
    const address = file.url ?? (paper ? undefined : file.href);
    const routes = ["file", "file_link", "goal_check_file"] as const;
    const routeHref =
      navigation && address && spaceId
        ? allowedRouteHref(webBase, navigation, address, routes, { spaceId })
        : undefined;
    const sourceHref =
      navigation && address && spaceId
        ? allowedSourceHref(webBase, navigation, address, routes, { spaceId })
        : undefined;
    const download = file.url ? undefined : fileDownload(file);
    return (
      <OutlineActionMenu
        label={t("web.outlines.menu.actionsFor", { title: file.title })}
        title={file.title}
        context={file.summary || undefined}
      >
        <PhoneSheetAction
          icon={FileText}
          onClick={() => {
            open({ kind: "file", id: file.id });
          }}
        >
          {t("web.outlines.menu.openFile")}
        </PhoneSheetAction>
        {scene.version && (
          <PhoneSheetAction
            icon={ArrowUpRight}
            onClick={() => {
              open({ kind: "result" });
            }}
          >
            {t("web.outlines.menu.viewResult")}
          </PhoneSheetAction>
        )}
        <PhoneSheetAction
          icon={FolderOpen}
          onClick={() => {
            open({ kind: "files" });
          }}
        >
          {t("web.outlines.menu.latestFiles")}
        </PhoneSheetAction>
        {routeHref && onNavigate && (
          <PhoneSheetAction
            icon={ExternalLink}
            onClick={() => {
              onNavigate(routeHref);
            }}
          >
            {t("web.outlines.menu.openNamed", { title: file.title })}
          </PhoneSheetAction>
        )}
        {!routeHref && sourceHref && (
          <PhoneSheetAction
            icon={ExternalLink}
            onClick={() => {
              window.open(sourceHref, "_blank", "noopener,noreferrer");
            }}
          >
            {t("web.outlines.menu.openNamed", { title: file.title })}
          </PhoneSheetAction>
        )}
        {download && (
          <PhoneSheetAction icon={Download} onClick={download}>
            {t("web.outlines.menu.download")}
          </PhoneSheetAction>
        )}
      </OutlineActionMenu>
    );
  }

  function chapterMenu(chapter: TaskLiveChapter) {
    if (!phone) return undefined;
    const index = scene.chapters.findIndex(({ id }) => id === chapter.id);
    const previous = index > 0 ? scene.chapters[index - 1] : undefined;
    const next = scene.chapters[index + 1];
    const isLatest = chapter.id === latest?.id;
    const isOpen = isLatest ? latestOpen : active === chapter.id;
    const chapterAnchor = chapter.records.find(({ kind }) => kind !== "break");
    return (
      <OutlineActionMenu
        label={t("web.outlines.menu.actionsFor", { title: chapter.title })}
        title={chapter.title}
        context={[chapter.time, checkpointTally(chapter)]
          .filter(Boolean)
          .join(" · ")}
      >
        <PhoneSheetAction
          icon={FileText}
          onClick={() => {
            open({ kind: "chapter", id: chapter.id });
          }}
        >
          {t("web.outlines.menu.openChapter")}
        </PhoneSheetAction>
        <PhoneSheetAction
          icon={isOpen ? EyeOff : Eye}
          onClick={() => {
            if (isLatest) {
              if (active === chapter.id || !latestOpen) onChapter(undefined);
              setExpanded(!latestOpen);
            } else {
              onChapter(isOpen ? undefined : chapter.id);
            }
          }}
        >
          {t(
            isOpen
              ? "web.outlines.menu.hideRecords"
              : "web.outlines.menu.showRecords",
          )}
        </PhoneSheetAction>
        {previous && (
          <PhoneSheetAction
            icon={ChevronLeft}
            onClick={() => {
              onChapter(previous.id);
            }}
          >
            {t("web.outlines.menu.previousChapter")}
          </PhoneSheetAction>
        )}
        {next && (
          <PhoneSheetAction
            icon={ChevronRight}
            onClick={() => {
              if (next.id === latest?.id) {
                onChapter(undefined);
                setExpanded(true);
              } else {
                onChapter(next.id);
              }
            }}
          >
            {t("web.outlines.menu.nextChapter")}
          </PhoneSheetAction>
        )}
        {chapter.href && (
          <PhoneSheetAction
            icon={Copy}
            onClick={() => {
              copyChapterLink(chapter);
            }}
          >
            {t("web.outlines.menu.copyLink")}
          </PhoneSheetAction>
        )}
        {chapter.notes.length > 0 && (
          <PhoneSheetAction
            icon={StickyNote}
            onClick={() => {
              open({ kind: "notes", id: chapter.id });
            }}
          >
            {t("web.outlines.menu.notes", { count: chapter.notes.length })}
          </PhoneSheetAction>
        )}
        {scene.canSuggest && !isStopped(scene) && chapterAnchor && (
          <PhoneSheetAction
            icon={MessageSquarePlus}
            onClick={() => {
              open({
                kind: "suggest",
                id: chapterAnchor.id,
                revision: chapterAnchor.revision,
              });
            }}
          >
            {t("web.outlines.menu.suggestTo", { agent: scene.agent })}
          </PhoneSheetAction>
        )}
        {scene.files.length > 0 && (
          <PhoneSheetAction
            icon={FolderOpen}
            onClick={() => {
              open({ kind: "files" });
            }}
          >
            {t("web.outlines.menu.latestFiles")}
          </PhoneSheetAction>
        )}
      </OutlineActionMenu>
    );
  }

  const chapterBody = (chapter: TaskLiveChapter) => (
    <ChapterBody
      chapter={chapter}
      actor={actor}
      open={open}
      recordAction={phone ? recordMenu : undefined}
      childAction={phone ? childMenu : undefined}
      childrenAtChapter={scene.children.filter(
        ({ chapter: id }) => id === chapter.id,
      )}
    />
  );

  const proposalMenu =
    phone && scene.proposal ? (
      <OutlineActionMenu
        label={t("web.outlines.menu.actionsFor", {
          title: scene.proposal.title,
        })}
        title={scene.proposal.title}
        context={scene.proposal.target}
      >
        <PhoneSheetAction
          icon={FileText}
          onClick={() => {
            open({ kind: "proposal" });
          }}
        >
          {t("web.outlines.menu.reviewProposal")}
        </PhoneSheetAction>
      </OutlineActionMenu>
    ) : undefined;

  return (
    <>
      {manualCopy && (
        <ManualCopy
          key={manualCopy.attempt}
          label={t("web.outlines.menu.chapterLinkManual")}
          value={manualCopy.value}
        />
      )}
      <GoalOutline
        task={{
          chapters,
          active:
            active && active !== latest?.id && byId.has(active)
              ? active
              : undefined,
          atEarlier,
          phone,
          onChapter,
          order,
          onOrderChange,
          more,
          chapterAction: phone
            ? (chapter) => {
                const record = byId.get(chapter.id);
                return record && chapterMenu(record);
              }
            : undefined,
          current: latest && (
            <>
              <OutlineCardMenu menu={phone ? chapterMenu(latest) : undefined}>
                <TaskNow
                  scene={scene}
                  chapter={latest}
                  actor={actor}
                  open={open}
                  recordAction={phone ? recordMenu : undefined}
                  onDetail={() => {
                    // On a phone, opening the latest closes the earlier one.
                    if (active === latest.id || (phone && !latestOpen))
                      onChapter(undefined);
                    setExpanded(!latestOpen);
                  }}
                  incoming={false}
                  outline
                />
              </OutlineCardMenu>
              {latestOpen && chapterBody(latest)}
              {scene.canSuggest && !isStopped(scene) && anchor && (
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
                  Suggest…
                </Button>
              )}
            </>
          ),
          renderChapter: (chapter) => {
            const record = byId.get(chapter.id);
            return record && chapterBody(record);
          },
          tally: (chapter) => {
            const record = byId.get(chapter.id);
            return record ? checkpointTally(record) || "No records yet" : "";
          },
          shelf: (
            <TaskShelf
              scene={scene}
              actor={actor(scene.agent)}
              open={open}
              outline
              fileAction={phone ? fileMenu : undefined}
              proposalAction={proposalMenu}
            />
          ),
        }}
      />
    </>
  );
}
