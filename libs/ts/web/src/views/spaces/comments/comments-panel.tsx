"use client";

import { useTranslations } from "#translator";
import type { Translate } from "@lorebay/ui/messages";
import { Button } from "@lorebay/ui/button";
import {
  CommentComposer,
  ReadOnlyCommentComposer,
  type CommentComposerMember,
} from "@lorebay/ui/comment-composer";
import {
  CommentThread,
  type CommentRoot,
  type CommentThreadComposerProps,
  type CommentThreadProps,
} from "@lorebay/ui/comment-thread";
import {
  Drawer,
  DrawerBackdrop,
  DrawerClose,
  DrawerContent,
  DrawerHandle,
  DrawerTitle,
} from "@lorebay/ui/drawer";
import { EmptyState } from "@lorebay/ui/empty-state";
import { IconButton } from "@lorebay/ui/icon-button";
import { ManualCopy } from "@lorebay/ui/manual-copy";
import { Notice } from "@lorebay/ui/notice";
import type { WriteOutcome } from "@lorebay/ui/outcome-line";
import { Skeleton } from "@lorebay/ui/skeleton";
import { X } from "lucide-react";
import {
  useCallback,
  useId,
  useLayoutEffect,
  useRef,
  type ReactNode,
} from "react";
import { useCommentDraft, useCommentEditDrafts } from "./comment-drafts";
import css from "./comments-panel.module.css";

export interface RecordComments extends Pick<
  CommentThreadProps,
  | "onSend"
  | "onEdit"
  | "onDelete"
  | "onRemoveText"
  | "onReadMore"
  | "onCopyLink"
> {
  namespaceId: string;
  /** The record's immutable address, including its kind and space. */
  recordId: string;
  recordLabel: string;
  comments: readonly CommentRoot[];
  totalCount?: number;
  viewerId?: string;
  members?: readonly CommentComposerMember[];
  membersFailed?: boolean;
  onRetryMembers?: () => void;
  status?: "ready" | "loading" | "error" | "offline";
  /** Outcomes by the comment being answered; undefined identifies the root composer. */
  outcomes?: ReadonlyMap<string | undefined, WriteOutcome>;
  readOnlyReason?: string;
  onRetry?: () => void;
  /** Resolved on the latest version, with its containing thread already loaded. */
  linkedCommentId?: string;
  unavailableLink?: boolean;
  /** Shown for copying by hand when the clipboard refuses a comment link. */
  manualCopyLink?: { url: string; attempt: number };
  onDismissManualCopy?: () => void;
}

export function commentCount(record: RecordComments) {
  if (
    record.status === "loading" ||
    record.status === "error" ||
    (record.status === "offline" && record.totalCount === undefined)
  )
    return undefined;
  return (
    record.totalCount ??
    (record.onReadMore
      ? undefined
      : record.comments.reduce(
          (count, root) => count + 1 + (root.replies?.length ?? 0),
          0,
        ))
  );
}

export function commentsName(t: Translate) {
  return t("web.comments.launcher.bare");
}

export function commentLauncher(
  t: Translate,
  record: RecordComments,
  joiner = " · ",
) {
  const count = commentCount(record);
  return count === undefined
    ? t("web.comments.launcher.bare")
    : t("web.comments.launcher.counted", { joiner, count: String(count) });
}

type Layout = "entry" | "result" | "file" | "proposal";

function LoadingComments() {
  const t = useTranslations();
  return (
    <div
      className={css.stateStream}
      role="status"
      aria-label={t("web.comments.panel.loading")}
    >
      <div className={css.skeletons} aria-hidden="true">
        {[1, 2].map((row) => (
          <div key={row} className={css.skeletonRow}>
            <Skeleton shape="circle" className={css.skeletonFace} />
            <div>
              <Skeleton className={css.skeletonName} />
              <Skeleton className={css.skeletonText} />
            </div>
          </div>
        ))}
      </div>
    </div>
  );
}

function readingScroller(element: HTMLElement) {
  for (
    let parent = element.parentElement;
    parent;
    parent = parent.parentElement
  ) {
    if (
      parent.scrollHeight > parent.clientHeight &&
      ["auto", "scroll"].includes(getComputedStyle(parent).overflowY)
    )
      return parent;
  }
}

export function scrollResultComments(heading: HTMLElement, phone: boolean) {
  const scroller = phone && readingScroller(heading);
  if (!scroller) {
    heading.scrollIntoView({ block: "start", behavior: "instant" });
    return;
  }
  scroller.scrollBy({
    top:
      heading.getBoundingClientRect().top -
      scroller.getBoundingClientRect().top -
      scroller.clientTop,
    behavior: "instant",
  });
}

function DraftComposer({
  record,
  layout,
  overlay,
  phone,
  replyTo,
  onCancelReply,
  focusRef,
  onSend,
  readOnlyReason,
}: CommentThreadComposerProps & {
  record: RecordComments;
  layout: Layout;
  overlay: boolean;
  phone: boolean;
}) {
  const field = useRef<HTMLTextAreaElement>(null);
  const bindField = useCallback(
    (element: HTMLTextAreaElement | null) => {
      field.current = element;
      focusRef(element);
    },
    [focusRef],
  );
  const { draft, pendingSend, submit, update } = useCommentDraft(
    record.namespaceId,
    record.recordId,
    record.viewerId ?? "",
    replyTo?.id,
  );
  if (!onSend && !draft.text) {
    return readOnlyReason !== undefined ? (
      <ReadOnlyCommentComposer
        variant={phone ? "docked" : "inline"}
        reason={readOnlyReason || undefined}
      />
    ) : null;
  }
  return (
    <CommentComposer
      variant={phone ? "docked" : "inline"}
      submitVariant={layout === "proposal" ? "secondary" : "primary"}
      members={record.members}
      membersFailed={record.membersFailed}
      onRetryMembers={record.onRetryMembers}
      draft={draft}
      onDraftChange={update}
      replyTo={replyTo?.author.name}
      onCancelReply={replyTo ? onCancelReply : undefined}
      textareaRef={bindField}
      pendingSend={pendingSend}
      outcome={record.outcomes?.get(replyTo?.id)}
      blocked={onSend ? undefined : (readOnlyReason ?? "")}
      onSend={
        onSend
          ? async ({ text, ...metadata }) => {
              await submit(() => onSend(text, metadata));
              if (layout === "result" && !overlay && !phone) {
                requestAnimationFrame(() => {
                  const form = field.current?.form;
                  if (form?.contains(form.ownerDocument.activeElement))
                    form.scrollIntoView({
                      block: "nearest",
                      behavior: "instant",
                    });
                });
              }
            }
          : undefined
      }
    />
  );
}

function CommentsBody({
  record,
  layout,
  overlay,
  phone,
}: {
  record: RecordComments;
  layout: Layout;
  overlay: boolean;
  phone: boolean;
}) {
  const t = useTranslations();
  const editDrafts = useCommentEditDrafts(
    record.namespaceId,
    record.recordId,
    record.viewerId ?? "",
  );
  const offline = record.status === "offline";
  const readOnly = offline || Boolean(record.readOnlyReason);
  if (record.status === "loading") return <LoadingComments />;
  if (record.status === "error") {
    return (
      <div className={css.stateStream}>
        <EmptyState
          role="alert"
          reason="seal"
          sealPose="error"
          headingLevel={3}
          title={t("web.comments.panel.loadFailed")}
          description={t("web.comments.panel.tryLater")}
          action={
            record.onRetry && (
              <Button variant="primary" size="lg" onClick={record.onRetry}>
                {t("web.comments.panel.retry")}
              </Button>
            )
          }
        />
      </div>
    );
  }
  const send = readOnly ? undefined : record.onSend;
  return (
    <CommentThread
      key={`${record.namespaceId}:${record.recordId}:${record.viewerId ?? ""}`}
      className={layout === "result" && !overlay ? css.resultThread : undefined}
      variant={phone ? "phone" : "embedded"}
      comments={record.comments}
      totalCount={commentCount(record)}
      viewerId={record.viewerId}
      members={record.members}
      membersFailed={record.membersFailed}
      onRetryMembers={record.onRetryMembers}
      recordLabel={record.recordLabel}
      highlightedCommentId={record.linkedCommentId}
      defaultEditingId={editDrafts.editingId}
      editDrafts={editDrafts.drafts}
      onEditDraftChange={editDrafts.setDraft}
      onEditingChange={editDrafts.setEditingId}
      onSend={send}
      readOnlyReason={
        !send
          ? offline
            ? t("web.comments.panel.offlineReadOnly")
            : (record.readOnlyReason ?? "")
          : undefined
      }
      onEdit={readOnly ? undefined : record.onEdit}
      onDelete={readOnly ? undefined : record.onDelete}
      onCopyLink={record.onCopyLink}
      onRemoveText={offline ? undefined : record.onRemoveText}
      onReadMore={offline ? undefined : record.onReadMore}
      context={
        offline ? (
          <Notice
            tone="warning"
            variant="boxed"
            className={css.offline}
            role="status"
          >
            <div className={css.offlineLine} data-phone={phone || undefined}>
              <span>{t("web.comments.panel.offlineNotice")}</span>
              {record.onRetry && (
                <Button
                  size="touch"
                  variant="ghost"
                  className={css.retry}
                  onClick={record.onRetry}
                >
                  {t("web.comments.panel.retry")}
                </Button>
              )}
            </div>
          </Notice>
        ) : record.comments.length === 0 ? (
          <span>{t("web.comments.panel.empty", { layout })}</span>
        ) : undefined
      }
      renderComposer={(props) => (
        <DraftComposer
          key={props.replyTo?.id ?? "root"}
          {...props}
          {...{ record, layout, overlay, phone }}
        />
      )}
    />
  );
}

export function CommentsPanel({
  record,
  layout,
  overlay: overlayProp,
  phone,
  labelId,
  autoFocus,
  onClose,
  finalFocus,
  footer,
  open = true,
  onOpenChangeComplete,
}: {
  record: RecordComments;
  layout: Layout;
  /** Renders in a drawer/sheet even for result comments. */
  overlay?: boolean;
  phone: boolean;
  labelId?: string;
  autoFocus?: boolean;
  onClose?: () => void;
  finalFocus?: () => HTMLElement | null | undefined;
  /** Pinned below the scrolling thread, such as the review actions of a proposal. */
  footer?: ReactNode;
  /** Drives the modal dialog; the inline section ignores it. */
  open?: boolean;
  onOpenChangeComplete?: (open: boolean) => void;
}): ReactNode {
  const t = useTranslations();
  const id = useId();
  const heading = useRef<HTMLHeadingElement>(null);
  const content = useRef<HTMLDivElement>(null);
  const overlay = overlayProp ?? layout !== "result";
  useLayoutEffect(() => {
    if (autoFocus && !overlay && !record.linkedCommentId) {
      heading.current?.focus({ preventScroll: true });
    }
  }, [autoFocus, overlay, record.linkedCommentId]);
  const body = (
    <div
      className={css.body}
      data-manual-copy={record.manualCopyLink ? "" : undefined}
    >
      {record.manualCopyLink && (
        <div className={css.manualCopy}>
          <ManualCopy
            key={record.manualCopyLink.attempt}
            value={record.manualCopyLink.url}
            label={t("web.comments.panel.manualLinkLabel")}
          />
        </div>
      )}
      <CommentsBody {...{ record, layout, overlay, phone }} />
    </div>
  );
  const dismissAndClose = onClose
    ? () => {
        record.onDismissManualCopy?.();
        onClose();
      }
    : undefined;
  const foot = footer && (
    <div className={css.foot}>
      <div className={css.footScroll}>{footer}</div>
    </div>
  );

  if (overlay) {
    return (
      <Drawer
        side={phone ? "bottom" : "end"}
        open={open}
        modal={phone}
        onOpenChangeComplete={(nextOpen) => {
          if (!nextOpen) record.onDismissManualCopy?.();
          onOpenChangeComplete?.(nextOpen);
        }}
        onOpenChange={(next) => {
          if (!next) dismissAndClose?.();
        }}
      >
        {phone && <DrawerBackdrop />}
        <DrawerContent
          inert={!open}
          className={phone ? css.sheet : css.sidePanel}
          data-comments-panel={layout}
          data-phone={phone || undefined}
          ref={content}
          initialFocus={
            record.linkedCommentId
              ? () =>
                  content.current?.querySelector<HTMLElement>(
                    "[data-highlighted]",
                  ) ?? content.current
              : "content"
          }
          finalFocus={finalFocus}
        >
          {phone && (
            <DrawerHandle
              className={css.sheetHandle}
              aria-label={t("web.comments.panel.sheetHandle")}
            />
          )}
          <div className={css.drawerHeader}>
            <DrawerTitle>{t("web.comments.panel.title")}</DrawerTitle>
            {!phone && (
              <DrawerClose
                aria-label={t("web.comments.panel.close")}
                className={css.drawerClose}
              />
            )}
          </div>
          {body}
          {foot}
        </DrawerContent>
      </Drawer>
    );
  }
  return (
    <section
      className={css.section}
      data-comments-panel={layout}
      data-phone={phone || undefined}
      aria-labelledby={labelId ?? id}
      onKeyDown={(event) => {
        if (
          dismissAndClose &&
          event.key === "Escape" &&
          !event.nativeEvent.isComposing &&
          !event.defaultPrevented
        ) {
          event.stopPropagation();
          dismissAndClose();
        }
      }}
    >
      <div className={css.header}>
        <h2 ref={heading} id={labelId ?? id} tabIndex={-1}>
          {t("web.comments.panel.title")}
        </h2>
        {dismissAndClose && (
          <IconButton
            icon={X}
            label={t("web.comments.panel.close")}
            variant="ghost"
            onClick={dismissAndClose}
          />
        )}
      </div>
      {body}
      {foot}
    </section>
  );
}
