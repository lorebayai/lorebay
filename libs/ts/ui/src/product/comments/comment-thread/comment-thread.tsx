"use client";

import { personInitials } from "../../shared/person-initials";
import { useTranslations } from "#translator";
import { bindViewport } from "@ui-sdk/core";
import {
  Collapsible,
  CollapsiblePanel,
  CollapsibleTrigger,
} from "@ui-sdk/react/collapsible";
import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import {
  ChevronRight,
  Ellipsis,
  FileText,
  MessageSquare,
  Quote,
} from "lucide-react";
import {
  Fragment,
  useCallback,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { Icon } from "../../../icon";
import {
  Avatar,
  AvatarFallback,
  AvatarImage,
} from "../../../primitives/avatar";
import { Button } from "../../../primitives/button";
import { Card } from "../../../primitives/card";
import { PointerSheetSurface } from "../../../primitives/dialog/form-sheet";
import { Drawer, DrawerTitle, DrawerTrigger } from "../../../primitives/drawer";
import { IconButton } from "../../../primitives/icon-button";
import { prefersReducedMotion } from "../../../primitives/sheet-motion/use-sheet-motion";
import {
  Menu,
  MenuContent,
  MenuItem,
  MenuTrigger,
} from "../../../primitives/menu";
import { ConfirmDialog } from "../../../patterns/confirm-dialog";
import { LoadMore } from "../../../patterns/load-more";
import { Tray, TrayHeader } from "../../../primitives/tray";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { InlineOverflow } from "../../../styles/inline-overflow";
import { useOverflowProps } from "../../../styles/overflow";
import { partClassName } from "../../../styles/part-class-name";
import { observeBlockScrollEdges } from "../../../styles/scroll-edges";
import {
  CommentComposer,
  ComposerForm,
  ReadOnlyCommentComposer,
  mentionContent,
  type CommentComposerDraft,
  type CommentComposerSubmission,
} from "../comment-composer/comment-composer";
import {
  mentionPattern,
  type CommentComposerMember,
} from "../comment-composer/mentions";
import styles from "./comment-thread.module.css";
import { isolateValues } from "../../../primitives/ltr-value";

export interface CommentAuthor {
  id: string;
  name: string;
  imageUrl?: string;
}

export interface CommentMessage {
  id: string;
  author: CommentAuthor;
  age: string;
  dateTime?: string;
  text: string;
  edited?: string;
  deleted?: boolean;
  versionLabel?: string;
  mentions?: CommentComposerDraft["mentions"];
  removedText?: { by: string; on: string };
  sanitizationNotice?: string;
}

export interface CommentRoot extends CommentMessage {
  replies?: readonly CommentMessage[];
}

export interface CommentSend {
  text: string;
  replyToId?: string;
  /** People the built-in composer tells about the comment. */
  recipientIds?: readonly string[];
  mentions?: CommentComposerDraft["mentions"];
}

export interface CommentThreadComposerProps {
  replyTo: CommentRoot | undefined;
  onSend?: (
    text: string,
    metadata?: Omit<CommentSend, "text" | "replyToId">,
  ) => void | Promise<void>;
  readOnlyReason?: string;
  onCancelReply: () => void;
  focusRef: (element: HTMLElement | null) => void;
}

export type CommentThreadProps = Omit<PartProps<"div">, "children"> & {
  /** Comments and their replies in chronological order. */
  comments: readonly CommentRoot[];
  /** Total across loaded and unloaded comments. Defaults to the supplied comments and replies. */
  totalCount?: number;
  viewerId?: string;
  variant?: "flat" | "anchored" | "embedded" | "phone";
  /** Names shown as mentions after `@`, in full or by first name. */
  mentionNames?: readonly string[];
  /** People the built-in composer can tell. Their names are mentions too. */
  members?: readonly CommentComposerMember[];
  /** Whether loading the eligible people list failed. */
  membersFailed?: boolean;
  /** Retries loading the eligible people list when membersFailed is true. */
  onRetryMembers?: () => void;
  /** The quoted source above the comments, usually a CommentThreadAnchor. */
  anchor?: ReactNode;
  context?: ReactNode;
  defaultEditingId?: string;
  /** Preserved draft text and mentions for inline comment edits across remounts. */
  editDrafts?: ReadonlyMap<string, CommentComposerDraft>;
  onEditDraftChange?: (
    id: string,
    draft: CommentComposerDraft | undefined,
  ) => void;
  onEditingChange?: (id: string | undefined) => void;
  /**
   * Locks posting and author actions when supplied with a reason.
   * An empty string shows the Viewer notice and locks posting only.
   */
  readOnlyReason?: string;
  /** Replaces the built-in composer. */
  renderComposer?: (props: CommentThreadComposerProps) => ReactNode;
  /** Return or resolve with the new comment ID after committing it. */
  onSend?: (
    message: CommentSend,
  ) => string | undefined | Promise<string | undefined>;
  /** Commit edited content before returning or resolving. Throw or reject to keep the draft for retry. */
  onEdit?: (
    id: string,
    text: string,
    metadata?: Omit<CommentComposerSubmission, "text">,
  ) => void | Promise<void>;
  /** Commit the deletion before returning or resolving. Throw or reject to allow retry. */
  onDelete?: (id: string) => void | Promise<void>;
  /** Copy a link to the comment. */
  onCopyLink?: (id: string) => void | Promise<void>;
  recordLabel?: string;
  onRemoveText?: (id: string) => void | Promise<void>;
  highlightedCommentId?: string;
  onReadMore?: () => void | Promise<void>;
};

function AuthorAvatar({
  author,
  size = "md",
}: {
  author: CommentAuthor;
  size?: "xs" | "sm" | "md";
}) {
  return (
    <Avatar size={size} aria-hidden="true">
      {author.imageUrl && <AvatarImage src={author.imageUrl} alt="" />}
      <AvatarFallback>{personInitials(author.name, 1)}</AvatarFallback>
    </Avatar>
  );
}

function commentProse(text: string) {
  return text.split(/([\w.+-]+@[\w-]+(?:\.[\w-]+)+)/u).map((part, index) =>
    index % 2 ? (
      <InlineOverflow as="span" key={index} className={styles.address}>
        {part}
      </InlineOverflow>
    ) : (
      isolateValues(part, String(index))
    ),
  );
}

function CommentText({
  comment,
  mentions,
}: {
  comment: CommentMessage;
  mentions: RegExp | undefined;
}) {
  const { text } = comment;
  return (
    <p dir="auto" className={styles.text}>
      {comment.mentions
        ? mentionContent(
            text,
            comment.mentions,
            styles.mentionPill,
            commentProse,
            "bdi",
          )
        : mentions
          ? text.split(mentions).map((part, index) =>
              index % 2 === 1 ? (
                <bdi className={styles.mention} key={index}>
                  {part}
                </bdi>
              ) : (
                <Fragment key={index}>{commentProse(part)}</Fragment>
              ),
            )
          : commentProse(text)}
    </p>
  );
}

function CommentEditor({
  comment,
  savedDraft,
  onDraftSave,
  members,
  membersFailed,
  onRetryMembers,
  phone,
  blocked,
  onSave,
  onCancel,
  onDirtyChange,
}: {
  comment: CommentMessage;
  savedDraft?: CommentComposerDraft;
  onDraftSave?: (draft: CommentComposerDraft | undefined) => void;
  members?: readonly CommentComposerMember[];
  membersFailed?: boolean;
  onRetryMembers?: () => void;
  phone: boolean;
  blocked?: string;
  onSave?: (submission: CommentComposerSubmission) => Promise<void>;
  onCancel: () => void;
  onDirtyChange: (dirty: boolean) => void;
}) {
  const t = useTranslations();
  const [draft, setDraft] = useState<CommentComposerDraft>(
    () =>
      savedDraft ?? {
        text: comment.text,
        mentions: comment.mentions ?? [],
      },
  );
  const field = useRef<HTMLTextAreaElement | null>(null);
  const setField = useCallback((node: HTMLTextAreaElement | null) => {
    field.current = node;
  }, []);
  useLayoutEffect(() => {
    const editor = field.current;
    if (!editor) return;
    editor.focus({ preventScroll: true });
    editor.setSelectionRange(editor.value.length, editor.value.length);
  }, []);
  useLayoutEffect(() => {
    onDirtyChange(draft.text !== comment.text);
  }, [comment.text, draft.text, onDirtyChange]);
  useLayoutEffect(
    () => () => {
      onDirtyChange(false);
    },
    [onDirtyChange],
  );

  return (
    <ComposerForm
      className={styles.editor}
      members={members}
      membersFailed={membersFailed}
      onRetryMembers={onRetryMembers}
      variant={phone ? "docked" : "inline"}
      placeholder={t("ui.comments.thread.editPlaceholder")}
      purpose="edit"
      draft={draft}
      previousRecipientIds={comment.mentions?.flatMap(({ id }) =>
        id ? [id] : [],
      )}
      onDraftChange={(next) => {
        setDraft(next);
        onDraftSave?.(next.text === comment.text ? undefined : next);
      }}
      textareaRef={setField}
      blocked={blocked}
      onSend={blocked === undefined ? onSave : undefined}
      onCancelEdit={onCancel}
    />
  );
}

type MenuAction = "reply" | "edit" | "copy-link" | "remove" | "delete";

function CommentActionsMenu({
  name,
  phone,
  triggerRef,
  onReply,
  onEdit,
  onCopyLink,
  onRemove,
  onDelete,
}: {
  name: string;
  phone: boolean;
  triggerRef: React.RefObject<HTMLButtonElement | null>;
  onReply?: () => void;
  onEdit?: () => void;
  onCopyLink?: () => void;
  onRemove?: (trigger: HTMLElement | null) => void;
  onDelete?: (trigger: HTMLElement | null) => void;
}) {
  const t = useTranslations();
  const [open, setOpen] = useState(false);
  const pendingAction = useRef<MenuAction | undefined>(undefined);

  function run(action: MenuAction) {
    if (action === "reply") onReply?.();
    else if (action === "edit") onEdit?.();
    else if (action === "copy-link") onCopyLink?.();
    else if (action === "remove") onRemove?.(triggerRef.current);
    else onDelete?.(triggerRef.current);
  }

  const items: { id: MenuAction; label: string }[] = [
    ...(onReply
      ? [{ id: "reply" as const, label: t("ui.comments.thread.reply") }]
      : []),
    ...(onEdit
      ? [{ id: "edit" as const, label: t("ui.comments.thread.edit") }]
      : []),
    ...(onCopyLink
      ? [{ id: "copy-link" as const, label: t("ui.comments.thread.copyLink") }]
      : []),
    ...(onRemove
      ? [
          {
            id: "remove" as const,
            label: t("ui.comments.thread.removeTextMenu"),
          },
        ]
      : []),
    ...(onDelete
      ? [{ id: "delete" as const, label: t("ui.comments.thread.delete") }]
      : []),
  ];

  if (items.length === 0) return null;

  const trigger = (
    <IconButton
      ref={triggerRef}
      className={styles.more}
      icon={Ellipsis}
      variant="ghost"
      size="sm"
      label={t("ui.comments.thread.moreFor", { name })}
    />
  );

  if (!phone) {
    return (
      <Menu presentation="popover">
        <MenuTrigger render={trigger} />
        <MenuContent align="end" variant="compact">
          {items.map((item) => (
            <MenuItem
              key={item.id}
              onSelect={() => {
                run(item.id);
              }}
            >
              {item.label}
            </MenuItem>
          ))}
        </MenuContent>
      </Menu>
    );
  }

  return (
    <Drawer
      side="bottom"
      driver="pointer"
      open={open}
      onOpenChange={setOpen}
      onOpenChangeComplete={(nextOpen) => {
        if (!nextOpen && pendingAction.current) {
          const action = pendingAction.current;
          pendingAction.current = undefined;
          run(action);
        }
      }}
    >
      <DrawerTrigger render={trigger} />
      <PointerSheetSurface className={styles.ownerActions}>
        <VisuallyHidden render={<DrawerTitle render={<h1 />} />}>
          {t("ui.comments.thread.actionsFor", { name })}
        </VisuallyHidden>
        {items.map((item) => (
          <Button
            key={item.id}
            variant="ghost"
            size="page-action"
            className={styles.ownerAction}
            data-drawer-no-drag=""
            onClick={() => {
              pendingAction.current = item.id;
              setOpen(false);
            }}
          >
            {item.label}
          </Button>
        ))}
      </PointerSheetSurface>
    </Drawer>
  );
}

interface CommentItemProps {
  comment: CommentMessage;
  editing: boolean;
  savedDraft?: CommentComposerDraft;
  onDraftSave?: (draft: CommentComposerDraft | undefined) => void;
  arriving: boolean;
  highlighted: boolean;
  own: boolean;
  phone: boolean;
  members?: readonly CommentComposerMember[];
  membersFailed?: boolean;
  onRetryMembers?: () => void;
  mentions: RegExp | undefined;
  onReply?: () => void;
  onEdit?: (submission: CommentComposerSubmission) => Promise<void>;
  editBlocked?: string;
  onEditDirtyChange: (dirty: boolean) => void;
  onRequestCancelEdit: (close: () => void) => void;
  onStartEdit: () => void;
  onCloseEdit: () => void;
  onDelete?: (trigger: HTMLElement | null) => void;
  onRemove?: (trigger: HTMLElement | null) => void;
  onCopyLink?: () => void;
  selected?: boolean;
  onSelectThread?: () => void;
  children?: ReactNode;
}

function revealModalComment(
  target: HTMLElement,
  modal: Element,
  withMargin: boolean,
) {
  const style = getComputedStyle(target);
  const startMargin = Number.parseFloat(style.scrollMarginBlockStart) || 0;
  const endMargin = Number.parseFloat(style.scrollMarginBlockEnd) || 0;
  let moved = false;
  for (
    let reader = target.parentElement;
    reader;
    reader = reader.parentElement
  ) {
    if (
      reader.scrollHeight > reader.clientHeight &&
      ["auto", "scroll", "hidden"].includes(getComputedStyle(reader).overflowY)
    ) {
      const top = reader.getBoundingClientRect().top + reader.clientTop;
      const row = target.getBoundingClientRect();
      const marginsFit =
        row.height + startMargin + endMargin <= reader.clientHeight;
      const start =
        row.top - (withMargin && marginsFit ? startMargin : 0) - top;
      const end =
        row.bottom +
        (withMargin && marginsFit ? endMargin : 0) -
        (top + reader.clientHeight);
      const nearest =
        start < 0
          ? Math.floor(start)
          : Math.max(0, Math.min(Math.ceil(start), Math.ceil(end)));
      const offset =
        nearest && !marginsFit && row.height <= reader.clientHeight
          ? Math.round(
              (row.top + row.bottom) / 2 - (top + reader.clientHeight / 2),
            )
          : nearest;
      if (offset) {
        reader.scrollBy({ top: offset, behavior: "instant" });
        moved = true;
      }
    }
    if (reader === modal) break;
  }
  return moved;
}

function CommentItem({
  comment,
  editing,
  savedDraft,
  onDraftSave,
  arriving,
  highlighted,
  own,
  phone,
  members,
  membersFailed,
  onRetryMembers,
  mentions,
  onReply,
  onEdit,
  editBlocked,
  onEditDirtyChange,
  onRequestCancelEdit,
  onStartEdit,
  onCloseEdit,
  onDelete,
  onRemove,
  onCopyLink,
  selected,
  onSelectThread,
  children,
}: CommentItemProps) {
  const t = useTranslations();
  const item = useRef<HTMLLIElement>(null);
  const menuTrigger = useRef<HTMLButtonElement>(null);
  const restoreEditFocus = useRef(false);
  const live = !comment.deleted && !comment.removedText;

  useLayoutEffect(() => {
    if (!highlighted) return;
    const target = item.current;
    if (!target) return;
    const modal = target.closest(
      'dialog:modal, :is([role="dialog"], [role="alertdialog"])[aria-modal="true"]',
    );
    if (!modal) {
      target.scrollIntoView({ block: "start", behavior: "instant" });
      target.focus({ preventScroll: true });
      return;
    }

    const initialFocus = new AbortController();
    const cancelReveal = () => {
      initialFocus.abort();
    };
    const options = { capture: true, signal: initialFocus.signal };
    for (const event of ["pointerdown", "keydown", "wheel"]) {
      target.ownerDocument.addEventListener(event, cancelReveal, options);
    }
    target.addEventListener(
      "blur",
      (event) => {
        if (event.relatedTarget && event.relatedTarget !== modal)
          cancelReveal();
      },
      options,
    );
    // The sheet can scroll again when its initial focus settles.
    modal.addEventListener(
      "scroll",
      () => {
        queueMicrotask(() => {
          if (
            !initialFocus.signal.aborted &&
            target.ownerDocument.activeElement === target &&
            revealModalComment(target, modal, false)
          ) {
            cancelReveal();
          }
        });
      },
      options,
    );
    revealModalComment(target, modal, true);
    target.focus({ preventScroll: true });
    revealModalComment(target, modal, false);
    return cancelReveal;
  }, [highlighted]);

  useLayoutEffect(() => {
    if (editing || !restoreEditFocus.current) return;
    restoreEditFocus.current = false;
    menuTrigger.current?.focus({ preventScroll: true });
  }, [editing]);

  function closeEditor() {
    restoreEditFocus.current = Boolean(
      item.current?.contains(document.activeElement),
    );
    onCloseEdit();
  }

  return (
    <li
      ref={item}
      className={styles.comment}
      data-comment-id={comment.id}
      data-arriving={arriving || undefined}
      data-highlighted={highlighted || undefined}
      data-selected={selected || undefined}
      data-selectable={onSelectThread && !editing ? "" : undefined}
      tabIndex={-1}
      onClick={
        onSelectThread && !editing
          ? (event) => {
              const target = event.target;
              if (
                !(target instanceof Element) ||
                target.closest(
                  'button, a, input, textarea, form, [role="menuitem"], [role="menu"]',
                )
              ) {
                return;
              }
              if (window.getSelection()?.toString()) return;
              onSelectThread();
            }
          : undefined
      }
    >
      <AuthorAvatar author={comment.author} size="md" />
      <div className={styles.main}>
        <div className={styles.meta}>
          <div className={styles.byline}>
            <b>{comment.author.name}</b>
            {comment.dateTime ? (
              <time className={styles.age} dateTime={comment.dateTime}>
                {comment.age}
              </time>
            ) : (
              <span className={styles.age}>
                <bdi>{comment.age}</bdi>
              </span>
            )}
            {comment.versionLabel && (
              <span className={styles.edited}>{comment.versionLabel}</span>
            )}
            {live && comment.edited && (
              <span className={styles.edited} title={comment.edited}>
                {t("ui.comments.thread.edited")}
              </span>
            )}
          </div>
          <CommentActionsMenu
            name={comment.author.name}
            phone={phone}
            triggerRef={menuTrigger}
            onReply={live ? onReply : undefined}
            onEdit={live && onEdit ? onStartEdit : undefined}
            onCopyLink={onCopyLink}
            onRemove={live ? onRemove : undefined}
            onDelete={live ? onDelete : undefined}
          />
        </div>
        {comment.deleted ? (
          <p className={styles.notice}>{t("ui.comments.thread.deleted")}</p>
        ) : live && editing ? (
          <CommentEditor
            comment={comment}
            savedDraft={savedDraft}
            onDraftSave={onDraftSave}
            members={members}
            membersFailed={membersFailed}
            onRetryMembers={onRetryMembers}
            phone={phone}
            blocked={onEdit ? undefined : editBlocked}
            onSave={
              onEdit
                ? async (submission) => {
                    await onEdit(submission);
                    closeEditor();
                  }
                : undefined
            }
            onCancel={() => {
              onRequestCancelEdit(closeEditor);
            }}
            onDirtyChange={onEditDirtyChange}
          />
        ) : (
          <>
            {comment.removedText ? (
              <p className={styles.notice}>
                {t.rich("ui.comments.thread.removedBy", {
                  by: () => <bdi>{comment.removedText?.by}</bdi>,
                  on: () => <bdi>{comment.removedText?.on}</bdi>,
                })}
              </p>
            ) : (
              <CommentText comment={comment} mentions={mentions} />
            )}
            {live && own && comment.sanitizationNotice && (
              <p className={styles.notice}>{comment.sanitizationNotice}</p>
            )}
          </>
        )}
        {children}
      </div>
    </li>
  );
}

const noMentions: readonly string[] = [];
const noMembers: readonly CommentComposerMember[] = [];
const visibleReplyCount = 3;
const maximumUnfoldedReplies = 4;
const phoneVisibleThreads = 2;

type Decision = {
  kind: "delete" | "remove";
  id: string;
  sequence: number;
  phase: "entering" | "open" | "closing";
  displayed?: {
    key: string;
    description: ReactNode;
    consequence?: ReactNode;
  };
  error?: string;
};

function ComposerSlot({
  renderComposer,
  hidden,
  ...props
}: CommentThreadComposerProps & {
  renderComposer: NonNullable<CommentThreadProps["renderComposer"]>;
  hidden: boolean;
}) {
  return (
    <div className={styles.composer} hidden={hidden}>
      {renderComposer(props)}
    </div>
  );
}

export function CommentThread({
  comments,
  totalCount,
  viewerId,
  variant = "flat",
  mentionNames = noMentions,
  members,
  membersFailed,
  onRetryMembers,
  anchor,
  context,
  defaultEditingId,
  editDrafts,
  onEditDraftChange,
  onEditingChange,
  readOnlyReason,
  renderComposer,
  onSend: sendComment,
  onEdit: editComment,
  onDelete: deleteComment,
  onCopyLink,
  recordLabel,
  onRemoveText,
  highlightedCommentId,
  onReadMore,
  className,
  render,
  ...props
}: CommentThreadProps) {
  const t = useTranslations();
  const postingLocked = readOnlyReason !== undefined;
  const onSend = postingLocked ? undefined : sendComment;
  const onEdit = readOnlyReason ? undefined : editComment;
  const onDelete = readOnlyReason ? undefined : deleteComment;
  const [editingId, setEditingId] = useState(defaultEditingId);
  const editingIdRef = useRef(editingId);
  useLayoutEffect(() => {
    editingIdRef.current = editingId;
  }, [editingId]);
  const [pendingDiscard, setPendingDiscard] = useState<
    { kind: "close"; close: () => void } | { kind: "switch"; id: string }
  >();
  const [builtInDraft, setBuiltInDraft] = useState<CommentComposerDraft>({
    text: "",
    mentions: [],
  });
  const editingDirtyRef = useRef(false);
  const setEditingDirty = useCallback((dirty: boolean) => {
    editingDirtyRef.current = dirty;
  }, []);
  const [replyToId, setReplyToId] = useState<string>();
  const [openReplies, setOpenReplies] = useState<ReadonlySet<string>>(
    () => new Set(),
  );
  const [olderExpanded, setOlderExpanded] = useState(false);
  const listRef = useRef<HTMLUListElement>(null);
  const revealOlderFocus = useRef(false);
  const [arrivingId, setArrivingId] = useState<string>();
  const [announcement, setAnnouncement] = useState({ text: "", sequence: 0 });
  const [decision, setDecision] = useState<Decision>();
  const decisionSequence = useRef(0);
  const [loadingMore, setLoadingMore] = useState(false);
  const [pagingError, setPagingError] = useState(false);
  const composerTarget = useRef<HTMLElement | null>(null);
  const replyFocus = useRef(false);
  const actionTrigger = useRef<HTMLElement | null | undefined>(undefined);
  const streamRef = useRef<HTMLDivElement>(null);
  const replyTo = comments.find(
    ({ id, deleted, removedText }) =>
      id === replyToId && !deleted && !removedText,
  );
  const all = comments.flatMap((root) => [root, ...(root.replies ?? [])]);
  const editing = all.some(
    (comment) =>
      comment.id === editingId &&
      comment.author.id === viewerId &&
      !comment.deleted &&
      !comment.removedText,
  );
  const phone = variant === "phone";
  const target = decision && all.find(({ id }) => id === decision.id);
  const removing = decision?.kind === "remove";
  const mutate =
    target && !target.deleted
      ? removing
        ? target.author.id !== viewerId && !target.removedText && recordLabel
          ? onRemoveText
          : undefined
        : target.author.id === viewerId && !target.removedText
          ? onDelete
          : undefined
      : undefined;
  const decisionOpen = decision?.phase === "open" && Boolean(mutate);
  const replies =
    target && mutate && !removing
      ? (comments
          .find(({ id }) => id === target.id)
          ?.replies?.filter(({ deleted }) => !deleted).length ?? 0)
      : 0;
  const quoteLine = target?.text.split("\n", 1)[0];
  const details =
    target && mutate
      ? {
          key: removing
            ? `r\0${target.author.name}\0${recordLabel ?? ""}\0${quoteLine ?? ""}`
            : `d\0${String(replies)}`,
          description: removing
            ? t.rich("ui.comments.thread.removeDescription", {
                name: () => <bdi>{target.author.name}</bdi>,
                record: () =>
                  recordLabel ? (
                    <bdi>{recordLabel}</bdi>
                  ) : (
                    t("ui.comments.thread.thisRecord")
                  ),
              })
            : t("ui.comments.thread.deleteDescription"),
          consequence: removing
            ? quoteLine
            : replies > 0
              ? t("ui.comments.thread.deleteConsequence", { count: replies })
              : undefined,
        }
      : undefined;
  if (decision && decision.phase !== "closing" && !mutate) {
    setDecision(
      decision.displayed && phone && prefersReducedMotion()
        ? { ...decision, phase: "closing" }
        : undefined,
    );
  } else if (
    decisionOpen &&
    details &&
    decision.displayed?.key !== details.key
  ) {
    setDecision({ ...decision, displayed: details });
  }
  const displayed =
    decision?.phase === "closing" ? decision.displayed : details;
  useLayoutEffect(() => {
    if (decision?.phase === "entering") {
      // eslint-disable-next-line react-hooks/set-state-in-effect -- ui-sdk must first commit the closed root to animate entry.
      setDecision({ ...decision, phase: "open" });
    }
  }, [decision]);
  useLayoutEffect(() => {
    if (decision || actionTrigger.current === undefined) return;
    const trigger = actionTrigger.current;
    actionTrigger.current = undefined;
    const focus = trigger?.isConnected ? trigger : streamRef.current;
    focus?.focus({ preventScroll: true });
  }, [decision]);
  const focusRef = useCallback((element: HTMLElement | null) => {
    composerTarget.current = element;
    if (element && replyFocus.current) {
      element.focus({ preventScroll: true });
      replyFocus.current = false;
    }
  }, []);
  const cancelReply = useCallback(() => {
    replyFocus.current = true;
    setReplyToId(undefined);
    composerTarget.current?.focus({ preventScroll: true });
  }, []);
  useLayoutEffect(() => {
    const element = streamRef.current;
    if (!element) return;
    return observeBlockScrollEdges(element);
  }, []);
  useLayoutEffect(() => {
    const thread = streamRef.current?.parentElement;
    if (phone && recordLabel && thread) return bindViewport(thread);
  }, [phone, recordLabel]);
  useLayoutEffect(() => {
    if (olderExpanded && revealOlderFocus.current) {
      revealOlderFocus.current = false;
      listRef.current
        ?.querySelector<HTMLElement>("li[data-comment-id]")
        ?.focus({
          preventScroll: true,
        });
    }
  }, [olderExpanded]);
  const canCompose = Boolean(onSend && (renderComposer ?? members));
  const showBuiltInComposer = Boolean(
    !renderComposer && members && (onSend || builtInDraft.text),
  );
  const eligible = members ?? noMembers;
  const mentions = useMemo(
    () =>
      mentionPattern([...mentionNames, ...eligible.map(({ name }) => name)]),
    [mentionNames, eligible],
  );

  function announce(text: string) {
    setAnnouncement((current) => ({ text, sequence: current.sequence + 1 }));
  }

  function ask(
    kind: Decision["kind"],
    id: string,
    trigger: HTMLElement | null,
  ) {
    actionTrigger.current = trigger;
    decisionSequence.current += 1;
    setDecision({
      kind,
      id,
      phase: phone && prefersReducedMotion() ? "entering" : "open",
      sequence: decisionSequence.current,
    });
  }

  function openEarlierReplies(rootId: string) {
    setOpenReplies((current) => new Set([...current, rootId]));
  }

  async function send(
    draft: string,
    metadata?: Omit<CommentSend, "text" | "replyToId">,
  ) {
    const text = draft.trim();
    if (!onSend) throw new Error("Posting comments is unavailable");
    if (!text) return;
    const newId = await onSend({ text, replyToId: replyTo?.id, ...metadata });
    if (replyTo) openEarlierReplies(replyTo.id);
    setArrivingId(newId ?? undefined);
    setReplyToId((current) => (current === replyTo?.id ? undefined : current));
    if (renderComposer) announce(t("ui.comments.thread.sent"));
  }

  function itemProps(comment: CommentMessage): CommentItemProps {
    const own = viewerId === comment.author.id;
    return {
      comment,
      mentions,
      own,
      phone,
      members,
      membersFailed,
      onRetryMembers,
      editing: editingId === comment.id,
      savedDraft: editDrafts?.get(comment.id),
      onDraftSave: onEditDraftChange
        ? (draft) => {
            onEditDraftChange(comment.id, draft);
          }
        : undefined,
      arriving: arrivingId === comment.id,
      highlighted: highlightedCommentId === comment.id,
      onStartEdit() {
        if (editing && editingId !== comment.id && editingDirtyRef.current) {
          setPendingDiscard({ kind: "switch", id: comment.id });
          return;
        }
        if (editingId && editingId !== comment.id) {
          onEditDraftChange?.(editingId, undefined);
        }
        setEditingId(comment.id);
        onEditingChange?.(comment.id);
      },
      onCloseEdit() {
        onEditDraftChange?.(comment.id, undefined);
        setEditingId((current) =>
          current === comment.id ? undefined : current,
        );
        if (editingIdRef.current === comment.id) onEditingChange?.(undefined);
      },
      onEditDirtyChange: setEditingDirty,
      onRequestCancelEdit(close) {
        if (editingDirtyRef.current) {
          setPendingDiscard({ kind: "close", close });
          return;
        }
        close();
      },
      editBlocked: onEdit ? undefined : (readOnlyReason ?? ""),
      onEdit:
        own && onEdit
          ? async ({ text, ...metadata }) => {
              await onEdit(comment.id, text, metadata);
              onEditDraftChange?.(comment.id, undefined);
              announce(t("ui.comments.thread.editedStatus"));
            }
          : undefined,
      onDelete:
        own && onDelete
          ? (trigger) => {
              ask("delete", comment.id, trigger);
            }
          : undefined,
      onRemove:
        !own && onRemoveText && recordLabel
          ? (trigger) => {
              ask("remove", comment.id, trigger);
            }
          : undefined,
      onCopyLink: onCopyLink
        ? () => {
            void Promise.resolve(onCopyLink(comment.id)).then(
              () => {
                announce(t("ui.comments.thread.linkCopied"));
              },
              () => undefined,
            );
          }
        : undefined,
    };
  }

  const olderTarget =
    phone &&
    comments.length > phoneVisibleThreads &&
    comments
      .slice(0, -phoneVisibleThreads)
      .some((root) =>
        [root, ...(root.replies ?? [])].some(
          ({ id }) =>
            id === highlightedCommentId || id === editingId || id === replyToId,
        ),
      );
  const threadsFolded =
    phone &&
    comments.length > phoneVisibleThreads &&
    !olderExpanded &&
    !olderTarget;
  const shownComments = threadsFolded
    ? comments.slice(-phoneVisibleThreads)
    : comments;
  const olderCount = comments.length - shownComments.length;

  const count = totalCount ?? all.length;
  const stream = (
    <div
      ref={streamRef}
      className={styles.stream}
      data-slot="comment-stream"
      tabIndex={phone ? 0 : -1}
      role={phone ? "region" : undefined}
      aria-label={phone ? t("ui.comments.thread.threadLabel") : undefined}
    >
      {anchor}
      {comments.length === 0 && recordLabel && context ? null : context}
      <ul
        ref={listRef}
        className={styles.list}
        aria-label={t("ui.comments.thread.listLabel")}
      >
        {comments.length === 0 && (
          <li className={styles.empty}>
            <b>{t("ui.comments.thread.emptyTitle")}</b>
            {recordLabel && context ? (
              context
            ) : (
              <span>{t("ui.comments.thread.emptyLine")}</span>
            )}
          </li>
        )}
        {threadsFolded && (
          <li className={styles.earlierRow}>
            <Button
              type="button"
              variant="ghost"
              size="page-action"
              className={styles.earlier}
              onClick={() => {
                revealOlderFocus.current = true;
                setOlderExpanded(true);
              }}
            >
              {t("ui.comments.thread.seeOlder", { count: olderCount })}
            </Button>
          </li>
        )}
        {shownComments.map((comment) => {
          const liveRoot = !comment.deleted && !comment.removedText;
          const selectThread =
            canCompose && liveRoot
              ? () => {
                  replyFocus.current = true;
                  setReplyToId(comment.id);
                  composerTarget.current?.focus({ preventScroll: phone });
                }
              : undefined;
          return (
            <CommentItem
              key={comment.id}
              {...itemProps(comment)}
              selected={replyTo?.id === comment.id}
              onSelectThread={selectThread}
              onReply={selectThread}
            >
              {comment.replies && comment.replies.length > 0 && (
                <CommentReplies
                  replies={comment.replies}
                  expanded={
                    openReplies.has(comment.id) ||
                    comment.replies.some(
                      ({ id }) =>
                        id === highlightedCommentId || id === editingId,
                    )
                  }
                  onExpand={() => {
                    openEarlierReplies(comment.id);
                  }}
                  itemProps={itemProps}
                />
              )}
            </CommentItem>
          );
        })}
      </ul>
      {onReadMore && totalCount !== undefined && all.length < totalCount && (
        <LoadMore
          state={loadingMore ? "loading" : pagingError ? "failed" : "more"}
          label={t("ui.comments.thread.loadMore")}
          loadingLabel={t("ui.comments.thread.loadingMore")}
          failedLabel={t("ui.comments.thread.loadMoreFailed")}
          onLoad={() => {
            void (async () => {
              setLoadingMore(true);
              setPagingError(false);
              try {
                await onReadMore();
              } catch {
                setPagingError(true);
              } finally {
                setLoadingMore(false);
              }
            })();
          }}
        />
      )}
    </div>
  );

  const body = (
    <>
      {stream}
      {renderComposer ? (
        <ComposerSlot
          renderComposer={renderComposer}
          hidden={editing || decisionOpen}
          replyTo={replyTo}
          onSend={onSend ? send : undefined}
          readOnlyReason={postingLocked ? readOnlyReason : undefined}
          onCancelReply={cancelReply}
          focusRef={focusRef}
        />
      ) : showBuiltInComposer ? (
        <div className={styles.composer} hidden={editing || decisionOpen}>
          <CommentComposer
            members={eligible}
            variant={phone ? "docked" : "inline"}
            draft={builtInDraft}
            onDraftChange={setBuiltInDraft}
            replyTo={replyTo?.author.name}
            onCancelReply={cancelReply}
            textareaRef={focusRef}
            blocked={onSend ? undefined : (readOnlyReason ?? "")}
            onSend={
              onSend
                ? ({ text, ...metadata }) => send(text, metadata)
                : undefined
            }
          />
        </div>
      ) : postingLocked && !decision ? (
        <div className={styles.readOnlyFooter}>
          <ReadOnlyCommentComposer reason={readOnlyReason || undefined} />
        </div>
      ) : null}
      <VisuallyHidden role="status" aria-atomic="true">
        <span key={announcement.sequence}>{announcement.text}</span>
      </VisuallyHidden>
      {decision && displayed && (
        <ConfirmDialog
          key={decision.sequence}
          open={decisionOpen}
          presentation={phone ? "sheet" : "dialog"}
          tone="danger"
          title={
            removing
              ? t("ui.comments.thread.confirmRemoveTitle")
              : t("ui.comments.thread.confirmDeleteTitle")
          }
          description={displayed.description}
          consequences={
            removing ? (
              <>
                <blockquote className={styles.confirmQuote}>
                  {displayed.consequence}
                </blockquote>
                <p>{t("ui.comments.thread.confirmRemoveNote")}</p>
              </>
            ) : displayed.consequence ? (
              <p>{displayed.consequence}</p>
            ) : undefined
          }
          cancelLabel={
            removing
              ? t("ui.comments.thread.keepText")
              : t("ui.comments.thread.keepComment")
          }
          confirmLabel={
            removing
              ? t("ui.comments.thread.removeText")
              : t("ui.comments.thread.deleteComment")
          }
          finalFocus={() =>
            actionTrigger.current?.isConnected
              ? actionTrigger.current
              : streamRef.current
          }
          onOpenChange={(open) => {
            if (!open)
              setDecision((current) =>
                current?.sequence !== decision.sequence
                  ? current
                  : phone && prefersReducedMotion()
                    ? { ...current, phase: "closing" }
                    : undefined,
              );
          }}
          onOpenChangeComplete={(open) => {
            if (!open)
              setDecision((current) =>
                current?.sequence === decision.sequence &&
                current.phase === "closing"
                  ? undefined
                  : current,
              );
          }}
          onConfirm={async () => {
            if (!mutate || !decisionOpen) return false;
            setDecision((current) =>
              current?.sequence === decision.sequence && current.error
                ? { ...current, error: undefined }
                : current,
            );
            try {
              await mutate(decision.id);
              onEditDraftChange?.(decision.id, undefined);
              setEditingId((current) =>
                current === decision.id ? undefined : current,
              );
              if (editingIdRef.current === decision.id) {
                onEditingChange?.(undefined);
              }
              setReplyToId((current) =>
                current === decision.id ? undefined : current,
              );
              announce(
                removing
                  ? t("ui.comments.thread.removedStatus")
                  : t("ui.comments.thread.deletedStatus"),
              );
            } catch (error) {
              setDecision((current) =>
                current?.sequence === decision.sequence &&
                current.phase === "open"
                  ? {
                      ...current,
                      error: removing
                        ? t("ui.comments.thread.removeFailed")
                        : t("ui.comments.thread.deleteFailed"),
                    }
                  : current,
              );
              throw error;
            }
          }}
        >
          {decision.error && (
            <p className={styles.notice} role="status">
              {decision.error}
            </p>
          )}
        </ConfirmDialog>
      )}
      {pendingDiscard && (
        <ConfirmDialog
          open
          presentation={phone ? "sheet" : "dialog"}
          tone="danger"
          title={t("ui.comments.thread.discardEditTitle")}
          description={t("ui.comments.thread.discardEditDescription")}
          cancelLabel={t("ui.comments.thread.keepEditing")}
          confirmLabel={t("ui.comments.thread.discardEdit")}
          onOpenChange={(open) => {
            if (!open) setPendingDiscard(undefined);
          }}
          onConfirm={() => {
            const action = pendingDiscard;
            setPendingDiscard(undefined);
            editingDirtyRef.current = false;
            if (action.kind === "switch") {
              if (editingId) onEditDraftChange?.(editingId, undefined);
              setEditingId(action.id);
              onEditingChange?.(action.id);
            } else action.close();
          }}
        />
      )}
    </>
  );

  const staged = variant === "flat" || variant === "anchored";
  const anchored = variant === "anchored";
  return renderElement(
    "div",
    mergeProps(
      {
        className: partClassName(styles.thread, className),
        "data-variant": variant,
        "data-record-thread": recordLabel !== undefined || undefined,
        children: staged ? (
          <Tray>
            <TrayHeader
              icon={anchored ? Quote : MessageSquare}
              heading={
                <h2>
                  {anchored
                    ? t("ui.comments.thread.headingAnchored")
                    : t("ui.comments.thread.heading")}
                </h2>
              }
              actions={
                anchored ? undefined : (
                  <span className={styles.count}>{count}</span>
                )
              }
            />
            <Card>{body}</Card>
          </Tray>
        ) : (
          body
        ),
      },
      props,
    ),
    render,
  );
}

export type CommentThreadAnchorProps = Omit<PartProps<"figure">, "children"> & {
  /** The quoted file's name. */
  source: string;
  version?: string;
  /** The quoted text, shown in monospace. */
  line: string;
};

export function CommentThreadAnchor({
  source,
  version,
  line,
  className,
  render,
  ...props
}: CommentThreadAnchorProps) {
  const quoteOverflow = useOverflowProps("inline");
  return renderElement(
    "figure",
    mergeProps(
      {
        className: partClassName(styles.anchor, className),
        children: (
          <>
            <figcaption className={styles.anchorSource}>
              <Icon icon={FileText} className={styles.sourceIcon} />
              <span>{source}</span>
              {version && <code>{version}</code>}
            </figcaption>
            <blockquote className={styles.quote} {...quoteOverflow}>
              {line}
            </blockquote>
          </>
        ),
      },
      props,
    ),
    render,
  );
}

function CommentReplies({
  replies,
  expanded,
  onExpand,
  itemProps,
}: {
  replies: readonly CommentMessage[];
  expanded: boolean;
  onExpand: () => void;
  itemProps: (comment: CommentMessage) => CommentItemProps;
}) {
  const t = useTranslations();
  const list = useRef<HTMLUListElement>(null);
  const revealFocus = useRef(false);
  const folded = replies.length > maximumUnfoldedReplies && !expanded;
  const shown = folded ? replies.slice(-visibleReplyCount) : replies;

  useLayoutEffect(() => {
    if (!folded && revealFocus.current) {
      revealFocus.current = false;
      list.current?.querySelector("li")?.focus();
    }
  }, [folded]);

  return (
    <ul
      ref={list}
      className={styles.replies}
      aria-label={t("ui.comments.thread.repliesLabel")}
    >
      {folded && (
        <li className={styles.earlierRow}>
          <Button
            type="button"
            variant="ghost"
            size="sm"
            leadingIcon={ChevronRight}
            className={styles.earlier}
            onClick={() => {
              revealFocus.current = true;
              onExpand();
            }}
          >
            {t("ui.comments.thread.showEarlier", {
              count: replies.length - visibleReplyCount,
            })}
          </Button>
        </li>
      )}
      {shown.map((reply) => (
        <CommentItem key={reply.id} {...itemProps(reply)} />
      ))}
    </ul>
  );
}

export type CommentThreadDisclosureProps = Omit<
  PartProps<"div">,
  "children" | "title"
> & {
  title: string;
  detail?: ReactNode;
  marker?: ReactNode;
  count: number;
  participants?: readonly CommentAuthor[];
  participantSummary?: string;
  children?: ReactNode;
};

export function CommentThreadDisclosure({
  title,
  detail,
  marker,
  count,
  participants,
  participantSummary,
  children,
  render,
  className,
  ...props
}: CommentThreadDisclosureProps) {
  const t = useTranslations();
  const label =
    count === 0
      ? t("ui.comments.thread.disclosureEmpty")
      : count > 99
        ? t("ui.comments.thread.disclosureCapped", { max: 99 })
        : t("ui.comments.thread.disclosureCount", { count });
  return renderElement(
    "div",
    mergeProps(
      {
        className: partClassName(styles.disclosure, className),
        children: (
          <Collapsible>
            <div className={styles.disclosureHeader}>
              {marker}
              <div className={styles.disclosureContext}>
                <b>{title}</b>
                {detail}
              </div>
            </div>
            <CollapsibleTrigger className={styles.disclosureTrigger}>
              <Icon icon={ChevronRight} className={styles.chevron} />
              {count > 0 && participants && participants.length > 0 && (
                <span className={styles.faces} aria-hidden="true">
                  {participants.slice(0, 3).map((author) => (
                    <AuthorAvatar key={author.id} author={author} size="xs" />
                  ))}
                </span>
              )}
              <span className={styles.disclosureLabel}>
                {label}
                {count > 0 && participantSummary && (
                  <> · {participantSummary}</>
                )}
              </span>
              <VisuallyHidden>
                {t.rich("ui.comments.thread.disclosureOn", {
                  title,
                  v: (chunks) => <bdi>{chunks}</bdi>,
                })}
              </VisuallyHidden>
            </CollapsibleTrigger>
            <CollapsiblePanel keepMounted className={styles.disclosurePanel}>
              {children}
            </CollapsiblePanel>
          </Collapsible>
        ),
      },
      props,
    ),
    render,
  );
}
