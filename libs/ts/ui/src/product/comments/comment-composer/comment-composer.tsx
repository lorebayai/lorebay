"use client";

import { useTranslations } from "#translator";
import { Textarea as UiTextarea } from "@ui-sdk/react/textarea";
import {
  TriggerMenu,
  TriggerMenuContent,
  TriggerMenuEmpty,
  TriggerMenuItem,
  TriggerMenuList,
  TriggerMenuStatus,
  createTriggerMenuController,
  textFieldAdapter,
  type TextEditorAdapter,
  type TriggerMenuDataItem,
} from "@ui-sdk/react/trigger-menu";
import { ArrowUp, Bell, Lock, X } from "lucide-react";
import {
  Fragment,
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
  type ComponentProps,
  type ReactNode,
} from "react";
import { useFormats } from "../../../format";
import { Icon } from "../../../icon";
import { matchesComboboxQuery } from "../../../primitives/combobox";
import { OutcomeLine, type WriteOutcome } from "../../../patterns/outcome-line";
import {
  Avatar,
  AvatarFallback,
  AvatarImage,
} from "../../../primitives/avatar";
import { Button } from "../../../primitives/button";
import { Kbd } from "../../../primitives/kbd";
import { Notice } from "../../../primitives/notice";
import { Spinner } from "../../../primitives/spinner";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { cx } from "../../../styles/cx";
import { nativeFocusOriginProps } from "../../../styles/focus-origin";
import { personInitials } from "../../shared/person-initials";
import {
  firstName,
  memberChoices,
  moveMentions,
  preserveMentions,
  selectedMentions,
  recipientNames,
  type CommentComposerMember,
  type Mention,
  type NativeEdit,
} from "./mentions";
import styles from "./comment-composer.module.css";

export type CommentComposerSubmission = {
  text: string;
  recipientIds: readonly string[];
  mentions?: readonly Mention[];
};

export type CommentComposerProps = {
  /** Eligible people in this context, excluding the author. Omit while loading or unavailable. */
  members?: readonly CommentComposerMember[];
  /** Whether loading the eligible people list failed. */
  membersFailed?: boolean;
  /** Retries loading the eligible people list when membersFailed is true. */
  onRetryMembers?: () => void;
  /** Resolve after the comment is committed. Rejection leaves the draft available to retry. */
  onSend?: (submission: CommentComposerSubmission) => void | Promise<void>;
  /** Keeps the draft editable and selectable while disabling sending and showing this reason ("" shows the Viewer notice). */
  blocked?: string;
  /** A host-reported outcome of the last send; it replaces the composer's own failed-send line. */
  outcome?: WriteOutcome;
  variant?: "inline" | "docked";
  viewer?: boolean;
  defaultValue?: string;
  /** "secondary" leaves the filled button to the record's own decision, such as a proposal's Approve. */
  submitVariant?: "primary" | "secondary";
  /** The name of the comment's author this replies to, shown in the reply bar. */
  replyTo?: string;
  /** Clears the reply target; without it the reply bar has no Cancel. */
  onCancelReply?: () => void;
  /** Defaults to "Write a reply" while replying, otherwise "Write a comment". */
  placeholder?: string;
  className?: string;
  textareaRef?: (element: HTMLTextAreaElement | null) => void;
  draft?: CommentComposerDraft;
  onDraftChange?: (draft: CommentComposerDraft) => void;
  /** An already-started post for this draft. Its owner clears the accepted revision. */
  pendingSend?: Promise<void>;
  purpose?: "post" | "edit";
  previousRecipientIds?: readonly string[];
  readOnlyReason?: string;
};

type TextareaProps = Omit<ComponentProps<typeof UiTextarea>, "className"> & {
  className?: string;
};

function Textarea({ className, ...props }: TextareaProps) {
  return <UiTextarea {...props} className={cx(styles.field, className)} />;
}

export type CommentComposerDraft = {
  text: string;
  mentions: readonly Mention[];
};

function sameDraft(a: CommentComposerDraft, b: CommentComposerDraft) {
  return (
    a.text === b.text &&
    a.mentions.length === b.mentions.length &&
    a.mentions.every(({ id, start, end }, index) => {
      const other = b.mentions[index];
      return other?.id === id && other.start === start && other.end === end;
    })
  );
}

export function mentionContent(
  text: string,
  mentions: readonly Mention[],
  className: string | undefined,
  plainText: (text: string) => ReactNode = (text) => text,
  // The composer's mirror stays a plain span, to lay out like the text box.
  Pill: "bdi" | "span" = "span",
) {
  let offset = 0;
  return [
    ...mentions
      .toSorted((a, b) => a.start - b.start)
      .flatMap(({ id, start, end }) => {
        if (!id || start < offset || end <= start || end > text.length)
          return [];
        const prefix = text.slice(offset, start);
        offset = end;
        return [
          <Fragment key={`text-${String(start)}`}>
            {plainText(prefix)}
          </Fragment>,
          <Pill className={className} key={`mention-${String(start)}`}>
            {text.slice(start, end)}
          </Pill>,
        ];
      }),
    plainText(text.slice(offset)),
  ];
}

const subscribeToPlatform = () => () => {};
const getShortcut = () =>
  /Mac|iPhone|iPad/u.test(navigator.platform) ? "⌘" : "Ctrl";

const maxCommentLength = 5_000;
const noMembers: readonly CommentComposerMember[] = [];

export function CommentComposer(props: CommentComposerProps) {
  return <ComposerForm {...props} />;
}

export function ReadOnlyCommentComposer({
  reason,
  variant = "inline",
  className,
}: Pick<CommentComposerProps, "variant" | "className"> & { reason?: string }) {
  const t = useTranslations();
  return (
    <div className={cx(styles.viewer, className)} data-variant={variant}>
      <Icon icon={Lock} />
      {reason ?? (
        <span>
          {t.rich("ui.comments.composer.readOnly", {
            b: (chunks) => <b>{chunks}</b>,
          })}
        </span>
      )}
    </div>
  );
}

export function ComposerForm({
  members,
  membersFailed = false,
  onRetryMembers,
  onSend,
  blocked,
  outcome,
  variant = "inline",
  viewer = false,
  defaultValue = "",
  submitVariant = "primary",
  replyTo,
  onCancelReply,
  placeholder,
  className,
  textareaRef,
  draft: controlledDraft,
  onDraftChange,
  pendingSend,
  purpose = "post",
  previousRecipientIds = [],
  readOnlyReason,
  onCancelEdit,
}: CommentComposerProps & { onCancelEdit?: () => void }) {
  const t = useTranslations();
  const format = useFormats();
  const [focused, setFocused] = useState(false);
  const basePlaceholder =
    placeholder ??
    (replyTo
      ? t("ui.comments.composer.replyPlaceholder")
      : t("ui.comments.composer.placeholder"));
  const hintId = useId();
  const focusAfterSend = useRef(false);
  const sending = useRef(false);
  const [editor, setEditor] = useState<TextEditorAdapter>();
  const form = useRef<HTMLFormElement>(null);
  const [anchor, setAnchor] = useState<HTMLDivElement | null>(null);
  const [menu] = useState(createTriggerMenuController);
  const suggestionsPopup = useRef<HTMLDivElement>(null);
  const keyboardCaretMove = useRef(false);
  const [value, setValue] = useState<CommentComposerDraft>({
    text: defaultValue,
    mentions: [],
  });
  const [status, setStatus] = useState<"idle" | "sending" | "sent" | "failed">(
    "idle",
  );
  const [sendAttempt, setSendAttempt] = useState(0);
  const [settledSend, setSettledSend] = useState<Promise<void>>();
  const observingSend = useRef<Promise<void>>(undefined);
  const currentDraft = controlledDraft ?? value;
  const draft = useRef(currentDraft);
  const mirror = useRef<HTMLDivElement>(null);
  const mirrorScroll = useRef<{
    field: HTMLElement;
    limit: number;
    atEnd: boolean;
  }>(undefined);
  const [error, setError] = useState<string>();
  useLayoutEffect(() => {
    draft.current = currentDraft;
  }, [currentDraft]);
  const beforeInput = useRef<(NativeEdit & { text: string }) | null>(null);
  const { text, mentions } = currentDraft;
  const fieldPlaceholder =
    focused && !text && !placeholder && purpose === "post"
      ? t("ui.comments.composer.mentionHint")
      : basePlaceholder;
  const pending =
    status === "sending" || Boolean(pendingSend && pendingSend !== settledSend);
  const hasOutcome = Boolean(
    outcome && (outcome.kind !== "pending" || outcome.message),
  );
  useEffect(() => {
    if (!pendingSend || observingSend.current === pendingSend) return;
    observingSend.current = pendingSend;
    const reattached = !sending.current;
    const submitted = draft.current;
    const settle = (outcome: "sent" | "failed") => {
      if (observingSend.current !== pendingSend) return;
      setSettledSend(pendingSend);
      if (!reattached || sending.current) return;
      const current = draft.current;
      if (
        sameDraft(current, submitted) ||
        (outcome === "sent" && !current.text)
      ) {
        focusAfterSend.current = true;
        setStatus(outcome);
      }
    };
    void pendingSend.then(
      () => {
        settle("sent");
      },
      () => {
        settle("failed");
      },
    );
  }, [pendingSend]);
  const memberList = members ?? noMembers;
  const membersUnknown = members === undefined;
  const mentionBlocked = membersUnknown && text.includes("@");
  const waitingForMembers = mentionBlocked && !membersFailed;
  const showMembersFailed = membersUnknown && membersFailed;
  const memberById = useMemo(() => memberChoices(memberList), [memberList]);
  const editPurpose = purpose === "edit";
  // Keep untouched mentions of former or unpaged members bound to their IDs on edit.
  const preservedIds = useMemo(
    () => (editPurpose ? new Set(previousRecipientIds) : undefined),
    [editPurpose, previousRecipientIds],
  );
  const pendingLabel = editPurpose
    ? t("ui.comments.composer.saving")
    : t("ui.comments.composer.sending");
  const failedLabel = editPurpose
    ? t("ui.comments.composer.saveFailed")
    : t("ui.comments.composer.sendFailed");
  const visibleMentions = selectedMentions(
    memberList,
    text,
    mentions,
    memberById,
    preservedIds,
  );
  const recipients = Array.from(
    new Set(visibleMentions.map(({ id }) => id)),
  ).filter((id) => !previousRecipientIds.includes(id));
  const recipientList = recipientNames(memberList, recipients, memberById);
  const hasMentions = visibleMentions.length > 0;
  const syncMirror = useCallback(() => {
    const field = editor?.element;
    const visible = mirror.current;
    if (!field || !visible) {
      mirrorScroll.current = undefined;
      return;
    }
    const limit = field.scrollHeight - field.clientHeight;
    const previous = mirrorScroll.current;
    if (
      previous?.field === field &&
      previous.limit !== limit &&
      previous.atEnd &&
      field instanceof HTMLTextAreaElement &&
      field.ownerDocument.activeElement === field &&
      field.selectionStart === field.value.length
    ) {
      field.scrollTop = limit;
    }
    mirrorScroll.current = {
      field,
      limit,
      atEnd: limit - field.scrollTop <= 1,
    };
    visible.scrollTop = field.scrollTop;
    visible.scrollLeft = field.scrollLeft;
  }, [editor]);
  useLayoutEffect(syncMirror, [hasMentions, text, syncMirror]);
  useLayoutEffect(() => {
    const field = editor?.element;
    const visible = mirror.current;
    const content = visible?.firstElementChild;
    if (!hasMentions || !field || !visible || !content) return;
    const resize = new ResizeObserver(syncMirror);
    resize.observe(field);
    resize.observe(content);
    return () => {
      resize.disconnect();
    };
  }, [editor, hasMentions, syncMirror]);
  const shortcut = useSyncExternalStore(
    subscribeToPlatform,
    getShortcut,
    () => "Ctrl",
  );

  function update(next: CommentComposerDraft) {
    draft.current = next;
    if (controlledDraft === undefined) setValue(next);
    onDraftChange?.(next);
    setError(undefined);
    if (status === "sent" || status === "failed") setStatus("idle");
  }

  function edit(text: string, event: Event | undefined) {
    const previous = draft.current;
    const native = beforeInput.current;
    beforeInput.current = null;
    const edit =
      event instanceof InputEvent &&
      event.isTrusted &&
      native?.text === previous.text &&
      native.inputType === event.inputType
        ? native
        : undefined;
    if (text === previous.text) return;
    update({
      text,
      mentions: preserveMentions(previous.mentions, previous.text, text, edit),
    });
  }

  const isBlocked = blocked !== undefined;

  async function submit() {
    const current = draft.current;
    const value = current.text.trim();
    if (
      !onSend ||
      !value ||
      viewer ||
      readOnlyReason ||
      isBlocked ||
      mentionBlocked ||
      pending ||
      sending.current
    )
      return;
    const length = Array.from(value).length;
    if (length > maxCommentLength) {
      setError(
        t("ui.comments.composer.tooLong", {
          max: maxCommentLength,
          count: length,
        }),
      );
      setStatus("failed");
      menu.setOpen(false);
      editor?.element?.focus({ preventScroll: true });
      return;
    }
    const start = current.text.length - current.text.trimStart().length;
    const mentions = selectedMentions(
      memberList,
      current.text,
      current.mentions,
      memberById,
      preservedIds,
    )
      .filter((span) => span.start >= start && span.end <= start + value.length)
      .map((span) => ({
        ...span,
        start: span.start - start,
        end: span.end - start,
      }));

    sending.current = true;
    setSendAttempt((attempt) => attempt + 1);
    menu.setOpen(false);
    setStatus("sending");
    try {
      await onSend({
        text: value,
        mentions,
        recipientIds: Array.from(new Set(mentions.map(({ id }) => id))).filter(
          (id) => !previousRecipientIds.includes(id),
        ),
      });
      if (!editPurpose && sameDraft(draft.current, current)) {
        update({ text: "", mentions: [] });
      }
      focusAfterSend.current = true;
      setStatus("sent");
    } catch {
      focusAfterSend.current = true;
      setStatus("failed");
    } finally {
      sending.current = false;
    }
  }

  const setTextarea = useCallback(
    (node: HTMLTextAreaElement | null) => {
      setEditor(node ? textFieldAdapter(node) : undefined);
      textareaRef?.(node);
    },
    [textareaRef],
  );

  useLayoutEffect(() => {
    const field = editor?.element;
    if (!(field instanceof HTMLTextAreaElement)) return;

    const rememberSelection = (event: Event) => {
      beforeInput.current = null;
      if (
        event instanceof InputEvent &&
        event.isTrusted &&
        /^(?:insertText|insertFromPaste|insertLineBreak|insertParagraph|deleteContentBackward|deleteContentForward|deleteByCut)$/u.test(
          event.inputType,
        )
      ) {
        beforeInput.current = {
          inputType: event.inputType,
          text: field.value,
          start: field.selectionStart,
          end: field.selectionEnd,
        };
      }
    };

    field.addEventListener("beforeinput", rememberSelection);
    return () => {
      field.removeEventListener("beforeinput", rememberSelection);
    };
  }, [editor]);

  useLayoutEffect(() => {
    if (!pending && focusAfterSend.current) {
      focusAfterSend.current = false;
      const active = document.activeElement;
      if (active === document.body || form.current?.contains(active)) {
        editor?.element?.focus({ preventScroll: true });
      }
    }
  }, [editor, pending, status]);

  const secondaryAction = onCancelEdit && (
    <Button
      type="button"
      variant="ghost"
      size={variant === "docked" ? "page-action" : "sm"}
      disabled={pending}
      onClick={onCancelEdit}
    >
      {t("ui.comments.composer.cancel")}
    </Button>
  );
  const docked = variant === "docked";

  if (viewer || readOnlyReason) {
    return (
      <ReadOnlyCommentComposer
        reason={readOnlyReason}
        {...{ variant, className }}
      />
    );
  }

  const showFooter =
    editPurpose ||
    Boolean(error) ||
    isBlocked ||
    pending ||
    (status === "failed" && !hasOutcome) ||
    showMembersFailed ||
    waitingForMembers ||
    recipientList.length > 0 ||
    Boolean(text.trim());
  const replyPill = replyTo && (
    <div className={styles.replyPillRow}>
      <span className={styles.replyPill}>
        <span>
          {t.rich("ui.comments.composer.replyingTo", {
            name: firstName(replyTo),
            v: (chunks) => <bdi>{chunks}</bdi>,
          })}
        </span>
        {onCancelReply && (
          <button
            type="button"
            disabled={pending}
            className={styles.cancelReply}
            aria-label={t("ui.comments.composer.cancelReply")}
            onClick={onCancelReply}
          >
            <Icon icon={X} className={styles.cancelReplyIcon} />
          </button>
        )}
      </span>
    </div>
  );
  const inlineSend = !editPurpose && (
    <Button
      type="submit"
      className={styles.inlineSend}
      variant={submitVariant}
      size="sm"
      disabled={
        pending || isBlocked || mentionBlocked || !onSend || !text.trim()
      }
      focusableWhenDisabled
      aria-busy={pending || waitingForMembers || undefined}
      aria-label={
        waitingForMembers
          ? t("ui.comments.composer.loadingMembers")
          : pending
            ? pendingLabel
            : t("ui.comments.composer.post")
      }
    >
      {pending || waitingForMembers ? <Spinner /> : <Icon icon={ArrowUp} />}
    </Button>
  );

  return (
    <form
      noValidate
      ref={form}
      className={cx(styles.composer, className)}
      data-variant={variant}
      data-purpose={purpose}
      onKeyDown={(event) => {
        if (
          event.key !== "Escape" ||
          event.nativeEvent.isComposing ||
          menu.isOpen() ||
          !onCancelEdit
        )
          return;
        event.preventDefault();
        event.stopPropagation();
        if (!pending && !sending.current) onCancelEdit();
      }}
      onSubmit={(event) => {
        event.preventDefault();
        void submit();
      }}
    >
      <div
        className={editPurpose ? styles.editBox : styles.box}
        data-invalid={Boolean(error) || undefined}
        data-readonly={pending || undefined}
      >
        {replyPill}
        <div className={styles.fieldRow}>
          <div className={styles.fieldArea} ref={setAnchor}>
            {hasMentions && (
              <div className={styles.mirror} ref={mirror} aria-hidden="true">
                <div>
                  {mentionContent(text, visibleMentions, styles.mentionPill)}
                  {"\u200b"}
                </div>
              </div>
            )}
            <TriggerMenu
              controller={menu}
              editor={editor}
              onOpenChange={(_, { source, reason }) => {
                // The text adapter reports caret moves without the originating event.
                const instant =
                  source === "keyboard" ||
                  reason === "input-change" ||
                  (reason === "caret-move" &&
                    source === "programmatic" &&
                    keyboardCaretMove.current);
                keyboardCaretMove.current = false;
                // ui-sdk reads transition styles before the next React render.
                suggestionsPopup.current?.toggleAttribute(
                  "data-instant",
                  instant,
                );
              }}
              triggers={[
                {
                  char: "@",
                  pattern: /[\p{L}\p{M}\p{N}_.'’-]/u,
                  filter: (item, query) =>
                    matchesComboboxQuery(item.label, query) ||
                    (item.keywords?.some((keyword) =>
                      matchesComboboxQuery(keyword, query),
                    ) ??
                      false),
                  items: Array.from(
                    memberById.values(),
                    ({ id, name, username }) => ({
                      value: id,
                      label: name,
                      keywords: [
                        ...name.split(/\s+/u),
                        ...(username ? [username.replace(/^@/u, "")] : []),
                      ],
                    }),
                  ),
                },
              ]}
              onSelect={(id, { match, insert }) => {
                const member = memberById.get(id);
                if (!member) return;
                const alias = `@${firstName(member.name)}`;
                const insertion = `${alias} `;
                const previous = draft.current;
                const text =
                  previous.text.slice(0, match.start) +
                  insertion +
                  previous.text.slice(match.end);
                update({
                  text,
                  mentions: [
                    ...moveMentions(
                      previous.mentions,
                      match.start,
                      match.end,
                      text.length - previous.text.length,
                    ),
                    { id, start: match.start, end: match.start + alias.length },
                  ],
                });
                insert(insertion);
              }}
            >
              <Textarea
                {...nativeFocusOriginProps}
                ref={setTextarea}
                dir="auto"
                autoResize
                submitShortcut="mod+enter"
                rows={1}
                value={text}
                onValueChange={(text, details) => {
                  edit(text, details.event);
                }}
                onScroll={syncMirror}
                onKeyDownCapture={(event) => {
                  nativeFocusOriginProps.onKeyDownCapture?.(event);
                  keyboardCaretMove.current =
                    menu.isOpen() &&
                    event.nativeEvent.isTrusted &&
                    !event.nativeEvent.isComposing;
                }}
                onPointerDownCapture={(event) => {
                  nativeFocusOriginProps.onPointerDownCapture?.(event);
                  keyboardCaretMove.current = false;
                }}
                onKeyDown={(event) => {
                  const field = event.currentTarget;
                  if (
                    event.key !== "Backspace" ||
                    event.nativeEvent.isComposing ||
                    field.selectionStart !== field.selectionEnd
                  )
                    return;
                  const caret = field.selectionStart;
                  const beforeCaret = visibleMentions.find(
                    ({ id, end }) =>
                      id &&
                      (end === caret ||
                        (end + 1 === caret && text[end] === " ")),
                  );
                  if (!beforeCaret) return;
                  event.preventDefault();
                  field.setSelectionRange(beforeCaret.start, beforeCaret.end);
                }}
                onClick={(event) => {
                  const field = event.currentTarget;
                  if (
                    !menu.isOpen() &&
                    field.selectionStart === field.selectionEnd &&
                    /(?:^|\s)@[\p{L}\p{M}\p{N}_.'’-]*$/u.test(
                      field.value.slice(0, field.selectionStart),
                    )
                  ) {
                    void menu.open({ trigger: "@" });
                  }
                }}
                placeholder={fieldPlaceholder}
                aria-label={basePlaceholder}
                aria-describedby={showFooter || error ? hintId : undefined}
                onFocus={() => {
                  setFocused(true);
                }}
                onBlur={() => {
                  setFocused(false);
                }}
                readOnly={pending}
                data-mentions={hasMentions || undefined}
                aria-invalid={Boolean(error) || undefined}
              />
              <VisuallyHidden render={<div />}>
                <TriggerMenuStatus />
              </VisuallyHidden>
              <TriggerMenuContent
                ref={suggestionsPopup}
                anchor={anchor}
                keepMounted
                side="top"
                sideOffset={6}
                className={styles.popup}
                data-variant={variant}
              >
                <div
                  className={styles.scrollRegion}
                  role="region"
                  aria-label={t("ui.comments.composer.memberSuggestions")}
                  tabIndex={0}
                >
                  <div className={styles.caption} aria-hidden="true">
                    {t("ui.comments.composer.members")}
                  </div>
                  <TriggerMenuList
                    aria-label={t("ui.comments.composer.peopleToTell")}
                    className={styles.list}
                  >
                    {({ items }) =>
                      (items as TriggerMenuDataItem[]).map(
                        ({ value, label }) => {
                          const member = memberById.get(value);
                          return (
                            member && (
                              <TriggerMenuItem
                                key={value}
                                value={value}
                                label={label}
                                className={styles.option}
                              >
                                <Avatar size="xs" aria-hidden="true">
                                  {member.imageUrl && (
                                    <AvatarImage src={member.imageUrl} alt="" />
                                  )}
                                  <AvatarFallback>
                                    {personInitials(member.name, 1)}
                                  </AvatarFallback>
                                </Avatar>
                                <span className={styles.qualifiedName}>
                                  {member.name}
                                  {member.username && (
                                    <span className={styles.detail}>
                                      @{member.username.replace(/^@/u, "")}
                                    </span>
                                  )}
                                  {member.detail && (
                                    <span className={styles.detail}>
                                      {member.detail}
                                    </span>
                                  )}
                                </span>
                                <span
                                  className={styles.role}
                                  title={member.role}
                                >
                                  {member.role}
                                </span>
                              </TriggerMenuItem>
                            )
                          );
                        },
                      )
                    }
                  </TriggerMenuList>
                  <TriggerMenuEmpty className={styles.empty}>
                    {({ query }) =>
                      t.rich("ui.comments.composer.noMatches", {
                        query,
                        q: (chunks) => <bdi>{chunks}</bdi>,
                      })
                    }
                  </TriggerMenuEmpty>
                </div>
              </TriggerMenuContent>
            </TriggerMenu>
          </div>
          {inlineSend}
        </div>
      </div>
      {error && (
        <Notice tone="danger" id={hintId} className={styles.refusal}>
          {error}
        </Notice>
      )}
      <OutcomeLine
        key={sendAttempt}
        outcome={pending || status === "sent" ? undefined : outcome}
        hidden={Boolean(error)}
        className={styles.refusal}
      />
      {showFooter && (
        <div className={styles.footer} data-error={error ? "" : undefined}>
          {!error && (
            <p id={hintId} className={styles.hint}>
              {isBlocked ? (
                <span>
                  {blocked ||
                    t.rich("ui.comments.composer.readOnly", {
                      b: (chunks) => <b>{chunks}</b>,
                    })}
                </span>
              ) : pending ? (
                pendingLabel
              ) : status === "failed" && !hasOutcome ? (
                failedLabel
              ) : showMembersFailed ? (
                t("ui.comments.composer.membersFailed")
              ) : waitingForMembers ? (
                t("ui.comments.composer.loadingMembers")
              ) : recipientList.length ? (
                <span className={styles.recipients}>
                  <Icon icon={Bell} />
                  <span>
                    {t.rich("ui.comments.composer.willBeTold", {
                      recipients: () =>
                        format.list(
                          recipientList.map(({ id, label, role, detail }) => (
                            <Fragment key={id}>
                              {detail && role ? (
                                t.rich(
                                  "ui.comments.composer.recipientWithDetail",
                                  {
                                    name: label,
                                    role,
                                    detail,
                                    v: (chunks) => <bdi>{chunks}</bdi>,
                                    r: (chunks) => <bdi>{chunks}</bdi>,
                                    d: (chunks) => <bdi>{chunks}</bdi>,
                                  },
                                )
                              ) : role ? (
                                t.rich(
                                  "ui.comments.composer.recipientWithRole",
                                  {
                                    name: label,
                                    role,
                                    v: (chunks) => <bdi>{chunks}</bdi>,
                                    r: (chunks) => <bdi>{chunks}</bdi>,
                                  },
                                )
                              ) : (
                                <bdi>{label}</bdi>
                              )}
                            </Fragment>
                          )),
                          "and",
                        ),
                    })}
                  </span>
                </span>
              ) : text.trim() ? (
                <span>
                  {t.rich("ui.comments.composer.shortcutHint", {
                    purpose: editPurpose ? "edit" : "post",
                    mod: () => (
                      <Kbd
                        label={
                          shortcut === "⌘"
                            ? t("ui.comments.composer.shortcutCommand")
                            : undefined
                        }
                      >
                        {shortcut}
                      </Kbd>
                    ),
                    enter: (chunks) => <Kbd>{chunks}</Kbd>,
                  })}
                </span>
              ) : null}
            </p>
          )}
          {editPurpose && (!docked || error) && secondaryAction}
          {editPurpose && (
            <Button
              type="submit"
              className={styles.send}
              variant={submitVariant}
              size={variant === "docked" ? "page-action" : "sm"}
              disabled={
                pending ||
                isBlocked ||
                mentionBlocked ||
                !onSend ||
                !text.trim()
              }
              focusableWhenDisabled
              aria-busy={pending || waitingForMembers || undefined}
            >
              {pending || waitingForMembers ? (
                <span className={styles.sending}>
                  <Spinner />
                  {waitingForMembers
                    ? t("ui.comments.composer.loadingMembers")
                    : pendingLabel}
                </span>
              ) : (
                t("ui.comments.composer.save")
              )}
            </Button>
          )}
          {editPurpose && docked && !error && secondaryAction}
          {showMembersFailed &&
            !error &&
            !isBlocked &&
            !(status === "failed" && !hasOutcome) &&
            onRetryMembers && (
              <Button
                type="button"
                size={variant === "docked" ? "page-action" : "sm"}
                variant="ghost"
                className={styles.retry}
                onClick={onRetryMembers}
              >
                {t("ui.comments.composer.retry")}
              </Button>
            )}
          {status === "failed" &&
            !error &&
            !hasOutcome &&
            !isBlocked &&
            Boolean(onSend) && (
              <Button
                type="submit"
                size={variant === "docked" ? "page-action" : "sm"}
                variant="ghost"
                className={styles.retry}
              >
                {t("ui.comments.composer.retry")}
              </Button>
            )}
        </div>
      )}
      <VisuallyHidden role="status">
        {status === "sent"
          ? editPurpose
            ? t("ui.comments.composer.statusEdited")
            : t("ui.comments.composer.statusSent")
          : status === "failed"
            ? (error ?? (hasOutcome ? "" : failedLabel))
            : pending
              ? pendingLabel
              : ""}
      </VisuallyHidden>
    </form>
  );
}
