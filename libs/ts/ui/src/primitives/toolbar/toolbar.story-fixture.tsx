"use client";

import { Pencil } from "lucide-react";
import { useId, useLayoutEffect, useRef, useState } from "react";
import { cx } from "../../styles/cx";
import { Card } from "../card";
import { Kbd } from "../kbd";
import { Textarea } from "../textarea";
import { Tray, TrayHeader } from "../tray";
import { MarkdownToolbar, ToolbarView, type ToolbarMode } from "./index";
import { ToolbarPreview } from "./toolbar-preview.story-fixture";
import styles from "./toolbar-stories.module.css";

const refundPolicy =
  "## When Harbor asks first\nHarbor asks Dana or Miles before any refund over $500, and waits for an answer.\n\n" +
  "- Partial refunds **count toward** the cap\n- Store credit never needs a person\n\nThe [returns page](https://rowanfield.example/returns) has the rest.";

function Shortcuts() {
  return (
    <p className={styles.hint}>
      <Kbd label="Command">⌘</Kbd>
      <Kbd>B</Kbd>
      {" bold · "}
      <Kbd label="Command">⌘</Kbd>
      <Kbd>I</Kbd>
      {" italic · Markdown works too"}
    </p>
  );
}

export function MarkdownToolbarExample({
  initialValue = refundPolicy,
  formatsOn = false,
  narrow = false,
  phone = false,
}: {
  initialValue?: string;
  formatsOn?: boolean;
  narrow?: boolean;
  phone?: boolean;
}) {
  const editorRef = useRef<HTMLTextAreaElement>(null);
  const editorId = useId();
  const previewId = useId();
  const [mode, setMode] = useState<ToolbarMode>("write");
  const [value, setValue] = useState(initialValue);
  const [previewHeight, setPreviewHeight] = useState<number>();
  const preview = mode === "preview";

  useLayoutEffect(() => {
    const editor = editorRef.current;
    if (!editor) return;
    const caret = formatsOn
      ? initialValue.indexOf("count toward") + 3
      : initialValue.length;
    if (formatsOn) editor.focus({ preventScroll: true });
    editor.setSelectionRange(caret, caret);
  }, [formatsOn, initialValue]);

  function changeMode(next: ToolbarMode) {
    if (next === "preview" && mode !== "preview")
      setPreviewHeight(editorRef.current?.offsetHeight);
    setMode(next);
  }

  const editor = (
    <div className={cx(styles.composer, phone && styles.phoneComposer)}>
      {phone && (
        <ToolbarView
          controls={preview ? previewId : editorId}
          mode={mode}
          onModeChange={changeMode}
        />
      )}
      <div className={styles.editor}>
        <MarkdownToolbar
          aria-controls={editorId}
          editorRef={editorRef}
          value={value}
          variant={phone ? "phone" : "persistent"}
          mode={mode}
          onModeChange={phone ? undefined : changeMode}
        />
        <Textarea
          id={editorId}
          ref={editorRef}
          className={styles.text}
          aria-label="Refund policy, in Markdown"
          value={value}
          onValueChange={setValue}
          rows={6}
          spellCheck={false}
          hidden={preview}
        />
        {preview && (
          <div
            id={previewId}
            className={styles.preview}
            style={{ minBlockSize: previewHeight }}
          >
            <ToolbarPreview markdown={value} />
          </div>
        )}
      </div>
    </div>
  );

  if (phone) return editor;
  return (
    <div className={styles.stage}>
      <Tray>
        <TrayHeader icon={Pencil} heading={<h2>Refund policy</h2>} />
        <Card className={cx(styles.sheet, narrow && styles.narrow)}>
          {editor}
          <Shortcuts />
        </Card>
      </Tray>
    </div>
  );
}
