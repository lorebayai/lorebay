"use client";

import { Extension, mergeAttributes } from "@tiptap/core";
import Link, { isAllowedUri } from "@tiptap/extension-link";
import Placeholder, {
  type PlaceholderOptions,
} from "@tiptap/extension-placeholder";
import { Markdown } from "@tiptap/markdown";
import { Plugin, PluginKey, type Transaction } from "@tiptap/pm/state";
import { Decoration, DecorationSet } from "@tiptap/pm/view";
import { EditorContent, useEditor, useEditorState } from "@tiptap/react";
import StarterKit from "@tiptap/starter-kit";
import {
  forwardRef,
  useEffect,
  useImperativeHandle,
  useMemo,
  useRef,
  useState,
  type RefObject,
} from "react";
import {
  resolveMarkdownEntryLink,
  type MarkdownEntryLink,
} from "../markdown-view";
import type { MarkdownEditorEntry } from "./entry-picker";
import { canEditFormatted, looksLikeMarkdown } from "./markdown-support";

export interface RichFormattingState {
  heading: boolean;
  bold: boolean;
  list: boolean;
  link: boolean;
}

export interface RichMarkdownEditorHandle {
  focus: () => void;
  toggleHeading: () => void;
  toggleBold: () => void;
  toggleList: () => void;
  captureSelection: () => void;
  insertEntryLink: (entry: MarkdownEditorEntry) => void;
}

export interface RichMarkdownEditorProps {
  value: string;
  onValueChange: (value: string) => void;
  onModeChange?: (mode: "formatted" | "markdown") => void;
  onPasteText?: (text: string) => { value: string; removed: number };
  onActiveChange?: (state: RichFormattingState) => void;
  entryLinks: Readonly<Record<string, MarkdownEntryLink>>;
  brokenLabel: string;
  placeholder?: string;
  readOnly?: boolean;
  required?: boolean;
  labelId: string;
  describedBy?: string;
  className?: string;
}

type EntriesMap = Readonly<Record<string, MarkdownEntryLink>>;

const entryLinkPluginKey = new PluginKey("entryLinkDecorations");
const entryBadChars = /[\s\u0000-\u001f\u007f]/;

const formattedGuards = Extension.create({
  name: "formattedGuards",
  priority: 1,
  addCommands() {
    return {
      // Returning false prevents list nesting and lets Tab move focus out cleanly.
      sinkListItem: () => () => false,
    };
  },
  addProseMirrorPlugins() {
    return [
      new Plugin({
        appendTransaction(transactions, _oldState, newState) {
          if (!transactions.some((tr) => tr.docChanged)) return null;
          let tr: Transaction | null = null;
          newState.doc.descendants((node, pos) => {
            if (node.type.name === "codeBlock" && node.attrs.language) {
              tr ??= newState.tr;
              tr.setNodeMarkup(pos, undefined, {
                ...node.attrs,
                language: null,
              });
            }
          });
          return tr;
        },
      }),
    ];
  },
});

function buildEntryLinkExtension(
  entryLinksRef: RefObject<EntriesMap>,
  brokenLabelRef: RefObject<string>,
) {
  return Link.extend({
    renderHTML({ HTMLAttributes }) {
      const href = String(HTMLAttributes.href ?? "");
      const allowed = this.options.isAllowedUri(href, {
        defaultValidate: (url) =>
          Boolean(isAllowedUri(url, this.options.protocols)),
        protocols: this.options.protocols,
        defaultProtocol: this.options.defaultProtocol,
      });
      if (!allowed) {
        return ["a", mergeAttributes(HTMLAttributes, { href: "" }), 0];
      }
      if (href.startsWith("entry:")) {
        const entry = resolveMarkdownEntryLink(
          entryLinksRef.current,
          href.slice("entry:".length),
        );
        const rest = { ...HTMLAttributes };
        delete rest.href;
        delete rest.title;
        delete rest.target;
        delete rest.rel;
        return [
          "a",
          mergeAttributes(rest, {
            "data-entry-href": href,
            ...(entry ? { href: entry.href } : {}),
          }),
          0,
        ];
      }
      return [
        "a",
        mergeAttributes(HTMLAttributes, {
          href,
          target: "_blank",
          rel: "noopener noreferrer",
        }),
        0,
      ];
    },
    addProseMirrorPlugins() {
      return [
        ...(this.parent?.() ?? []),
        new Plugin({
          key: entryLinkPluginKey,
          props: {
            decorations: (state) => {
              const decorations: Decoration[] = [];
              state.doc.descendants((node, pos) => {
                if (!node.isText) return;
                const linkMark = node.marks.find(
                  (mark) => mark.type.name === "link",
                );
                const href = String(linkMark?.attrs.href ?? "");
                if (!href.startsWith("entry:")) return;
                const entry = resolveMarkdownEntryLink(
                  entryLinksRef.current,
                  href.slice("entry:".length),
                );
                decorations.push(
                  Decoration.inline(
                    pos,
                    pos + node.nodeSize,
                    entry
                      ? { "data-entry-link": "valid", title: entry.title }
                      : {
                          "data-entry-link": "broken",
                          "data-broken-label": brokenLabelRef.current,
                        },
                  ),
                );
              });
              return DecorationSet.create(state.doc, decorations);
            },
          },
        }),
      ];
    },
  }).configure({
    openOnClick: false,
    autolink: true,
    linkOnPaste: false,
    HTMLAttributes: {},
    shouldAutoLink: (url) => /^https?:\/\//i.test(url),
    isAllowedUri: (url, ctx) =>
      url.startsWith("entry:")
        ? url.length > "entry:".length && !entryBadChars.test(url)
        : ctx.defaultValidate(url) && /^https?:\/\//i.test(url),
  });
}

function plainTextContent(text: string) {
  if (!text.includes("\n")) {
    return { type: "text", text };
  }
  return text.split(/\n{2,}/).map((block) => {
    const content = block
      .split("\n")
      .flatMap((line, index) => [
        ...(index > 0 ? [{ type: "hardBreak" }] : []),
        ...(line ? [{ type: "text", text: line }] : []),
      ]);
    return content.length > 0
      ? { type: "paragraph", content }
      : { type: "paragraph" };
  });
}

function makePasteToken(existing: string, pasted: string): string {
  const combined = `${existing}\n${pasted}`;
  let token = `LBMARKDOWNPASTE${Date.now().toString(36)}${Math.random().toString(36).slice(2, 8)}`;
  while (combined.includes(token)) {
    token = `${token}x`;
  }
  return token;
}

export const RichMarkdownEditor = forwardRef<
  RichMarkdownEditorHandle,
  RichMarkdownEditorProps
>(function RichMarkdownEditor(
  {
    value,
    onValueChange,
    onModeChange,
    onPasteText,
    onActiveChange,
    entryLinks,
    brokenLabel,
    placeholder,
    readOnly = false,
    required,
    labelId,
    describedBy,
    className,
  },
  ref,
) {
  const lastEmittedRef = useRef(value);
  const suppressUpdateRef = useRef(false);
  const pickerSelectionRef = useRef<{ from: number; to: number } | null>(null);
  const entryLinksRef = useRef(entryLinks);
  const brokenLabelRef = useRef(brokenLabel);
  const onValueChangeRef = useRef(onValueChange);
  const onModeChangeRef = useRef(onModeChange);
  const onPasteTextRef = useRef(onPasteText);
  const onActiveChangeRef = useRef(onActiveChange);
  const [emitTick, setEmitTick] = useState(0);

  entryLinksRef.current = entryLinks;
  brokenLabelRef.current = brokenLabel;
  onValueChangeRef.current = onValueChange;
  onModeChangeRef.current = onModeChange;
  onPasteTextRef.current = onPasteText;
  onActiveChangeRef.current = onActiveChange;

  const extensions = useMemo(
    () => [
      StarterKit.configure({
        heading: { levels: [1, 2, 3], HTMLAttributes: { dir: "auto" } },
        paragraph: { HTMLAttributes: { dir: "auto" } },
        bulletList: { HTMLAttributes: { dir: "auto" } },
        orderedList: { HTMLAttributes: { dir: "auto" } },
        listItem: { HTMLAttributes: { dir: "auto" } },
        blockquote: { HTMLAttributes: { dir: "auto" } },
        code: { HTMLAttributes: { dir: "ltr" } },
        codeBlock: { HTMLAttributes: { dir: "ltr" } },
        underline: false,
        strike: false,
        horizontalRule: false,
        link: false,
      }),
      formattedGuards,
      buildEntryLinkExtension(entryLinksRef, brokenLabelRef),
      Markdown,
      Placeholder.configure({ placeholder: placeholder ?? "" }),
    ],
    // eslint-disable-next-line react-hooks/exhaustive-deps -- Placeholder text updates via the extension options effect below.
    [],
  );

  const handlePaste = useMemo(
    () => (view: { editable: boolean }, event: ClipboardEvent) => {
      if (!view.editable) return false;
      const plain = event.clipboardData?.getData("text/plain") ?? "";
      if (!plain) return false;
      const cleanedResult = onPasteTextRef.current
        ? onPasteTextRef.current(plain)
        : { value: plain, removed: 0 };
      const cleaned = cleanedResult.value.replace(/\r\n?/g, "\n");
      const instance = editorRef.current;
      if (!instance) return false;

      if (!canEditFormatted(cleaned)) {
        event.preventDefault();
        const token = makePasteToken(lastEmittedRef.current, cleaned);
        suppressUpdateRef.current = true;
        let serialized: string;
        try {
          instance.commands.insertContent({ type: "text", text: token });
          serialized = instance.getMarkdown();
        } finally {
          suppressUpdateRef.current = false;
        }
        const index = serialized.indexOf(token);
        const merged =
          index === -1
            ? cleaned
            : (() => {
                const before = serialized.slice(0, index);
                const after = serialized.slice(index + token.length);
                const multiLine = cleaned.includes("\n");
                const padBefore =
                  multiLine && before && !before.endsWith("\n") ? "\n\n" : "";
                const padAfter =
                  multiLine && after && !after.startsWith("\n") ? "\n\n" : "";
                return `${before}${padBefore}${cleaned}${padAfter}${after}`;
              })();
        lastEmittedRef.current = merged;
        onValueChangeRef.current(merged);
        onModeChangeRef.current?.("markdown");
        return true;
      }

      if (looksLikeMarkdown(cleaned)) {
        event.preventDefault();
        instance.commands.insertContent(cleaned, { contentType: "markdown" });
        return true;
      }

      if (cleanedResult.removed > 0) {
        event.preventDefault();
        if (cleaned) instance.commands.insertContent(plainTextContent(cleaned));
        else instance.commands.deleteSelection();
        return true;
      }

      return false;
    },
    [],
  );

  const editor = useEditor({
    extensions,
    content: value,
    contentType: "markdown",
    editable: !readOnly,
    immediatelyRender: false,
    editorProps: {
      attributes: {
        role: "textbox",
        "aria-multiline": "true",
        "aria-labelledby": labelId,
        ...(describedBy ? { "aria-describedby": describedBy } : {}),
        ...(required ? { "aria-required": "true" } : {}),
        spellcheck: "true",
        "data-markdown-surface": "",
      },
      handlePaste,
    },
    onUpdate: ({ editor: current, transaction }) => {
      if (!transaction.docChanged || suppressUpdateRef.current) {
        return;
      }
      const markdown = current.getMarkdown();
      lastEmittedRef.current = markdown;
      onValueChangeRef.current(markdown);
      // Bumping this ensures parent-side secret stripping re-syncs even when `value` stays unchanged.
      setEmitTick((count) => count + 1);
    },
  });

  const editorRef = useRef(editor);
  editorRef.current = editor;

  useEffect(() => {
    if (!editor) return;
    editor.setEditable(!readOnly);
  }, [editor, readOnly]);

  useEffect(() => {
    if (!editor || editor.isDestroyed) return;
    const ext = editor.extensionManager.extensions.find(
      (item) => item.name === "placeholder",
    );
    if (ext) {
      (ext.options as PlaceholderOptions).placeholder = placeholder ?? "";
      editor.view.dispatch(editor.state.tr);
    }
  }, [editor, placeholder]);

  useEffect(() => {
    if (!editor || editor.isDestroyed) return;
    editor.setOptions({
      editorProps: {
        attributes: {
          role: "textbox",
          "aria-multiline": "true",
          "aria-labelledby": labelId,
          ...(describedBy ? { "aria-describedby": describedBy } : {}),
          ...(required ? { "aria-required": "true" } : {}),
          spellcheck: "true",
          "data-markdown-surface": "",
        },
        handlePaste,
      },
    });
  }, [editor, labelId, describedBy, required, handlePaste]);

  useEffect(() => {
    if (!editor || editor.isDestroyed) return;
    editor.view.dispatch(editor.state.tr.setMeta(entryLinkPluginKey, true));
  }, [editor, entryLinks, brokenLabel]);

  useEffect(() => {
    if (!editor || editor.isDestroyed) return;
    if (value === lastEmittedRef.current) return;
    if (editor.view.composing) return;
    if (!canEditFormatted(value)) {
      lastEmittedRef.current = value;
      onModeChangeRef.current?.("markdown");
      return;
    }
    lastEmittedRef.current = value;
    editor.commands.setContent(value, {
      contentType: "markdown",
      emitUpdate: false,
    });
    pickerSelectionRef.current = null;
  }, [editor, value, emitTick]);

  const active = useEditorState({
    editor,
    selector: ({ editor: current }) =>
      current
        ? {
            heading: current.isActive("heading"),
            bold: current.isActive("bold"),
            list: current.isActive("bulletList"),
            link: current.isActive("link"),
          }
        : { heading: false, bold: false, list: false, link: false },
  });

  const lastActiveRef = useRef<RichFormattingState | null>(null);

  useEffect(() => {
    if (!active) return;
    const prev = lastActiveRef.current;
    if (
      prev &&
      prev.heading === active.heading &&
      prev.bold === active.bold &&
      prev.list === active.list &&
      prev.link === active.link
    ) {
      return;
    }
    lastActiveRef.current = active;
    onActiveChangeRef.current?.(active);
  }, [active]);

  useImperativeHandle(
    ref,
    () => ({
      focus: () => {
        editor?.commands.focus();
      },
      toggleHeading: () => {
        if (!editor || readOnly) return;
        if (editor.isActive("heading")) {
          editor.chain().focus().setParagraph().run();
        } else {
          editor.chain().focus().setHeading({ level: 2 }).run();
        }
      },
      toggleBold: () => {
        if (!editor || readOnly) return;
        editor.chain().focus().toggleBold().run();
      },
      toggleList: () => {
        if (!editor || readOnly) return;
        editor.chain().focus().toggleBulletList().run();
      },
      captureSelection: () => {
        if (!editor) {
          pickerSelectionRef.current = null;
          return;
        }
        const { from, to } = editor.state.selection;
        pickerSelectionRef.current = { from, to };
      },
      insertEntryLink: (entry) => {
        if (!editor || readOnly) return;
        const selection = pickerSelectionRef.current;
        pickerSelectionRef.current = null;
        if (!selection) {
          editor.commands.focus();
          return;
        }
        const href = `entry:${entry.slug}`;
        if (selection.from !== selection.to) {
          const chain = editor.chain().focus().setTextSelection(selection);
          if (editor.isActive("link")) chain.extendMarkRange("link");
          chain.setLink({ href }).run();
          return;
        }
        editor
          .chain()
          .focus()
          .setTextSelection(selection)
          .insertContent({
            type: "text",
            text: entry.name,
            marks: [{ type: "link", attrs: { href } }],
          })
          .unsetMark("link")
          .run();
      },
    }),
    [editor, readOnly],
  );

  return <EditorContent editor={editor} className={className} />;
});
