"use client";

import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { Bold, Heading, Link, List } from "lucide-react";
import { useId, useLayoutEffect, useMemo, useRef, useState } from "react";
import { useTranslations } from "#translator";
import { Button } from "../../primitives/button";
import { Textarea } from "../../primitives/textarea";
import {
  SegmentedControl,
  SegmentedControlItem,
} from "../../primitives/segmented-control";
import { VisuallyHidden } from "../../primitives/visually-hidden";
import { partClassName } from "../../styles/part-class-name";
import type { MarkdownEntryLink } from "../markdown-view";
import { EntryPicker, type MarkdownEditorEntry } from "./entry-picker";
import { formatBold, formatLines, insertEntryLink } from "./format-markdown";
import { canEditFormatted } from "./markdown-support";
import {
  RichMarkdownEditor,
  type RichFormattingState,
  type RichMarkdownEditorHandle,
} from "./rich-markdown-editor";
import styles from "./markdown-editor.module.css";

export type MarkdownEditorMode = "formatted" | "markdown";

export type MarkdownEditorProps = Omit<
  PartProps<"div">,
  "children" | "defaultValue" | "onChange"
> & {
  value: string;
  onValueChange: (value: string) => void;
  entries?: readonly MarkdownEditorEntry[];
  /** Resolved `entry:` references, keyed by lowercase path, key, ID or last segment. */
  entryLinks?: Readonly<Record<string, MarkdownEntryLink>>;
  defaultMode?: MarkdownEditorMode;
  /** Supplies the mode when an enclosing editor renders its own switch. */
  mode?: MarkdownEditorMode;
  /** Called when the writer or an unsupported paste changes the mode. */
  onModeChange?: (mode: MarkdownEditorMode) => void;
  /** Cleans pasted plain text in formatted mode before inserting or switching to Markdown. */
  onPasteText?: (text: string) => { value: string; removed: number };
  showTools?: boolean;
  placeholder?: string;
  readOnly?: boolean;
  /** Marks the body as required. The form that holds it refuses an empty one. */
  required?: boolean;
  variant?: "framed" | "inline";
};

const emptyActive: RichFormattingState = {
  heading: false,
  bold: false,
  list: false,
  link: false,
};

export function MarkdownEditor({
  value,
  onValueChange,
  entries = [],
  entryLinks: suppliedEntryLinks,
  defaultMode = "formatted",
  mode: controlledMode,
  onModeChange,
  onPasteText,
  showTools = true,
  placeholder,
  readOnly = false,
  required,
  variant = "framed",
  render,
  className,
  ...props
}: MarkdownEditorProps) {
  const t = useTranslations();
  const fieldId = useId();
  const labelId = useId();
  const hintId = useId();
  const noticeId = useId();
  const textRef = useRef<HTMLTextAreaElement>(null);
  const richRef = useRef<RichMarkdownEditorHandle>(null);
  const toolsRef = useRef<HTMLDivElement>(null);
  const pickerSelection = useRef<[number, number] | null>(null);
  const [localMode, setLocalMode] = useState<MarkdownEditorMode>(() =>
    canEditFormatted(value) ? defaultMode : "markdown",
  );
  const [hasMoreTools, setHasMoreTools] = useState(false);
  const [announcement, setAnnouncement] = useState("");
  const [active, setActive] = useState<RichFormattingState>(emptyActive);
  const [editorFocused, setEditorFocused] = useState(false);
  const unsupported = !canEditFormatted(value);
  const mode: MarkdownEditorMode = controlledMode ?? localMode;
  const isMarkdown = mode === "markdown";
  const showActive = !isMarkdown && editorFocused;
  const showNotice = isMarkdown && unsupported;
  const BodyField = variant === "inline" ? Textarea : "textarea";
  const showModes = controlledMode === undefined;
  const showFormatting = showTools;
  const showBar = showModes || showFormatting;
  const describedBy = showNotice ? `${hintId} ${noticeId}` : hintId;
  const brokenLabel = t("ui.markdownEditor.markdownEditor.linkBroken");
  const validEntries = useMemo(
    () => entries.filter(({ slug }) => /^[\p{L}\p{N}_-]+$/u.test(slug)),
    [entries],
  );
  const entryLinks = useMemo(
    () =>
      suppliedEntryLinks ??
      Object.fromEntries(
        validEntries.map(({ slug, name, path, href }) => [
          slug,
          { href, title: `${path} › ${name}` },
        ]),
      ),
    [suppliedEntryLinks, validEntries],
  );

  function changeMode(next: MarkdownEditorMode) {
    if (next === "formatted" && unsupported) return;
    if (next === "markdown") setActive(emptyActive);
    if (controlledMode === undefined) setLocalMode(next);
    onModeChange?.(next);
  }

  useLayoutEffect(() => {
    pickerSelection.current = null;
  }, [value, readOnly, isMarkdown]);

  useLayoutEffect(() => {
    const tools = toolsRef.current;
    if (!tools) return;
    const update = () => {
      const remaining =
        tools.scrollWidth - tools.clientWidth - Math.abs(tools.scrollLeft);
      setHasMoreTools(remaining > 2);
    };
    update();
    const observer = new ResizeObserver(update);
    observer.observe(tools);
    for (const control of tools.querySelectorAll("button")) {
      observer.observe(control);
    }
    tools.addEventListener("scroll", update, { passive: true });
    return () => {
      observer.disconnect();
      tools.removeEventListener("scroll", update);
    };
  }, [showFormatting]);

  const body = (
    <>
      <label
        id={labelId}
        className={styles.label}
        htmlFor={isMarkdown ? fieldId : undefined}
        data-required={required || undefined}
        onClick={() => {
          if (!isMarkdown) richRef.current?.focus();
        }}
      >
        {t("ui.markdownEditor.markdownEditor.body")}
      </label>
      <p id={hintId} className={styles.hint}>
        {t("ui.markdownEditor.markdownEditor.hint")}
      </p>
      <div
        className={styles.editor}
        data-no-bar={!showBar || undefined}
        onFocus={() => {
          setEditorFocused(true);
        }}
        onBlur={(event) => {
          if (!event.currentTarget.contains(event.relatedTarget)) {
            setEditorFocused(false);
          }
        }}
      >
        {showBar && (
          <div
            className={styles.bar}
            data-formatting-only={!showModes || undefined}
          >
            {showModes && (
              <SegmentedControl
                aria-label={t("ui.markdownEditor.markdownEditor.mode")}
                className={styles.mode}
                value={mode}
                onValueChange={(next) => {
                  if (next === "formatted" || next === "markdown") {
                    changeMode(next);
                  }
                }}
              >
                <SegmentedControlItem
                  className={styles.modeItem}
                  value="formatted"
                  disabled={isMarkdown && unsupported}
                >
                  {t("ui.markdownEditor.markdownEditor.formatted")}
                </SegmentedControlItem>
                <SegmentedControlItem
                  className={styles.modeItem}
                  value="markdown"
                >
                  {t("ui.markdownEditor.markdownEditor.markdown")}
                </SegmentedControlItem>
              </SegmentedControl>
            )}
            {showFormatting && (
              <div
                ref={toolsRef}
                className={styles.tools}
                data-overflow={hasMoreTools || undefined}
                role="group"
                aria-label={t("ui.markdownEditor.markdownEditor.formatting")}
              >
                <Button
                  className={styles.tool}
                  type="button"
                  size="sm"
                  variant="ghost"
                  leadingIcon={Heading}
                  title={t("ui.markdownEditor.markdownEditor.heading")}
                  aria-pressed={showActive ? active.heading : undefined}
                  data-active={(showActive && active.heading) || undefined}
                  disabled={readOnly}
                  focusableWhenDisabled
                  onClick={() => {
                    if (isMarkdown) {
                      formatLines(textRef.current, "## ", /^#{1,6}\s+/);
                    } else {
                      richRef.current?.toggleHeading();
                    }
                  }}
                >
                  {t("ui.markdownEditor.markdownEditor.heading")}
                </Button>
                <Button
                  className={styles.tool}
                  type="button"
                  size="sm"
                  variant="ghost"
                  leadingIcon={Bold}
                  title={t("ui.markdownEditor.markdownEditor.boldTitle")}
                  aria-pressed={showActive ? active.bold : undefined}
                  data-active={(showActive && active.bold) || undefined}
                  disabled={readOnly}
                  focusableWhenDisabled
                  onClick={() => {
                    if (isMarkdown) {
                      formatBold(
                        textRef.current,
                        t("ui.markdownEditor.markdownEditor.boldPlaceholder"),
                      );
                    } else {
                      richRef.current?.toggleBold();
                    }
                  }}
                >
                  {t("ui.markdownEditor.markdownEditor.bold")}
                </Button>
                <Button
                  className={styles.tool}
                  type="button"
                  size="sm"
                  variant="ghost"
                  leadingIcon={List}
                  title={t("ui.markdownEditor.markdownEditor.list")}
                  aria-pressed={showActive ? active.list : undefined}
                  data-active={(showActive && active.list) || undefined}
                  disabled={readOnly}
                  focusableWhenDisabled
                  onClick={() => {
                    if (isMarkdown) {
                      formatLines(
                        textRef.current,
                        "- ",
                        /^\s*([-*]|\d+[.)])\s+/,
                      );
                    } else {
                      richRef.current?.toggleList();
                    }
                  }}
                >
                  {t("ui.markdownEditor.markdownEditor.list")}
                </Button>
                <EntryPicker
                  entries={validEntries}
                  disabled={readOnly}
                  trigger={
                    <Button
                      className={styles.tool}
                      type="button"
                      size="sm"
                      variant="ghost"
                      leadingIcon={Link}
                      title={t("ui.markdownEditor.markdownEditor.linkEntry")}
                      data-active={(showActive && active.link) || undefined}
                      disabled={readOnly}
                      focusableWhenDisabled
                    >
                      {t("ui.markdownEditor.markdownEditor.linkEntry")}
                    </Button>
                  }
                  onOpen={() => {
                    if (isMarkdown) {
                      const field = textRef.current;
                      if (field) {
                        pickerSelection.current = [
                          field.selectionStart,
                          field.selectionEnd,
                        ];
                      }
                    } else {
                      richRef.current?.captureSelection();
                    }
                  }}
                  onChoose={(entry) => {
                    if (readOnly) return;
                    if (isMarkdown) {
                      const selection = pickerSelection.current;
                      pickerSelection.current = null;
                      if (!selection) {
                        textRef.current?.focus({ preventScroll: true });
                        return;
                      }
                      insertEntryLink(textRef.current, selection, entry);
                    } else {
                      richRef.current?.insertEntryLink(entry);
                    }
                    setAnnouncement(
                      t("ui.markdownEditor.markdownEditor.linked", {
                        name: `\u2068${entry.name}\u2069`,
                      }),
                    );
                  }}
                />
              </div>
            )}
          </div>
        )}
        {showNotice && (
          <p id={noticeId} className={styles.notice} role="status">
            {t("ui.markdownEditor.markdownEditor.unsupportedNotice")}
          </p>
        )}
        {isMarkdown ? (
          <BodyField
            ref={textRef}
            dir="auto"
            className={styles.text}
            id={fieldId}
            aria-describedby={describedBy}
            aria-required={required}
            placeholder={placeholder}
            readOnly={readOnly}
            spellCheck
            value={value}
            onChange={(event) => {
              onValueChange(event.currentTarget.value);
            }}
            onKeyDown={(event) => {
              if (
                !readOnly &&
                !event.nativeEvent.isComposing &&
                (event.metaKey || event.ctrlKey) &&
                event.key.toLowerCase() === "b"
              ) {
                event.preventDefault();
                formatBold(
                  event.currentTarget,
                  t("ui.markdownEditor.markdownEditor.boldPlaceholder"),
                );
              }
            }}
          />
        ) : (
          <RichMarkdownEditor
            ref={richRef}
            className={styles.rich}
            value={value}
            onValueChange={onValueChange}
            onModeChange={changeMode}
            onPasteText={onPasteText}
            onActiveChange={setActive}
            entryLinks={entryLinks}
            brokenLabel={brokenLabel}
            placeholder={placeholder}
            readOnly={readOnly}
            required={required}
            labelId={labelId}
            describedBy={describedBy}
          />
        )}
      </div>
      <VisuallyHidden role="status">{announcement}</VisuallyHidden>
    </>
  );

  return renderElement(
    "div",
    mergeProps(
      {
        className: partClassName(styles.root, className),
        "data-variant": variant,
        "data-mode": mode,
        children: body,
      },
      props,
    ),
    render,
  );
}
