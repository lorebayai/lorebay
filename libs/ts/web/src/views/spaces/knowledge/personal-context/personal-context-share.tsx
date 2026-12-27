"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { CapabilityLine } from "@lorebay/ui/capability-line";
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
  type PersonalContextAccess,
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
  access,
  start,
  initial,
  moved,
  onDirtyChange,
  onPreview,
  onCancel,
}: {
  session: PersonalContextSession;
  source: PersonalContextSource;
  access: PersonalContextAccess;
  start: PersonalContextDocument;
  initial?: Partial<ShareDraft>;
  moved: boolean;
  onDirtyChange: (dirty: boolean) => void;
  onPreview: (
    preview: PersonalContextSharePreview,
    share: PersonalContextShare,
    from: PersonalContextDocument,
  ) => void;
  onCancel: () => void;
}) {
  const t = useTranslations();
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
      ? t("web.library.personalContext.linesMissing")
      : undefined;
  const pathMissing =
    tried && !hasText(path)
      ? t("web.library.personalContext.pathMissing")
      : undefined;
  const summaryMissing =
    tried && !hasText(summary)
      ? t("web.library.personalContext.summaryMissing")
      : undefined;
  const serverFields = outcome?.fields;
  const pathServerError = !edited.path ? serverFields?.path : undefined;
  const summaryServerError = !edited.summary
    ? serverFields?.summary
    : undefined;
  const pathError = pathMissing ?? pathServerError;
  const summaryError = summaryMissing ?? summaryServerError;
  const hasFieldErrors = Boolean(serverFields?.path || serverFields?.summary);
  const writable = access.kind === "write";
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

  const dirty =
    range !== null ||
    path !== (initial?.path ?? "") ||
    summary !== (initial?.summary ?? "");
  useEffect(() => {
    onDirtyChange(dirty);
  }, [dirty, onDirtyChange]);

  function readLinesAgain() {
    readAgain();
    const target =
      linesBox.current?.querySelector<HTMLElement>(
        "[tabindex='0'], [role='option'], [role='listbox']",
      ) ?? heading.current;
    target?.focus({ preventScroll: true });
  }

  function preview() {
    if (!writable || current.text === null) return;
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
    <PanelStep
      title={t("web.library.personalContext.proposeToKnowledge")}
      moved={moved}
      headingRef={heading}
    >
      {changed && (
        <StepOutcome
          session={session}
          hideOutcome={hasFieldErrors}
          canRetry={writable}
          onRetry={writable ? preview : undefined}
          onReadAgain={readLinesAgain}
        />
      )}
      {current.text === null ? (
        <p className={css.empty}>{t("web.library.personalContext.empty")}</p>
      ) : (
        <Field invalid={Boolean(linesMissing)}>
          <div ref={linesBox}>
            <LinePicker
              className={css.sharePicker}
              label={t("web.library.personalContext.linesToShare")}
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
        <FieldLabel>{t("web.library.personalContext.pathLabel")}</FieldLabel>
        <Input
          ref={pathField}
          dir="auto"
          placeholder={t("web.library.personalContext.pathPlaceholder")}
          readOnly={previewing}
          value={path}
          onValueChange={(next) => {
            setEdited((was) => ({ ...was, path: true }));
            setPath(next);
          }}
        />
        <FieldDescription>
          <bdi dir="auto">
            {t("web.library.personalContext.pathDescription")}
          </bdi>
        </FieldDescription>
        {pathError && <FieldError match>{pathError}</FieldError>}
      </Field>
      <Field invalid={Boolean(summaryError)}>
        <FieldLabel>{t("web.library.personalContext.summaryLabel")}</FieldLabel>
        <Input
          ref={summaryField}
          dir="auto"
          placeholder={t("web.library.personalContext.summaryPlaceholder")}
          readOnly={previewing}
          value={summary}
          onValueChange={(next) => {
            setEdited((was) => ({ ...was, summary: true }));
            setSummary(next);
          }}
        />
        {summaryError && <FieldError match>{summaryError}</FieldError>}
      </Field>
      {!writable && (
        <CapabilityLine cause="read-only">{access.reason}</CapabilityLine>
      )}
      {!changed && (
        <StepOutcome
          session={session}
          hideOutcome={hasFieldErrors}
          canRetry={writable}
          onRetry={writable ? preview : undefined}
          onReadAgain={readLinesAgain}
        />
      )}
      <SidePanelActions
        other={
          <Button size="page-action" disabled={busy} onClick={onCancel}>
            {t("web.library.personalContext.cancel")}
          </Button>
        }
        main={
          current.text === null ? undefined : (
            <Button
              size="page-action"
              variant="primary"
              disabled={!writable || !range || (busy && !previewing)}
              focusableWhenDisabled={!writable}
              loading={previewing}
              onClick={preview}
            >
              {t("web.library.personalContext.preview")}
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
  access,
  start,
  share,
  preview,
  moved,
  onDirtyChange,
  onSent,
  onCancel,
  onReadAgain,
  onReload,
}: {
  session: PersonalContextSession;
  source: PersonalContextSource;
  access: PersonalContextAccess;
  start: PersonalContextDocument;
  share: PersonalContextShare;
  preview: PersonalContextSharePreview;
  moved: boolean;
  onDirtyChange: (dirty: boolean) => void;
  onSent: (from: PersonalContextDocument) => void;
  onCancel: () => void;
  onReadAgain: () => void;
  onReload: () => void;
}) {
  const t = useTranslations();
  const { document, pending, outcome, shareUncertain, run } = session;
  const current = document ?? start;
  const changed = current.revision !== start.revision;
  const writable = access.kind === "write";
  const busy = Boolean(pending);
  const sending = pending === "share";
  const uncertain = outcome?.kind === "unknown" || shareUncertain;

  useEffect(() => {
    onDirtyChange(true);
  }, [onDirtyChange]);

  return (
    <PanelStep
      title={t("web.library.personalContext.reviewBeforeSending")}
      moved={moved}
    >
      <Removals removed={preview.removed} />
      <DescriptionList
        items={[
          {
            term: t("web.library.personalContext.nameLabel"),
            description: preview.name,
          },
          {
            term: t("web.library.personalContext.pathLabel"),
            description: preview.path,
          },
          {
            term: t("web.library.personalContext.summaryLabel"),
            description: preview.summary,
          },
        ]}
      />
      <div className={css.version}>
        <h3>{t("web.library.personalContext.excerptToPropose")}</h3>
        <PlainText>{preview.body}</PlainText>
      </div>
      <Notice tone="info" variant="boxed">
        {preview.audience}
      </Notice>
      {!writable && (
        <CapabilityLine cause="read-only">{access.reason}</CapabilityLine>
      )}
      {outcome || !shareUncertain ? (
        <StepOutcome
          session={session}
          canRetry={writable}
          onReadAgain={onReadAgain}
          onReload={onReload}
        />
      ) : (
        <div className={css.outcome}>
          <OutcomeLine
            outcome={{
              kind: "unknown",
              message: t("web.library.personalContext.shareUncertain"),
            }}
            action={{
              label: t("web.library.personalContext.reload"),
              onClick: onReload,
            }}
          />
        </div>
      )}
      <SidePanelActions
        other={
          <Button size="page-action" disabled={busy} onClick={onCancel}>
            {t("web.library.personalContext.cancel")}
          </Button>
        }
        main={
          <Button
            size="page-action"
            variant="primary"
            disabled={!writable || busy || uncertain || changed}
            focusableWhenDisabled={!writable || uncertain || changed}
            loading={sending}
            onClick={() => {
              if (!writable) return;
              void run(
                "share",
                () => source.share({ ...share, revision: start.revision }),
                () => {
                  onSent(document ?? start);
                },
              );
            }}
          >
            {t("web.library.personalContext.sendForReview")}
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
  const t = useTranslations();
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
    <PanelStep
      title={t("web.library.personalContext.sentForReview")}
      moved={moved}
      headingRef={headingRef}
    >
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
            {t("web.library.personalContext.changedAfterSent")}
          </p>
          <SidePanelActions
            main={
              <Button size="page-action" disabled={busy} onClick={onKeep}>
                {t("web.library.personalContext.backToPersonalContext")}
              </Button>
            }
          />
        </>
      ) : (
        <>
          <p className={css.disclosure}>
            {rest === null
              ? t("web.library.personalContext.sharedAllConfirm")
              : t("web.library.personalContext.removeLinesConfirm")}
          </p>
          {rest !== null && (
            <>
              <div className={css.version}>
                <h3>{t("web.library.personalContext.whatStays")}</h3>
                <PlainText>{rest}</PlainText>
              </div>
              <SaveDisclosure agents={agents} />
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
                {rest === null
                  ? t("web.library.personalContext.keepEverything")
                  : t("web.library.personalContext.keepLines")}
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
                  {t("web.library.personalContext.delete")}
                </Button>
              ) : (
                <Button
                  size="page-action"
                  variant="primary"
                  disabled={busy && !saving}
                  loading={saving}
                  onClick={remove}
                >
                  {t("web.library.personalContext.removeLines")}
                </Button>
              )
            }
          />
        </>
      )}
    </PanelStep>
  );
}
