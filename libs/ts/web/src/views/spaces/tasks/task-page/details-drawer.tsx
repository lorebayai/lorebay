"use client";

import { useTranslations } from "#translator";
import { ArrowLeft } from "lucide-react";
import { IconButton } from "@lorebay/ui/icon-button";
import { Button } from "@lorebay/ui/button";
import {
  Drawer,
  DrawerBackdrop,
  DrawerClose,
  DrawerContent,
  DrawerDescription,
  DrawerTitle,
} from "@lorebay/ui/drawer";
import { Notice } from "@lorebay/ui/notice";
import { OutcomeLine } from "@lorebay/ui/outcome-line";
import { PhoneSheet, PhoneSheetContent } from "@lorebay/ui/phone-sheet";
import { scrollFadeClass, useBlockScrollFade } from "@lorebay/ui/scroll-area";
import { StateChip } from "@lorebay/ui/state-chip";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { stylesFor } from "../tasks-list/task-appearance";
import { AddFileButton } from "./add-file";
import { DetailsTab } from "./details-tab";
import { sameReason, StandingVerdictLine } from "./task-header";
import { Facts } from "./task-facts";
import { AsksCount, resultHasSummaryTab } from "./result-page";
import { TaskFilesTab } from "./task-files-tab";
import { TaskFolds } from "./task-sheet";
import { TaskLink as Link } from "./frame";
import {
  AcceptanceAuthorityNotice,
  DeliveredActs,
  NoReviewerNotice,
} from "./task-waiting";
import type { TaskView } from "./use-task";
import { PhoneTaskExtraDetails, TaskStateDetails } from "./views";
import css from "./details-drawer.module.css";

function TaskFiles({ view }: { view: TaskView }) {
  const t = useTranslations();
  if (!view.files.length) return null;
  return (
    <section
      className={css.files}
      aria-label={t("web.tasks.taskPage.filesTab")}
    >
      <TaskFilesTab view={view} active={view.detailsOpen} />
    </section>
  );
}

function StandingVerdictBlock({
  view,
  notMeRef,
}: {
  view: TaskView;
  notMeRef?: React.RefObject<HTMLButtonElement | null>;
}) {
  const t = useTranslations();
  const { scene } = view;
  const notMe = view.takeBackVerdict(scene.standingVerdictId);
  const hasStanding =
    Boolean(scene.statusBy) && scene.verdictChannel !== undefined;
  const chip = scene.status && stylesFor[scene.status];
  const tone = chip?.statusTone === "quiet" ? "neutral" : chip?.statusTone;
  const recordedReason = view.verdict ? undefined : view.verdictReason;
  return (
    <div className={css.verdictBlock}>
      <div className={css.verdictHead}>
        <StateChip appearance="plain" tone={tone}>
          {scene.word}
        </StateChip>
      </div>
      <p className={css.verdictText}>
        {hasStanding ? (
          <StandingVerdictLine view={view} />
        ) : (
          <>
            {scene.why}
            {recordedReason && !sameReason(scene.why, recordedReason) && (
              <>
                {" · "}
                <q>{recordedReason}</q>
              </>
            )}
          </>
        )}
      </p>
      {notMe && (
        <Button
          ref={notMeRef}
          variant="ghost"
          size="touch"
          data-standing-not-me=""
          onClick={notMe}
          loading={view.pendingTakeBackVerdictId === scene.standingVerdictId}
        >
          {t("web.tasks.taskReview.notMe")}
        </Button>
      )}
    </div>
  );
}

function DetailsBody({
  view,
  extra,
  notMeRef,
  onShowFiles,
}: {
  view: TaskView;
  onShowFiles?: () => void;
  extra?: ReactNode;
  notMeRef?: React.RefObject<HTMLButtonElement | null>;
}) {
  const t = useTranslations();
  const { versionPage } = view;
  const hasReadingJumps =
    view.phone &&
    !view.historyRequest &&
    (view.scene.kind === "result" || view.scene.kind === "delivered") &&
    (Boolean(view.reading?.places.length) || resultHasSummaryTab(view));
  return (
    <div
      className={css.body}
      data-task-details=""
      data-phone={view.phone || undefined}
    >
      {view.phone && <StandingVerdictBlock view={view} notMeRef={notMeRef} />}
      {hasReadingJumps && (
        <div className={css.readingJumps}>
          <AsksCount
            view={view}
            onJump={() => {
              view.setDetailsOpen(false);
            }}
          />
          {resultHasSummaryTab(view) && (
            <Button
              variant="ghost"
              size="touch"
              onClick={() => {
                view.showSummary();
                view.setDetailsOpen(false);
              }}
            >
              {t("web.tasks.taskPage.summaryTab")}
            </Button>
          )}
        </div>
      )}
      {view.phone && (
        <>
          <NoReviewerNotice view={view} />
          <DeliveredActs view={view} />
          <AcceptanceAuthorityNotice view={view} />
          {view.scene.ask &&
            (view.scene.ask.meanwhile || view.scene.ask.from) && (
              <div className={css.verdictBlock}>
                {view.scene.ask.meanwhile && (
                  <p className={css.verdictText} dir="auto">
                    {view.scene.ask.meanwhile}
                  </p>
                )}
                {view.scene.ask.meanwhile && view.scene.ask.chatHint && (
                  <p className={css.verdictText} dir="auto">
                    {view.scene.ask.chatHint}
                  </p>
                )}
                {view.scene.ask.from && (
                  <p className={css.verdictText}>
                    <Link href={view.scene.ask.from.href}>
                      {view.scene.ask.from.title}
                    </Link>
                  </p>
                )}
              </div>
            )}
          {extra}
          <PhoneTaskExtraDetails view={view} />
          <TaskFolds
            view={view}
            includeDetails={false}
            onShowFiles={onShowFiles}
          />
        </>
      )}
      {view.notMeError && (
        <Notice tone="danger" role="alert">
          {view.notMeError}
        </Notice>
      )}
      {versionPage?.error && versionPage.loading === undefined && (
        <OutcomeLine
          outcome={{ kind: "failed", message: versionPage.error }}
          onRetry={versionPage.onRetry}
        />
      )}
      <Facts view={view} omitIds={["goal"]} showKeys />
      <TaskStateDetails view={view} />
      <DetailsTab view={view} />
      {!view.phone && <TaskFiles view={view} />}
    </div>
  );
}

function PhoneDetails({ view, extra }: { view: TaskView; extra?: ReactNode }) {
  const t = useTranslations();
  const [screen, setScreen] = useState<"details" | "files" | "back">("details");
  const sheet = useRef<HTMLDivElement>(null);
  const notMeRef = useRef<HTMLButtonElement>(null);
  const open = view.detailsOpen;
  const { setDetailsOpen } = view;
  const uploadCount = view.adding?.rows.length ?? 0;
  const prevUploadCount = useRef(uploadCount);
  useEffect(() => {
    if (uploadCount > prevUploadCount.current) {
      setScreen("files");
      setDetailsOpen(true);
    }
    prevUploadCount.current = uploadCount;
  }, [uploadCount, setDetailsOpen]);
  const preview = Boolean(
    view.previewFile && !view.onResultPage(view.previewFile),
  );
  const showFiles = open && (screen === "files" || preview);
  const filesScroll = useBlockScrollFade(showFiles);
  const choose = view.adding?.onChoose;
  const focusStandingNotMe =
    Boolean(view.focusVerdictId) &&
    view.focusVerdictId === view.scene.standingVerdictId;
  const focusComment =
    view.scene.kind === "canceled" &&
    Boolean(view.resultComments?.linkedCommentId);

  if (!open && screen !== "details") setScreen("details");

  function returnToFiles() {
    setScreen("files");
    view.closeFilePreview();
  }

  function back() {
    if (preview) returnToFiles();
    else setScreen("back");
  }

  return (
    <>
      <PhoneSheet open={open && !showFiles} onOpenChange={view.setDetailsOpen}>
        <PhoneSheetContent
          ref={sheet}
          variant="question"
          size="tall"
          presentation="record"
          title={t("web.tasks.taskPage.detailsTab")}
          context={view.scene.title}
          initialFocus={
            screen === "back"
              ? () =>
                  sheet.current?.querySelector<HTMLButtonElement>(
                    "[data-show-task-files]",
                  ) ?? null
              : focusStandingNotMe
                ? () => notMeRef.current
                : focusComment
                  ? () =>
                      sheet.current?.querySelector<HTMLElement>(
                        "[data-highlighted]",
                      ) ?? sheet.current
                  : "content"
          }
          finalFocus={showFiles ? "none" : undefined}
          detail={
            <DetailsBody
              view={view}
              extra={extra}
              notMeRef={notMeRef}
              onShowFiles={() => {
                setScreen("files");
              }}
            />
          }
        >
          {null}
        </PhoneSheetContent>
      </PhoneSheet>
      <Drawer
        side="bottom"
        open={showFiles}
        onOpenChange={(next, details) => {
          if (next) return;
          if (preview) details.cancel();
          back();
        }}
      >
        <DrawerContent
          className={css.phoneFiles}
          initialFocus="content"
          finalFocus="none"
        >
          <div className={css.filesHead}>
            <IconButton
              icon={ArrowLeft}
              size="touch"
              label={t(
                preview
                  ? "web.tasks.taskPage.backToFiles"
                  : "web.tasks.taskPage.backAction",
              )}
              onClick={back}
            />
            <DrawerTitle>{t("web.tasks.taskPage.filesTab")}</DrawerTitle>
          </div>
          <div
            className={[css.filesScroll, scrollFadeClass]
              .filter(Boolean)
              .join(" ")}
            ref={filesScroll}
          >
            <TaskFilesTab
              view={view}
              active={showFiles}
              adding={view.adding}
              onCloseFile={returnToFiles}
              previewBackInHeader
            />
          </div>
          {choose && !preview && (
            <div className={css.filesFoot}>
              <AddFileButton phone onChoose={choose} />
            </div>
          )}
        </DrawerContent>
      </Drawer>
    </>
  );
}

/** The task's record, kept off the result so the page reads first. */
export function DetailsDrawer({
  view,
  extra,
}: {
  view: TaskView;
  extra?: ReactNode;
}) {
  const t = useTranslations();
  const open = view.detailsOpen;
  if (view.phone) return <PhoneDetails view={view} extra={extra} />;
  return (
    <Drawer side="end" open={open} onOpenChange={view.setDetailsOpen}>
      <DrawerBackdrop />
      <DrawerContent className={css.drawer}>
        <DrawerTitle className={css.title}>
          {t("web.tasks.taskPage.detailsTab")}
        </DrawerTitle>
        <DrawerDescription className={css.context}>
          {view.scene.title}
        </DrawerDescription>
        <div className={css.scroll}>
          <DetailsBody view={view} />
        </div>
        <DrawerClose />
      </DrawerContent>
    </Drawer>
  );
}
