"use client";

import { useTranslations } from "#translator";
import {
  Radio as UiRadio,
  RadioGroup as UiRadioGroup,
} from "@ui-sdk/react/radio";
import { Textarea as UiTextarea } from "@ui-sdk/react/textarea";
import { ChevronRight } from "lucide-react";
import {
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ComponentProps,
  type ReactNode,
} from "react";
import { useFormats } from "../../../format";
import { Icon } from "../../../icon";
import { PhoneSheet, PhoneSheetContent } from "../../../patterns/phone-sheet";
import { Button } from "../../../primitives/button";
import { Input } from "../../../primitives/input";
import {
  Dialog,
  DialogBackdrop,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from "../../../primitives/dialog";
import { Link } from "../../../primitives/link";
import { Spinner } from "../../../primitives/spinner";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { cx } from "../../../styles/cx";
import { CheckPip } from "../check-pips";
import {
  CheckRow,
  type CheckRowFinding,
  type CheckRowProps,
} from "../check-row";
import {
  datedReadingWords,
  meetsTarget,
  type TargetReading,
} from "../target-readings";
import styles from "./finding-form.module.css";

export type FindingFormResult = "pass" | "fail";

export interface FindingFormDraft {
  result?: FindingFormResult;
  /** A target check's reading as typed, in the check's unit. */
  value?: string;
  evidence: string;
}

export interface FindingFormSubmission {
  /** Stable identity used when saving, independent of the displayed check key. */
  checkId: string;
  checkKey: string;
  revision: string;
  /** On a target check, whether the reading meets the target. */
  result: FindingFormResult;
  evidence: string;
  reading?: { value: number; unit: string };
}

export interface FindingFormReceipt {
  reviewer: string;
  reviewerName: string;
  date: string;
  /** ISO 8601 time of the finding; a target check's figure plots its reading there. */
  at?: string;
  evidenceLink?: { label: string; href: string };
}

export interface FindingFormWordingChange {
  previous: string;
  author: string;
  against: string;
  rationale: string;
}

export type FindingFormProps = {
  check: Pick<
    CheckRowProps,
    | "checkKey"
    | "wording"
    | "state"
    | "status"
    | "metadata"
    | "proof"
    | "finding"
    | "kind"
    | "beside"
  > & {
    /** Stable identity across wording revisions, unique across goals. */
    id: string;
    revision: string;
  };
  goal: string;
  /** On a judgment check, whether the reader is its deciding person. */
  decides?: boolean;
  variant?: "inline" | "dialog" | "phone";
  requestContext?: string;
  latest?: { label: string; evidence?: { label: string; href?: string } };
  wordingChange?: FindingFormWordingChange;
  /** Initial draft for this check identity. */
  defaultDraft?: FindingFormDraft;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onSave: (
    finding: FindingFormSubmission,
    options: { signal: AbortSignal },
  ) => FindingFormReceipt | Promise<FindingFormReceipt>;
  className?: string;
};

const emptyDraft: FindingFormDraft = { evidence: "" };

function RadioGroup({
  className,
  ...props
}: Omit<ComponentProps<typeof UiRadioGroup>, "className"> & {
  className?: string;
}) {
  return <UiRadioGroup {...props} className={cx(styles.options, className)} />;
}

function Radio({
  className,
  ...props
}: Omit<ComponentProps<typeof UiRadio>, "className"> & { className?: string }) {
  return <UiRadio {...props} className={cx(styles.option, className)} />;
}

function Textarea({
  className,
  ...props
}: Omit<ComponentProps<typeof UiTextarea>, "className"> & {
  className?: string;
}) {
  return <UiTextarea {...props} className={cx(styles.evidence, className)} />;
}

interface SavedFinding {
  submission: FindingFormSubmission;
  receipt: FindingFormReceipt;
  savedAt: string;
  originalCheck: FindingFormProps["check"];
}

interface Editor {
  revision: string;
  open: boolean;
  draft: FindingFormDraft;
  phase: "edit" | "saving" | "saved";
  revised?: boolean;
  failed?: boolean;
  triedWithoutValue?: boolean;
  savedFinding?: SavedFinding;
  savedReadings: SavedFinding[];
}

function readValue(typed: string | undefined, unit: string) {
  const match =
    /^([+-]?(?:(?:\d{1,3}(?:,\d{3})+|\d+)(?:\.\d+)?|\.\d+))\s*((?![\d.,])\S*)$/u.exec(
      typed?.trim() ?? "",
    );
  const value = Number(match?.[1]?.replaceAll(",", ""));
  const typedUnit = match?.[2] ?? "";
  if (!match || !Number.isFinite(value)) return {};
  if (typedUnit && typedUnit !== unit) return { otherUnit: typedUnit };
  return { value };
}

function sameFinding(a?: CheckRowFinding, b?: CheckRowFinding) {
  if (!a || !b) return a === b;
  if (a.text !== b.text) return false;
  if (a.kind === "note" && b.kind === "note") {
    return (
      a.evidence?.label === b.evidence?.label &&
      a.evidence?.href === b.evidence?.href
    );
  }
  if (a.kind === "agent" && b.kind === "agent") {
    return a.agent.name === b.agent.name && a.label === b.label;
  }
  return false;
}

export function FindingForm(props: FindingFormProps) {
  return <FindingFormForCheck key={props.check.id} {...props} />;
}

function FindingFormForCheck({
  check,
  goal,
  decides = false,
  variant = "inline",
  requestContext,
  latest,
  wordingChange,
  defaultDraft = emptyDraft,
  open,
  onOpenChange,
  onSave,
  className,
}: FindingFormProps) {
  const t = useTranslations();
  const formats = useFormats();
  const [editor, setEditor] = useState<Editor>({
    revision: check.revision,
    open,
    draft: defaultDraft,
    phase: "edit",
    savedReadings: [],
  });
  const saveRequest = useRef<AbortController | null>(null);
  const trigger = useRef<HTMLElement | null>(null);
  const checkButton = useRef<HTMLButtonElement | null>(null);
  const firstChoice = useRef<HTMLButtonElement | null>(null);
  const valueInput = useRef<HTMLInputElement | null>(null);
  const saveButton = useRef<HTMLButtonElement | null>(null);
  const lastRevision = useRef(check.revision);
  const again = useRef<HTMLButtonElement | null>(null);
  const focusNext = useRef<"choice" | "again" | "trigger" | null>(null);
  const id = useId();
  const resultLabelId = `${id}-result`;
  const evidenceId = `${id}-evidence`;
  const valueId = `${id}-value`;
  const missingResultId = `${id}-missing-result`;
  const missingEvidenceId = `${id}-missing-evidence`;
  const deciderNoteId = `${id}-decider-note`;
  const errorId = `${id}-error`;
  const revisionChanged = editor.revision !== check.revision;
  const inline = variant === "inline";
  const target =
    check.kind?.type === "target" ? check.kind.readings : undefined;
  const judgment = check.kind?.type === "judgment" ? check.kind : undefined;
  const evidenceOnly = judgment !== undefined && !decides;
  const firstField = () => valueInput.current ?? firstChoice.current;

  if (revisionChanged || editor.open !== open) {
    const revised = editor.revised || revisionChanged;
    const closingInline = !open && inline;
    const closingPhone = !open && variant === "phone";
    const openingPhone = open && !editor.open && variant === "phone";
    const resetEditor =
      revisionChanged ||
      closingInline ||
      closingPhone ||
      (!open && editor.phase === "saving");

    let draft = editor.draft;
    if (closingPhone) {
      draft = emptyDraft;
    } else if (revisionChanged || closingInline) {
      draft = {
        evidence: revised || wordingChange ? draft.evidence : "",
      };
    }

    setEditor({
      ...editor,
      revision: check.revision,
      revised,
      open,
      draft,
      phase: resetEditor ? "edit" : editor.phase,
      failed: resetEditor ? false : editor.failed,
      triedWithoutValue: resetEditor ? false : editor.triedWithoutValue,
      savedFinding:
        revisionChanged || openingPhone ? undefined : editor.savedFinding,
      savedReadings: revisionChanged ? [] : editor.savedReadings,
    });
  }

  // A response belongs to the open editor and wording that submitted it.
  useLayoutEffect(() => {
    if (!open) return;
    return () => {
      saveRequest.current?.abort();
      saveRequest.current = null;
    };
  }, [check.revision, open]);

  useLayoutEffect(() => {
    const changed = lastRevision.current !== check.revision;
    lastRevision.current = check.revision;
    if (
      changed &&
      open &&
      (document.activeElement === saveButton.current ||
        document.activeElement === again.current)
    ) {
      focusNext.current = "choice";
    }
    const target = focusNext.current;
    const field = firstField();
    if (target === "choice" && open && field) {
      field.focus();
    } else if (target === "again" && open && again.current) {
      again.current.focus();
    } else if (target === "trigger" && !open) {
      returnFocus()?.focus();
    } else {
      return;
    }
    focusNext.current = null;
  });

  const {
    draft,
    phase,
    failed,
    triedWithoutValue,
    savedFinding: currentFinding,
  } = editor;
  const typedReading = target ? readValue(draft.value, target.unit) : {};
  const valueEmpty = !draft.value?.trim();
  const reading = typedReading.value;
  const result: FindingFormResult | undefined = target
    ? reading === undefined
      ? undefined
      : meetsTarget(reading, target.direction, target.target)
        ? "pass"
        : "fail"
    : draft.result;
  const evidence = draft.evidence.trim();
  const missingResult = !result;
  const missingResultReason = !target
    ? t("ui.goals.findingForm.missingResult")
    : typedReading.otherUnit
      ? t.rich("ui.goals.findingForm.otherUnit", {
          checkKey: check.checkKey,
          unit: target.unit,
          otherUnit: typedReading.otherUnit,
          v: (chunks) => <bdi>{chunks}</bdi>,
        })
      : valueEmpty && !triedWithoutValue
        ? t("ui.goals.findingForm.addValue", { unit: target.unit })
        : t.rich("ui.goals.findingForm.needsValue", {
            checkKey: check.checkKey,
            unit: target.unit,
            v: (chunks) => <bdi>{chunks}</bdi>,
          });
  const missingEvidence = !evidence;
  const editing = phase === "edit";
  const rowFinding =
    currentFinding && unchangedSince(currentFinding)
      ? currentFinding
      : undefined;
  const localReadings = editor.savedReadings.filter(unchangedSince);

  function unchangedSince({ originalCheck }: SavedFinding) {
    return (
      check.state === originalCheck.state &&
      check.metadata === originalCheck.metadata &&
      check.status === originalCheck.status &&
      sameFinding(check.finding, originalCheck.finding)
    );
  }

  function changeDraft(next: FindingFormDraft) {
    setEditor({ ...editor, draft: next, failed: false });
  }

  function returnFocus() {
    return trigger.current?.isConnected ? trigger.current : checkButton.current;
  }

  function cancel() {
    if (inline) focusNext.current = "trigger";
    onOpenChange(false);
  }

  const checkThis: NonNullable<CheckRowProps["onCheck"]> = (event) => {
    trigger.current = event.currentTarget;
    if (inline) focusNext.current = "choice";
    onOpenChange(true);
  };

  async function save(focusReceipt: boolean) {
    if (!open || !editing || !result || !evidence || saveRequest.current)
      return;
    const request = new AbortController();
    saveRequest.current = request;
    const submission: FindingFormSubmission = {
      checkId: check.id,
      checkKey: check.checkKey,
      revision: check.revision,
      result,
      evidence,
      ...(target && reading !== undefined
        ? { reading: { value: reading, unit: target.unit } }
        : {}),
    };
    setEditor({ ...editor, phase: "saving", failed: false });
    try {
      const receipt = await onSave(submission, { signal: request.signal });
      if (request.signal.aborted) return;
      if (focusReceipt && document.activeElement === saveButton.current) {
        focusNext.current = "again";
      }
      const savedFinding = {
        submission,
        receipt,
        savedAt: receipt.at ?? new Date().toISOString(),
        originalCheck: check,
      };
      setEditor({
        ...editor,
        phase: "saved",
        savedFinding,
        savedReadings: submission.reading
          ? [...editor.savedReadings, savedFinding]
          : editor.savedReadings,
      });
    } catch {
      if (!request.signal.aborted) setEditor({ ...editor, failed: true });
    } finally {
      if (saveRequest.current === request) saveRequest.current = null;
    }
  }

  const saveDescription =
    [
      editing && missingResult ? missingResultId : undefined,
      editing && missingEvidence ? missingEvidenceId : undefined,
      failed ? errorId : undefined,
    ]
      .filter(Boolean)
      .join(" ") || undefined;
  const title = t.rich("ui.goals.findingForm.dialogTitle", {
    checkKey: check.checkKey,
    goal,
    v: (chunks) => <bdi>{chunks}</bdi>,
  });
  const receiptText = currentFinding ? findingWords(currentFinding) : "";
  const receiptNode = currentFinding ? findingNode(currentFinding) : null;

  function findingNode({ submission, receipt }: SavedFinding) {
    const { reviewer, date } = receipt;
    const bdi = (chunks: ReactNode) => <bdi>{chunks}</bdi>;
    if (target && submission.reading) {
      return t.rich("ui.goals.findingForm.readingSavedRich", {
        value: formats.number(submission.reading.value, {
          maximumSignificantDigits: 15,
        }),
        unit: target.unit,
        direction: target.direction,
        target: formats.number(target.target, {
          maximumSignificantDigits: 15,
        }),
        reviewer,
        date,
        v: bdi,
      });
    }
    if (evidenceOnly)
      return t.rich("ui.goals.findingForm.evidenceOnlySavedRich", {
        reviewer,
        result: submission.result,
        v: bdi,
      });
    if (judgment)
      return t.rich("ui.goals.findingForm.judgmentSavedRich", {
        reviewer,
        result: submission.result,
        date,
        v: bdi,
      });
    return t.rich("ui.goals.findingForm.checkedSavedRich", {
      reviewer,
      date,
      v: bdi,
    });
  }

  function findingWords({ submission, receipt }: SavedFinding) {
    const { reviewer, date } = receipt;
    if (target && submission.reading) {
      return t("ui.goals.findingForm.readingSaved", {
        value: formats.number(submission.reading.value, {
          maximumSignificantDigits: 15,
        }),
        unit: target.unit,
        direction: target.direction,
        target: formats.number(target.target, {
          maximumSignificantDigits: 15,
        }),
        reviewer,
        date,
      });
    }
    if (evidenceOnly)
      return t("ui.goals.findingForm.evidenceOnlySaved", {
        reviewer,
        result: submission.result,
      });
    if (judgment)
      return t("ui.goals.findingForm.judgmentSaved", {
        reviewer,
        result: submission.result,
        date,
      });
    return t("ui.goals.findingForm.checkedSaved", { reviewer, date });
  }

  function rowKind(): CheckRowProps["kind"] {
    if (!target || localReadings.length === 0) return check.kind;
    const saved: TargetReading[] = localReadings.flatMap(
      ({ submission, receipt, savedAt }) =>
        submission.reading
          ? [
              {
                at: savedAt,
                value: submission.reading.value,
                unit: target.unit,
                source: receipt.reviewer,
                independent: true,
                setsState: false,
                version: target.version,
              },
            ]
          : [],
    );
    const latest = saved.length - 1;
    return {
      type: "target",
      readings: {
        ...target,
        readings: [
          ...target.readings.map((each) => ({ ...each, setsState: false })),
          ...saved.map((each, index) => ({
            ...each,
            setsState: index === latest,
          })),
        ],
        lines: [
          ...saved.map((each) => datedReadingWords(each)).reverse(),
          ...target.lines,
        ],
      },
    };
  }

  function rowStatus(saved: SavedFinding) {
    if (evidenceOnly) return check.status;
    if (target || judgment) return findingWords(saved);
    return saved.submission.result === "pass"
      ? t("ui.goals.findingForm.rowPassed", {
          reviewer: saved.receipt.reviewer,
        })
      : t("ui.goals.findingForm.rowFailed", {
          reviewer: saved.receipt.reviewer,
        });
  }
  const cancelAction = editing && (
    <Button variant="ghost" type="button" onClick={cancel}>
      {t("ui.goals.findingForm.cancel")}
    </Button>
  );
  const saveAction = (
    <Button
      ref={saveButton}
      variant="primary"
      type="submit"
      disabled={!editing || missingEvidence || (!target && missingResult)}
      focusableWhenDisabled={!editing}
      aria-busy={phase === "saving" || undefined}
      aria-describedby={saveDescription}
    >
      {phase === "saving" ? (
        <span className={styles.saving}>
          <Spinner />
          {t("ui.goals.findingForm.saving")}
        </span>
      ) : (
        t("ui.goals.findingForm.saveCheck")
      )}
    </Button>
  );
  const reasons = editing && (missingResult || missingEvidence) && (
    <p className={styles.reasons}>
      {missingResult && <span id={missingResultId}>{missingResultReason}</span>}
      {missingEvidence && (
        <span id={missingEvidenceId}>
          {t("ui.goals.findingForm.missingEvidence")}
        </span>
      )}
    </p>
  );
  const content = (
    <form
      className={styles.form}
      data-variant={variant}
      noValidate
      onSubmit={(event) => {
        event.preventDefault();
        if (target && reading === undefined) {
          if (editing && evidence) {
            setEditor({ ...editor, triedWithoutValue: true });
            valueInput.current?.focus();
          }
          return;
        }
        void save(document.activeElement === saveButton.current);
      }}
    >
      <VisuallyHidden role="status">
        {phase === "saving"
          ? t("ui.goals.findingForm.saving")
          : phase === "saved"
            ? receiptText
            : editing && triedWithoutValue && reading === undefined
              ? missingResultReason
              : wordingChange
                ? t("ui.goals.findingForm.wordingChangedAnnouncement", {
                    checkKey: check.checkKey,
                  })
                : null}
      </VisuallyHidden>
      <div className={styles.context}>
        <p className={styles.proof}>
          {t.rich("ui.goals.findingForm.proof", {
            proof: check.proof,
            strong: (chunks) => <strong>{chunks}</strong>,
            v: (chunks) => <bdi>{chunks}</bdi>,
          })}
        </p>
        {latest && (
          <p className={styles.well}>
            {latest.label}
            {latest.evidence && (
              <>
                {" · "}
                {latest.evidence.href ? (
                  <Link
                    className={styles.evidenceLink}
                    href={latest.evidence.href}
                  >
                    {latest.evidence.label}
                    <Icon icon={ChevronRight} />
                  </Link>
                ) : (
                  <span className={styles.evidenceLink}>
                    {latest.evidence.label}
                    <Icon icon={ChevronRight} />
                  </span>
                )}
              </>
            )}
          </p>
        )}
      </div>
      {wordingChange && editing && (
        <div className={styles.changed}>
          <span>
            {t.rich("ui.goals.findingForm.wordingChanged", {
              checkKey: check.checkKey,
              strong: (chunks) => <strong>{chunks}</strong>,
              v: (chunks) => <bdi>{chunks}</bdi>,
            })}
          </span>
          <span>
            {t.rich("ui.goals.findingForm.wordingDiff", {
              previous: wordingChange.previous,
              current: check.wording,
              s: (chunks) => <s>{chunks}</s>,
              strong: (chunks) => <strong>{chunks}</strong>,
              v: (chunks) => <bdi>{chunks}</bdi>,
            })}
          </span>
          <p>
            {t.rich("ui.goals.findingForm.wordingMeta", {
              author: wordingChange.author,
              against: wordingChange.against,
              rationale: wordingChange.rationale,
              v: (chunks) => <bdi>{chunks}</bdi>,
            })}
          </p>
        </div>
      )}
      {target ? (
        <div className={styles.field}>
          <label className={styles.label} htmlFor={valueId}>
            {t("ui.goals.findingForm.whatDidYouFind")}
          </label>
          <span className={styles.reading}>
            <Input
              ref={valueInput}
              id={valueId}
              className={styles.value}
              name="value"
              type="text"
              inputMode="decimal"
              autoComplete="off"
              spellCheck={false}
              value={draft.value ?? ""}
              disabled={!editing}
              required
              aria-describedby={
                editing && missingResult ? missingResultId : undefined
              }
              onValueChange={(value) => {
                changeDraft({ ...draft, value });
              }}
            />
            <span className={styles.unit}>{target.unit}</span>
          </span>
        </div>
      ) : (
        <fieldset className={styles.question}>
          <legend className={styles.label} id={resultLabelId}>
            {t("ui.goals.findingForm.whatDidYouFind")}
          </legend>
          {evidenceOnly && (
            <p className={styles.note} id={deciderNoteId}>
              {t.rich("ui.goals.findingForm.deciderOnlyNote", {
                decider: judgment.decider,
                v: (chunks) => <bdi>{chunks}</bdi>,
              })}
            </p>
          )}
          <RadioGroup
            aria-labelledby={resultLabelId}
            aria-describedby={
              [
                evidenceOnly ? deciderNoteId : undefined,
                editing && missingResult ? missingResultId : undefined,
              ]
                .filter(Boolean)
                .join(" ") || undefined
            }
            value={result ?? ""}
            name={`${id}-finding`}
            required
            disabled={!editing}
            onValueChange={(value) => {
              if (value === "pass" || value === "fail")
                changeDraft({ ...draft, result: value });
            }}
          >
            <Radio ref={firstChoice} value="pass" data-variant="pass">
              <CheckPip state="passed" size="md" aria-hidden="true" />
              {t("ui.goals.findingForm.itPasses")}
            </Radio>
            <Radio value="fail" data-variant="fail">
              <CheckPip state="failed" size="md" aria-hidden="true" />
              {t("ui.goals.findingForm.itFails")}
            </Radio>
          </RadioGroup>
        </fieldset>
      )}
      <div className={styles.field}>
        <label className={styles.label} htmlFor={evidenceId}>
          {t("ui.goals.findingForm.linkOrNote")}
        </label>
        <Textarea
          id={evidenceId}
          name="evidence"
          rows={2}
          dir="auto"
          value={draft.evidence}
          placeholder={t("ui.goals.findingForm.evidencePlaceholder")}
          disabled={!editing}
          required
          aria-describedby={
            editing && missingEvidence ? missingEvidenceId : undefined
          }
          onValueChange={(value) => {
            changeDraft({ ...draft, evidence: value });
          }}
        />
      </div>
      {phase !== "saved" && (
        <div className={styles.actions}>
          {variant === "dialog" ? (
            <>
              {reasons}
              <div className={styles.dialogButtons}>
                {cancelAction}
                {saveAction}
              </div>
            </>
          ) : (
            <>
              {saveAction}
              {cancelAction}
              {reasons}
            </>
          )}
        </div>
      )}
      {failed && (
        <p className={styles.error} id={errorId} role="alert">
          {t("ui.goals.findingForm.saveError")}
        </p>
      )}
      <div
        className={styles.receipt}
        hidden={phase !== "saved" || !currentFinding}
      >
        {currentFinding && !evidenceOnly && (
          <CheckPip
            state={
              currentFinding.submission.result === "pass" ? "passed" : "failed"
            }
            size="md"
            aria-hidden="true"
          />
        )}
        <span>{receiptNode}</span>
        <Button
          className={styles.again}
          ref={again}
          variant="ghost"
          type="button"
          onClick={() => {
            focusNext.current = "choice";
            setEditor({
              ...editor,
              phase: "edit",
              draft: emptyDraft,
              triedWithoutValue: false,
              savedFinding: undefined,
            });
          }}
        >
          {t("ui.goals.findingForm.checkAgain")}
        </Button>
      </div>
    </form>
  );

  return (
    <>
      <CheckRow
        className={cx(styles.row, className)}
        checkKey={check.checkKey}
        wording={check.wording}
        kind={rowKind()}
        state={
          rowFinding && !evidenceOnly
            ? rowFinding.submission.result === "pass"
              ? "passed"
              : "failed"
            : check.state
        }
        status={rowFinding ? rowStatus(rowFinding) : check.status}
        beside={
          rowFinding
            ? evidenceOnly
              ? [...(check.beside ?? []), findingWords(rowFinding)]
              : judgment
                ? check.beside
                : []
            : check.beside
        }
        metadata={
          rowFinding && !evidenceOnly
            ? t("ui.goals.findingForm.rowMetadata", {
                reviewer: rowFinding.receipt.reviewerName,
                date: rowFinding.receipt.date,
              })
            : check.metadata
        }
        proof={check.proof}
        finding={
          rowFinding && !evidenceOnly
            ? {
                kind: "note",
                text: rowFinding.submission.evidence,
                evidence: rowFinding.receipt.evidenceLink,
              }
            : check.finding
        }
        data-checked={phase === "saved" && rowFinding ? "" : undefined}
        onCheck={inline && open ? undefined : checkThis}
        checkButtonRef={checkButton}
        findingForm={inline && open ? content : undefined}
      />
      {variant === "dialog" && (
        <Dialog
          open={open}
          onOpenChange={(next) => {
            if (!next) cancel();
          }}
          presentation="dialog"
        >
          <DialogBackdrop />
          <DialogContent
            className={styles.dialog}
            initialFocus={firstField}
            finalFocus={returnFocus}
          >
            {requestContext && (
              <div className={styles.request}>
                <DialogDescription>{requestContext}</DialogDescription>
              </div>
            )}
            <DialogClose />
            <header className={styles.heading}>
              <DialogTitle>{title}</DialogTitle>
              <p>{check.wording}</p>
            </header>
            {content}
          </DialogContent>
        </Dialog>
      )}
      {variant === "phone" && (
        <PhoneSheet
          open={open}
          onOpenChange={(next) => {
            if (!next) cancel();
          }}
        >
          <PhoneSheetContent
            title={title}
            context={
              <span className={styles.sheetWording}>{check.wording}</span>
            }
            initialFocus={firstField}
            finalFocus={returnFocus}
          >
            {content}
          </PhoneSheetContent>
        </PhoneSheet>
      )}
    </>
  );
}
