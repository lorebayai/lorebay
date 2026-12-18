"use client";

import { Button } from "@lorebay/ui/button";
import { DescriptionList } from "@lorebay/ui/description-list";
import {
  Field,
  FieldDescription,
  FieldError,
  FieldLabel,
} from "@lorebay/ui/field";
import { Input } from "@lorebay/ui/input";
import { LinePicker, type LineRange } from "@lorebay/ui/line-picker";
import { Notice } from "@lorebay/ui/notice";
import { OutcomeLine } from "@lorebay/ui/outcome-line";
import { SidePanelActions } from "@lorebay/ui/side-panel";
import { useEffect, useRef, useState, type RefObject } from "react";
import {
  hasText,
  linesOf,
  withoutLines,
  type PersonalContextDocument,
  type PersonalContextRemoval,
  type PersonalContextShare,
  type PersonalContextSharePreview,
  type PersonalContextSource,
} from "./personal-context-model";
import {
  PanelStep,
  PlainText,
  Removals,
  SaveDisclosure,
  StepOutcome,
  type LinkToAgents,
} from "./personal-context-parts";
import type { PersonalContextSession } from "./personal-context-session";
import css from "./personal-context.module.css";

type ShareDraft = Omit<PersonalContextShare, "revision">;

export function ShareStep({
  session,
  source,
  start,
  initial,
  moved,
  onPreview,
  onCancel,
}: {
  session: PersonalContextSession;
  source: PersonalContextSource;
  start: PersonalContextDocument;
  initial?: Partial<ShareDraft>;
  moved: boolean;
  onPreview: (
    preview: PersonalContextSharePreview,
    share: PersonalContextShare,
    from: PersonalContextDocument,
  ) => void;
  onCancel: () => void;
}) {
  const { document, pending, outcome, run, readAgain } = session;
  const current = document ?? start;
  const changed = current.revision !== start.revision;
  const lines = current.text === null ? [] : linesOf(current.text);
  const [selection, setSelection] = useState<{
    revision: string;
    range: LineRange | null;
  }>(() => ({
    revision: start.revision,
    range:
      initial?.firstLine != null && initial.lastLine != null
        ? { first: initial.firstLine, last: initial.lastLine }
        : null,
  }));
  const range =
    selection.revision === current.revision ? selection.range : null;

  const [path, setPath] = useState(initial?.path ?? "");
  const [summary, setSummary] = useState(initial?.summary ?? "");
  const [tried, setTried] = useState(false);
  const [edited, setEdited] = useState<{ path?: boolean; summary?: boolean }>(
    {},
  );
  const heading = useRef<HTMLHeadingElement>(null);
  const linesBox = useRef<HTMLDivElement>(null);
  const pathField = useRef<HTMLInputElement>(null);
  const summaryField = useRef<HTMLInputElement>(null);

  const linesMissing =
    tried && !range && current.text !== null
      ? "Choose one line or a range of lines."
      : undefined;
  const pathMissing =
    tried && !hasText(path) ? "Enter a Knowledge path." : undefined;
  const summaryMissing =
    tried && !hasText(summary) ? "Write a one-line summary." : undefined;
  const serverFields = outcome?.fields;
  const pathServerError = !edited.path ? serverFields?.path : undefined;
  const summaryServerError = !edited.summary
    ? serverFields?.summary
    : undefined;
  const pathError = pathMissing ?? pathServerError;
  const summaryError = summaryMissing ?? summaryServerError;
  const hasFieldErrors = Boolean(serverFields?.path || serverFields?.summary);
  const busy = Boolean(pending);
  const previewing = pending === "preview-share";
  const wasChanged = useRef(changed);

  useEffect(() => {
    // Move focus to the step heading when a concurrent change clears the picked lines and disables Preview.
    if (!wasChanged.current && changed) {
      heading.current?.focus({ preventScroll: true });
    }
    wasChanged.current = changed;
  }, [changed]);

  function readLinesAgain() {
    readAgain();
    const target =
      linesBox.current?.querySelector<HTMLElement>(
        "[tabindex='0'], [role='option'], [role='listbox']",
      ) ?? heading.current;
    target?.focus({ preventScroll: true });
  }

  function preview() {
    if (current.text === null) return;
    if (!range || !hasText(path) || !hasText(summary)) {
      setTried(true);
      if (!range) {
        linesBox.current
          ?.querySelector<HTMLElement>("[tabindex='0'], [role='option']")
          ?.focus();
      } else if (!hasText(path)) {
        pathField.current?.focus();
      } else {
        summaryField.current?.focus();
      }
      return;
    }
    setTried(false);
    setEdited({});
    const draft: PersonalContextShare = {
      revision: current.revision,
      firstLine: range.first,
      lastLine: range.last,
      path: path.trim(),
      summary: summary.trim(),
    };
    void run(
      "preview-share",
      () => source.previewShare(draft),
      (result) => {
        onPreview(result, draft, current);
      },
    );
  }

  return (
    <PanelStep title="Propose to Knowledge" moved={moved} headingRef={heading}>
      {changed && (
        <StepOutcome
          session={session}
          hideOutcome={hasFieldErrors}
          onRetry={preview}
          onReadAgain={readLinesAgain}
        />
      )}
      {current.text === null ? (
        <p className={css.empty}>No Personal context in this space.</p>
      ) : (
        <Field invalid={Boolean(linesMissing)}>
          <div ref={linesBox}>
            <LinePicker
              className={css.sharePicker}
              label="Lines to share"
              lines={lines}
              value={range}
              readOnly={previewing}
              onValueChange={(next) => {
                setSelection({ revision: current.revision, range: next });
              }}
            />
          </div>
          {linesMissing && <FieldError match>{linesMissing}</FieldError>}
        </Field>
      )}
      <Field invalid={Boolean(pathError)}>
        <FieldLabel>Path</FieldLabel>
        <Input
          ref={pathField}
          dir="auto"
          placeholder="e.g. brand/prices-and-names"
          readOnly={previewing}
          value={path}
          onValueChange={(next) => {
            setEdited((was) => ({ ...was, path: true }));
            setPath(next);
          }}
        />
        <FieldDescription>
          <bdi dir="auto">
            Folder and page name in this space’s Knowledge library.
          </bdi>
        </FieldDescription>
        {pathError && <FieldError match>{pathError}</FieldError>}
      </Field>
      <Field invalid={Boolean(summaryError)}>
        <FieldLabel>Summary</FieldLabel>
        <Input
          ref={summaryField}
          dir="auto"
          placeholder="One-line summary for reviewers"
          readOnly={previewing}
          value={summary}
          onValueChange={(next) => {
            setEdited((was) => ({ ...was, summary: true }));
            setSummary(next);
          }}
        />
        {summaryError && <FieldError match>{summaryError}</FieldError>}
      </Field>
      {!changed && (
        <StepOutcome
          session={session}
          hideOutcome={hasFieldErrors}
          onRetry={preview}
          onReadAgain={readLinesAgain}
        />
      )}
      <SidePanelActions
        other={
          <Button size="page-action" disabled={busy} onClick={onCancel}>
            Cancel
          </Button>
        }
        main={
          current.text === null ? undefined : (
            <Button
              size="page-action"
              variant="primary"
              disabled={!range || (busy && !previewing)}
              loading={previewing}
              onClick={preview}
            >
              Preview
            </Button>
          )
        }
      />
    </PanelStep>
  );
}

export function SharePreview({
  session,
  source,
  start,
  share,
  preview,
  moved,
  onSent,
  onCancel,
  onReadAgain,
  onReload,
}: {
  session: PersonalContextSession;
  source: PersonalContextSource;
  start: PersonalContextDocument;
  share: PersonalContextShare;
  preview: PersonalContextSharePreview;
  moved: boolean;
  onSent: (from: PersonalContextDocument) => void;
  onCancel: () => void;
  onReadAgain: () => void;
  onReload: () => void;
}) {
  const { document, pending, outcome, shareUncertain, run } = session;
  const current = document ?? start;
  const changed = current.revision !== start.revision;
  const busy = Boolean(pending);
  const sending = pending === "share";
  const uncertain = outcome?.kind === "unknown" || shareUncertain;

  return (
    <PanelStep title="Review before sending" moved={moved}>
      <Removals removed={preview.removed} />
      <DescriptionList
        items={[
          { term: "Name", description: preview.name },
          { term: "Path", description: preview.path },
          { term: "Summary", description: preview.summary },
        ]}
      />
      <div className={css.version}>
        <h3>Excerpt to propose</h3>
        <PlainText>{preview.body}</PlainText>
      </div>
      <Notice tone="info" variant="boxed">
        {preview.audience}
      </Notice>
      {outcome || !shareUncertain ? (
        <StepOutcome
          session={session}
          onReadAgain={onReadAgain}
          onReload={onReload}
        />
      ) : (
        <div className={css.outcome}>
          <OutcomeLine
            outcome={{
              kind: "unknown",
              message:
                "No answer came back. It may have gone through — reload before trying again.",
            }}
            action={{ label: "Reload", onClick: onReload }}
          />
        </div>
      )}
      <SidePanelActions
        other={
          <Button size="page-action" disabled={busy} onClick={onCancel}>
            Cancel
          </Button>
        }
        main={
          <Button
            size="page-action"
            variant="primary"
            disabled={busy || uncertain || changed}
            focusableWhenDisabled={uncertain || changed}
            loading={sending}
            onClick={() => {
              void run(
                "share",
                () => source.share({ ...share, revision: start.revision }),
                () => {
                  onSent(document ?? start);
                },
              );
            }}
          >
            Send for review
          </Button>
        }
      />
    </PanelStep>
  );
}

export function SentStep({
  session,
  source,
  start,
  share,
  moved,
  confirming,
  agents,
  headingRef,
  deleteButtonRef,
  onKeep,
  onRemoved,
  onDelete,
}: {
  session: PersonalContextSession;
  source: PersonalContextSource;
  start: PersonalContextDocument;
  share: PersonalContextShare;
  moved: boolean;
  confirming: boolean;
  agents: LinkToAgents;
  headingRef: RefObject<HTMLHeadingElement | null>;
  deleteButtonRef: RefObject<HTMLButtonElement | null>;
  onKeep: () => void;
  onRemoved: (removed: readonly PersonalContextRemoval[]) => void;
  onDelete: () => void;
}) {
  const { document, pending, run, readAgain } = session;
  const current = document ?? start;
  const changed = current.revision !== start.revision;
  const rest =
    current.text === null
      ? null
      : withoutLines(current.text, share.firstLine, share.lastLine);
  const busy = Boolean(pending);
  const saving = pending === "save";
  const deleting = pending === "preview-delete";
  const wasChanged = useRef(changed);

  useEffect(() => {
    if (!wasChanged.current && changed && !confirming) {
      headingRef.current?.focus({ preventScroll: true });
    }
    wasChanged.current = changed;
  }, [changed, confirming, headingRef]);

  function remove() {
    if (rest === null) return;
    void run(
      "save",
      () => source.save({ revision: current.revision, text: rest }),
      ({ removed }) => {
        onRemoved(removed);
      },
    );
  }

  return (
    <PanelStep title="Sent for review" moved={moved} headingRef={headingRef}>
      {changed ? (
        <>
          <StepOutcome
            session={session}
            onReadAgain={() => {
              onKeep();
              readAgain();
            }}
          />
          <p className={css.disclosure}>
            Personal context changed after these lines were sent. Keep the
            current text and check it before removing anything.
          </p>
          <SidePanelActions
            main={
              <Button size="page-action" disabled={busy} onClick={onKeep}>
                Back to Personal context
              </Button>
            }
          />
        </>
      ) : (
        <>
          <p className={css.disclosure}>
            {rest === null
              ? "You shared all of your Personal context. Delete Personal context from this space?"
              : "Remove these lines from Personal context?"}
          </p>
          {rest !== null && (
            <>
              <div className={css.version}>
                <h3>What stays</h3>
                <PlainText>{rest}</PlainText>
              </div>
              <SaveDisclosure text={current.disclosure} agents={agents} />
            </>
          )}
          {!confirming && (
            <StepOutcome
              session={session}
              onRetry={rest === null ? undefined : remove}
            />
          )}
          <SidePanelActions
            other={
              <Button size="page-action" disabled={busy} onClick={onKeep}>
                {rest === null ? "Keep everything" : "Keep lines"}
              </Button>
            }
            main={
              rest === null ? (
                <Button
                  ref={deleteButtonRef}
                  size="page-action"
                  variant="primary"
                  disabled={busy && !deleting}
                  loading={deleting}
                  onClick={onDelete}
                >
                  Delete
                </Button>
              ) : (
                <Button
                  size="page-action"
                  variant="primary"
                  disabled={busy && !saving}
                  loading={saving}
                  onClick={remove}
                >
                  Remove lines
                </Button>
              )
            }
          />
        </>
      )}
    </PanelStep>
  );
}
