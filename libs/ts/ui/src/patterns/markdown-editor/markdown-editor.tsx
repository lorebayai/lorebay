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
import { MarkdownView, type MarkdownEntryLink } from "../markdown-view";
import { EntryPicker, type MarkdownEditorEntry } from "./entry-picker";
import { formatBold, formatLines, insertEntryLink } from "./format-markdown";
import styles from "./markdown-editor.module.css";

export type MarkdownEditorProps = Omit<
  PartProps<"div">,
  "children" | "defaultValue" | "onChange"
> & {
  value: string;
  onValueChange: (value: string) => void;
  entries?: readonly MarkdownEditorEntry[];
  /** Resolved `entry:` references for Preview, keyed by lowercase path, key, ID or last segment. */
  entryLinks?: Readonly<Record<string, MarkdownEntryLink>>;
  defaultMode?: "write" | "preview";
  /** Supplies the mode when an enclosing editor renders its own switch. */
  mode?: "write" | "preview";
  showTools?: boolean;
  placeholder?: string;
  readOnly?: boolean;
  /** Marks the body as required. The form that holds it refuses an empty one. */
  required?: boolean;
  variant?: "framed" | "inline";
};

export function MarkdownEditor({
  value,
  onValueChange,
  entries = [],
  entryLinks: suppliedEntryLinks,
  defaultMode = "write",
  mode: controlledMode,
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
  const hintId = useId();
  const textRef = useRef<HTMLTextAreaElement>(null);
  const toolsRef = useRef<HTMLDivElement>(null);
  const pickerSelection = useRef<[number, number] | null>(null);
  const [localMode, setMode] = useState(defaultMode);
  const [previewHeight, setPreviewHeight] = useState<number>();
  const [hasMoreTools, setHasMoreTools] = useState(false);
  const [announcement, setAnnouncement] = useState("");
  const mode = controlledMode ?? localMode;
  const preview = mode === "preview";
  const BodyField = variant === "inline" ? Textarea : "textarea";
  const showModes = controlledMode === undefined;
  const showFormatting = showTools && (variant !== "inline" || !preview);
  const inactive = preview || readOnly;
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

  useLayoutEffect(() => {
    pickerSelection.current = null;
  }, [value, inactive]);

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
        className={styles.label}
        htmlFor={fieldId}
        data-required={required || undefined}
      >
        {t("ui.markdownEditor.markdownEditor.body")}
      </label>
      <p id={hintId} className={styles.hint}>
        {t("ui.markdownEditor.markdownEditor.hint")}
      </p>
      <div className={styles.editor}>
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
                if (next === "preview") {
                  setPreviewHeight(textRef.current?.offsetHeight);
                }
                if (next === "write" || next === "preview") setMode(next);
              }}
            >
              <SegmentedControlItem className={styles.modeItem} value="write">
                {t("ui.markdownEditor.markdownEditor.write")}
              </SegmentedControlItem>
              <SegmentedControlItem className={styles.modeItem} value="preview">
                {t("ui.markdownEditor.markdownEditor.preview")}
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
                disabled={inactive}
                focusableWhenDisabled
                onClick={() => {
                  formatLines(textRef.current, "## ", /^#{1,6}\s+/);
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
                disabled={inactive}
                focusableWhenDisabled
                onClick={() => {
                  formatBold(
                    textRef.current,
                    t("ui.markdownEditor.markdownEditor.boldPlaceholder"),
                  );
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
                disabled={inactive}
                focusableWhenDisabled
                onClick={() => {
                  formatLines(textRef.current, "- ", /^\s*([-*]|\d+[.)])\s+/);
                }}
              >
                {t("ui.markdownEditor.markdownEditor.list")}
              </Button>
              <EntryPicker
                entries={validEntries}
                disabled={inactive}
                trigger={
                  <Button
                    className={styles.tool}
                    type="button"
                    size="sm"
                    variant="ghost"
                    leadingIcon={Link}
                    title={t("ui.markdownEditor.markdownEditor.linkEntry")}
                    disabled={inactive}
                    focusableWhenDisabled
                  >
                    {t("ui.markdownEditor.markdownEditor.linkEntry")}
                  </Button>
                }
                onOpen={() => {
                  const field = textRef.current;
                  if (field) {
                    pickerSelection.current = [
                      field.selectionStart,
                      field.selectionEnd,
                    ];
                  }
                }}
                onChoose={(entry) => {
                  const selection = pickerSelection.current;
                  pickerSelection.current = null;
                  if (inactive) return;
                  if (!selection) {
                    textRef.current?.focus({ preventScroll: true });
                    return;
                  }
                  insertEntryLink(textRef.current, selection, entry);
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
        <div hidden={preview}>
          <BodyField
            ref={textRef}
            dir="auto"
            className={styles.text}
            id={fieldId}
            aria-describedby={hintId}
            // A native `required` would block the send silently while Preview hides the field.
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
        </div>
        {preview && (
          <div className={styles.preview} style={{ minHeight: previewHeight }}>
            {value.trim() ? (
              <MarkdownView
                markdown={value}
                variant="compact"
                topDepth="first"
                entries={entryLinks}
              />
            ) : (
              <p className={styles.empty}>
                {t("ui.markdownEditor.markdownEditor.emptyPreview")}
              </p>
            )}
          </div>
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
        "data-preview": preview || undefined,
        children: body,
      },
      props,
    ),
    render,
  );
}
