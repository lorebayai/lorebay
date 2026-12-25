"use client";

import { useTranslations } from "#translator";
import {
  Bold,
  Code,
  Ellipsis,
  Heading,
  Italic,
  Link,
  List,
  ListOrdered,
  TextQuote,
} from "lucide-react";
import {
  useLayoutEffect,
  useState,
  type ReactElement,
  type RefObject,
} from "react";
import { Icon } from "../../icon";
import { cx } from "../../styles/cx";
import { Kbd } from "../kbd";
import { Menu, MenuCheckboxItem, MenuContent, MenuTrigger } from "../menu";
import { Tooltip, TooltipContent, TooltipTrigger } from "../tooltip";
import {
  formatMarkdown,
  formatShortcut,
  isFormatPressed,
  type ToolbarFormat,
} from "./markdown-format";
import {
  Toolbar,
  ToolbarButton,
  ToolbarGroup,
  ToolbarSeparator,
  type ToolbarButtonProps,
  type ToolbarProps,
} from "./toolbar";
import styles from "./toolbar.module.css";

const formats = {
  heading: { icon: Heading },
  bold: { icon: Bold, key: "B" },
  italic: { icon: Italic, key: "I" },
  link: { icon: Link },
  bulletedList: { icon: List },
  numberedList: { icon: ListOrdered },
  quote: { icon: TextQuote },
  code: { icon: Code },
} satisfies Record<ToolbarFormat, { icon: typeof Heading; key?: string }>;

export interface ToolbarViewLabels {
  view: string;
  write: string;
  preview: string;
}

export interface MarkdownToolbarLabels
  extends ToolbarViewLabels, Record<ToolbarFormat, string> {
  moreFormats: string;
  /** Names the ⌘ key in shortcut tips. */
  command: string;
  /** Stands in for a new link's label when nothing is selected. */
  linkText: string;
}

function useMarkdownToolbarLabels(): MarkdownToolbarLabels {
  const t = useTranslations();
  return {
    heading: t("ui.primitives.markdownToolbar.heading"),
    bold: t("ui.primitives.markdownToolbar.bold"),
    italic: t("ui.primitives.markdownToolbar.italic"),
    link: t("ui.primitives.markdownToolbar.link"),
    bulletedList: t("ui.primitives.markdownToolbar.bulletedList"),
    numberedList: t("ui.primitives.markdownToolbar.numberedList"),
    quote: t("ui.primitives.markdownToolbar.quote"),
    code: t("ui.primitives.markdownToolbar.code"),
    moreFormats: t("ui.primitives.markdownToolbar.moreFormats"),
    command: t("ui.primitives.markdownToolbar.command"),
    linkText: t("ui.primitives.markdownToolbar.linkText"),
    view: t("ui.primitives.markdownToolbar.view"),
    write: t("ui.primitives.markdownToolbar.write"),
    preview: t("ui.primitives.markdownToolbar.preview"),
  };
}

const textFormats = ["heading", "bold", "italic", "link"] as const;
const secondaryFormats = ["numberedList", "quote", "code"] as const;
const allFormats = [
  ...textFormats,
  "bulletedList",
  ...secondaryFormats,
] as const;

function FormatButton({
  format,
  labels,
  tooltips = true,
  ...props
}: ToolbarButtonProps & {
  format: ToolbarFormat;
  labels: MarkdownToolbarLabels;
  tooltips?: boolean;
}) {
  const spec = formats[format];
  const label = labels[format];
  const key = "key" in spec ? spec.key : undefined;
  const button = (
    <ToolbarButton
      {...props}
      onPointerDown={(event) => {
        props.onPointerDown?.(event);
        if (event.button === 0 && event.pointerType === "mouse")
          event.preventDefault();
      }}
      data-format={format}
      aria-label={label}
      aria-keyshortcuts={key ? `Meta+${key} Control+${key}` : undefined}
    >
      <Icon icon={spec.icon} />
    </ToolbarButton>
  );
  return tooltips ? (
    <FormatTip
      label={label}
      commandLabel={labels.command}
      shortcut={key}
      button={button}
    />
  ) : (
    button
  );
}

function FormatTip({
  label,
  commandLabel,
  shortcut,
  button,
}: {
  label: string;
  commandLabel: string;
  shortcut?: string;
  button: ReactElement<ToolbarButtonProps>;
}) {
  return (
    <Tooltip>
      <TooltipTrigger render={button} />
      <TooltipContent side="bottom" align="center">
        {label}
        {shortcut && (
          <>
            <Kbd label={commandLabel} variant="tooltip">
              ⌘
            </Kbd>
            <Kbd variant="tooltip">{shortcut}</Kbd>
          </>
        )}
      </TooltipContent>
    </Tooltip>
  );
}

export type ToolbarMode = "write" | "preview";

export type ToolbarViewProps = {
  mode: ToolbarMode;
  onModeChange: (mode: ToolbarMode) => void;
  className?: string;
  controls?: string;
  /** Replaces the built-in English view names. */
  labels?: Partial<ToolbarViewLabels>;
};

function ViewOptions({
  mode,
  onModeChange,
  controls,
  labels,
}: Omit<ToolbarViewProps, "labels"> & { labels: ToolbarViewLabels }) {
  return (
    <>
      <ToolbarButton
        variant="view"
        aria-pressed={mode === "write"}
        aria-controls={controls}
        onClick={() => {
          onModeChange("write");
        }}
      >
        {labels.write}
      </ToolbarButton>
      <ToolbarButton
        variant="view"
        aria-pressed={mode === "preview"}
        aria-controls={controls}
        onClick={() => {
          onModeChange("preview");
        }}
      >
        {labels.preview}
      </ToolbarButton>
    </>
  );
}

/** The phone's separate, full-width Write and Preview control. */
export function ToolbarView({ className, labels, ...props }: ToolbarViewProps) {
  const text = { ...useMarkdownToolbarLabels(), ...labels };
  return (
    <Toolbar
      aria-label={text.view}
      className={cx(styles.view, styles.phoneView, className)}
    >
      <ViewOptions {...props} labels={text} />
    </Toolbar>
  );
}

export type MarkdownToolbarProps = Omit<
  ToolbarProps,
  "children" | "ref" | "variant"
> & {
  /** Keep the textarea mounted while Preview is showing so its undo stack survives. */
  editorRef: RefObject<HTMLTextAreaElement | null>;
  /** Pass the controlled value when it can change without a native input event. */
  value?: string;
  variant?: "persistent" | "phone";
  mode?: ToolbarMode;
  onModeChange?: (mode: ToolbarMode) => void;
  readOnly?: boolean;
  /** Replaces the built-in English format, view and hint text. */
  labels?: Partial<MarkdownToolbarLabels>;
};

export function MarkdownToolbar({
  editorRef,
  value,
  variant = "persistent",
  mode = "write",
  onModeChange,
  readOnly = false,
  disabled = false,
  "aria-label": label,
  "aria-controls": controls,
  labels,
  ...props
}: MarkdownToolbarProps) {
  const t = useTranslations();
  const defaultLabels = useMarkdownToolbarLabels();
  const text = { ...defaultLabels, ...labels };
  const resolvedLabel = label ?? t("ui.primitives.markdownToolbar.formatting");
  const [bar, setBar] = useState<HTMLDivElement | null>(null);
  const [narrow, setNarrow] = useState(false);
  const [pressed, setPressed] = useState<ToolbarFormat[]>([]);
  const inactive = mode === "preview" || readOnly || disabled;
  const phone = variant === "phone";

  useLayoutEffect(() => {
    if (!bar || phone) return;
    const limit = Number.parseFloat(
      getComputedStyle(bar).getPropertyValue("--toolbar-overflow-width"),
    );
    const measure = () => {
      setNarrow(bar.getBoundingClientRect().width <= limit);
    };
    const observer = new ResizeObserver(measure);
    observer.observe(bar);
    measure();
    return () => {
      observer.disconnect();
    };
  }, [bar, phone]);

  useLayoutEffect(() => {
    const editor = editorRef.current;
    if (!bar || !editor || inactive) return;
    const sync = () => {
      const next = allFormats.filter((format) =>
        isFormatPressed(editor, format),
      );
      setPressed((last) =>
        last.length === next.length &&
        last.every((format, index) => format === next[index])
          ? last
          : next,
      );
    };
    const shortcut = (event: KeyboardEvent) => {
      const format = formatShortcut(event);
      if (
        !format ||
        event.defaultPrevented ||
        editor.readOnly ||
        editor.disabled
      )
        return;
      event.preventDefault();
      formatMarkdown(editor, format, text.linkText);
      sync();
    };
    const events = [
      "input",
      "select",
      "selectionchange",
      "focus",
      "keyup",
      "pointerup",
    ] as const;
    for (const event of events) editor.addEventListener(event, sync);
    editor.ownerDocument.addEventListener("selectionchange", sync);
    editor.addEventListener("keydown", shortcut);
    sync();
    return () => {
      for (const event of events) editor.removeEventListener(event, sync);
      editor.ownerDocument.removeEventListener("selectionchange", sync);
      editor.removeEventListener("keydown", shortcut);
    };
  }, [bar, editorRef, inactive, value, text.linkText]);

  function apply(format: ToolbarFormat) {
    const editor = editorRef.current;
    if (!inactive && editor) formatMarkdown(editor, format, text.linkText);
  }

  function button(format: ToolbarFormat) {
    return (
      <FormatButton
        key={format}
        format={format}
        labels={text}
        tooltips={!phone}
        disabled={inactive}
        aria-pressed={!inactive && pressed.includes(format)}
        onClick={() => {
          apply(format);
        }}
      />
    );
  }

  return (
    <Toolbar
      {...props}
      ref={setBar}
      variant={variant}
      disabled={disabled}
      aria-label={resolvedLabel}
      aria-controls={controls}
    >
      {textFormats.map(button)}
      <ToolbarSeparator />
      {button("bulletedList")}
      {narrow && !phone ? (
        <Menu presentation="popover">
          <FormatTip
            label={text.moreFormats}
            commandLabel={text.command}
            button={
              <ToolbarButton
                aria-label={text.moreFormats}
                disabled={disabled}
                render={<MenuTrigger />}
              >
                <Icon icon={Ellipsis} />
              </ToolbarButton>
            }
          />
          <MenuContent
            align="end"
            variant="actions"
            aria-label={text.moreFormats}
            className={styles.menu}
            finalFocus="trigger"
          >
            {secondaryFormats.map((format) => (
              <MenuCheckboxItem
                key={format}
                value={format}
                disabled={inactive}
                checked={!inactive && pressed.includes(format)}
                closeOnSelect
                onCheckedChange={() => {
                  apply(format);
                }}
              >
                <Icon icon={formats[format].icon} />
                {text[format]}
              </MenuCheckboxItem>
            ))}
          </MenuContent>
        </Menu>
      ) : (
        secondaryFormats.map(button)
      )}
      {!phone && onModeChange && (
        <ToolbarGroup variant="view" aria-label={text.view}>
          <ViewOptions
            mode={mode}
            onModeChange={onModeChange}
            controls={controls}
            labels={text}
          />
        </ToolbarGroup>
      )}
    </Toolbar>
  );
}
