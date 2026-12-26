"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { Field, FieldError, FieldLabel } from "@lorebay/ui/field";
import { Icon } from "@lorebay/ui/icon";
import { Input } from "@lorebay/ui/input";
import { OutcomeLine } from "@lorebay/ui/outcome-line";
import { PhoneSheet, PhoneSheetContent } from "@lorebay/ui/phone-sheet";
import { Popover, PopoverContent, PopoverTitle } from "@lorebay/ui/popover";
import { RadioGroup, RadioOption } from "@lorebay/ui/radio-group";
import { ReasonField, type ReasonFieldValue } from "@lorebay/ui/reason-field";
import {
  Check,
  ChevronRight,
  ChevronDown,
  EyeOff,
  Pencil,
  X,
} from "lucide-react";
import {
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
  type SyntheticEvent,
} from "react";
import {
  changeTags,
  declineResult,
} from "../../requests/waiting-on-you/decision-reason";
import type { DecisionDetails } from "../../requests/request";
import type { ResultVerdict } from "../../requests/waiting-on-you/result-verdict";
import { Pips } from "./frame";
import { acceptWords } from "./model";
import { TestedContent } from "./tested-popover";
import { isOtherTaskKey } from "./task-verdict-reason";
import { checkedWords, type TaskView } from "./use-task";
import css from "./review-sheet.module.css";

export interface ReviewChecks {
  pips?: ReactNode;
  words: string;
  content?: ReactNode;
}

export interface ReviewStale {
  message: string;
  latestLabel: string;
  onLatest: () => void;
}

export interface ReviewSheetBodyProps {
  version: number;
  agent: string;
  hearsNextChat?: boolean;
  chosen?: ResultVerdict | null;
  mayAccept: boolean;
  mayRequestChanges?: boolean;
  authority?: string;
  hiddenText?: number;
  currentTaskKey?: string;
  checks?: ReviewChecks;
  stale?: ReviewStale;
  pending?: boolean;
  error?: string;
  phone?: boolean;
  onSubmit: (
    verdict: ResultVerdict,
    reason?: string,
    pointer?: boolean,
    details?: DecisionDetails,
  ) => void;
  onCancel: () => void;
}

const blankReason: ReasonFieldValue = { selectedId: null, text: "" };

function verdictValue(value: unknown): ResultVerdict | null {
  return value === "accepted" || value === "changes" || value === "declined"
    ? value
    : null;
}

export function ReviewSheetBody({
  version,
  agent,
  hearsNextChat,
  chosen = null,
  mayAccept,
  mayRequestChanges = true,
  authority,
  hiddenText = 0,
  currentTaskKey,
  checks,
  stale,
  pending = false,
  error,
  phone = false,
  onSubmit,
  onCancel,
}: ReviewSheetBodyProps) {
  const t = useTranslations();
  const [pickedState, setPicked] = useState<ResultVerdict | null>(chosen);
  const picked =
    (pickedState === "accepted" && !mayAccept) ||
    (pickedState === "changes" && !mayRequestChanges)
      ? null
      : pickedState;
  const [changeValue, setChangeValue] = useState<ReasonFieldValue>(blankReason);
  const [declineValue, setDeclineValue] =
    useState<ReasonFieldValue>(blankReason);
  const [duplicateKey, setDuplicateKey] = useState("");
  const [testedOpen, setTestedOpen] = useState(false);
  const duplicateId = useId();
  const formId = useId();
  const latestAction = useRef<HTMLButtonElement>(null);
  const staleShown = Boolean(stale);
  // The stale notice replaces the form, so focus moves to its way back when the focused field went with it.
  useLayoutEffect(() => {
    if (staleShown && document.activeElement === document.body)
      latestAction.current?.focus();
  }, [staleShown]);

  const changeWords = changeValue.text.trim();
  const duplicate = declineValue.selectedId === "duplicate";
  const duplicateTrimmed = duplicateKey.trim();
  const duplicateIsOther = isOtherTaskKey(duplicateTrimmed, currentTaskKey);
  const duplicateInvalid =
    duplicate && Boolean(duplicateTrimmed) && !duplicateIsOther;
  const declineTag = declineResult(t).find(
    ({ id }) => id === declineValue.selectedId,
  );
  const canDecline =
    picked === "declined" &&
    Boolean(declineTag) &&
    (!duplicate || (Boolean(duplicateTrimmed) && duplicateIsOther));
  const canSubmit =
    !pending &&
    !stale &&
    ((picked === "accepted" && mayAccept) ||
      (picked === "changes" && mayRequestChanges && Boolean(changeWords)) ||
      canDecline);
  const submitLabel =
    picked === "accepted"
      ? acceptWords(t, version, true)
      : picked === "changes"
        ? "Send changes"
        : picked === "declined"
          ? "Decline"
          : undefined;

  function submit(event: SyntheticEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!picked || !canSubmit) return;
    const pointer =
      event.nativeEvent instanceof MouseEvent && event.nativeEvent.detail > 0;
    if (picked === "accepted") {
      onSubmit("accepted", undefined, pointer, undefined);
      return;
    }
    if (picked === "changes") {
      const tag = changeTags(t).find(({ id }) => id === changeValue.selectedId);
      const reason = [tag?.label, changeWords].filter(Boolean).join(" · ");
      onSubmit("changes", reason, pointer, {
        reasonChoice: changeValue.selectedId,
        reasonText: changeWords,
      });
      return;
    }
    const key = duplicateTrimmed.toUpperCase();
    const reason = duplicate ? `Duplicate of ${key}` : declineTag?.label;
    const details: DecisionDetails = {
      reasonChoice: declineValue.selectedId,
      ...(duplicate ? { reasonText: key } : {}),
    };
    onSubmit("declined", reason, pointer, details);
  }

  if (stale) {
    return (
      <div className={css.body} data-phone={phone || undefined}>
        <OutcomeLine outcome={{ kind: "refused", message: stale.message }} />
        <div className={css.staleActions}>
          <Button
            ref={latestAction}
            variant="primary"
            size={phone ? "touch" : "lg"}
            onClick={stale.onLatest}
          >
            {stale.latestLabel}
          </Button>
          {!phone && (
            <Button variant="secondary" size="lg" onClick={onCancel}>
              Cancel
            </Button>
          )}
        </div>
      </div>
    );
  }

  const checksLine = checks && (
    <div className={css.checks}>
      <button
        type="button"
        className={css.checksButton}
        aria-expanded={checks.content ? testedOpen : undefined}
        disabled={!checks.content}
        onClick={() => {
          if (checks.content) setTestedOpen((open) => !open);
        }}
      >
        <span className={css.checksLine}>
          <span>Tested</span>
          {checks.pips && <span className={css.pips}>{checks.pips}</span>}
          {checks.pips && <span aria-hidden="true">·</span>}
          <span>{checks.words}</span>
        </span>
        {checks.content && (
          <Icon
            icon={testedOpen ? ChevronDown : ChevronRight}
            className={css.chevron}
          />
        )}
      </button>
      {checks.content && testedOpen && (
        <div className={css.tested}>{checks.content}</div>
      )}
    </div>
  );

  const footer =
    !phone || picked ? (
      <div className={css.footer} data-phone={phone || undefined}>
        {!phone && (
          <Button
            type="button"
            variant="secondary"
            size="lg"
            disabled={pending}
            onClick={onCancel}
          >
            Cancel
          </Button>
        )}
        {picked && submitLabel && (
          <Button
            type="submit"
            form={formId}
            variant={picked === "declined" ? "danger" : "primary"}
            size={phone ? "touch" : "lg"}
            loading={pending}
            disabled={!canSubmit}
            className={css.submit}
          >
            {submitLabel}
          </Button>
        )}
      </div>
    ) : null;

  return (
    <div className={css.panel} data-phone={phone || undefined}>
      <div className={css.scroll}>
        {checksLine}
        {!mayAccept && (
          <p className={css.authority}>
            {authority || "An owner or admin of this space may accept it."}
          </p>
        )}
        {/* Tested holds check forms of its own, so the verdict form wraps only the choices; the submit joins it by id. */}
        <form id={formId} className={css.choices} onSubmit={submit}>
          <RadioGroup
            name="verdict"
            aria-label="Verdict"
            variant="cards"
            size={phone ? "phone" : "default"}
            layout="inline"
            value={picked}
            onValueChange={(value) => {
              setPicked(verdictValue(value));
            }}
          >
            {mayAccept && (
              <RadioOption
                value="accepted"
                icon={Check}
                disabled={pending}
                label={acceptWords(t, version, true)}
                description={
                  <>
                    Closes this review and tells {agent}.
                    {hiddenText > 0 && (
                      <span className={css.hiddenText}>
                        <Icon icon={EyeOff} />
                        {hiddenText === 1
                          ? "1 file has hidden text"
                          : `${String(hiddenText)} files have hidden text`}
                      </span>
                    )}
                  </>
                }
              />
            )}
            {mayRequestChanges && (
              <RadioOption
                value="changes"
                icon={Pencil}
                disabled={pending}
                label="Request changes"
                description={t(
                  hearsNextChat
                    ? "web.tasks.reviewSheet.hearsNextChat"
                    : "web.tasks.reviewSheet.hearsNextCall",
                  { agent },
                )}
                detail={
                  picked === "changes" ? (
                    <ReasonField
                      label="What should change?"
                      variant="required"
                      size={phone ? "phone" : "default"}
                      options={changeTags(t)}
                      placeholder="Say it in your own words"
                      maxLength={2_000}
                      disabled={pending}
                      value={changeValue}
                      onValueChange={setChangeValue}
                    />
                  ) : undefined
                }
              />
            )}
            <RadioOption
              value="declined"
              icon={X}
              disabled={pending}
              label="Decline"
              description="Closes this review with a reason."
              detail={
                picked === "declined" ? (
                  <div className={css.reasonFields}>
                    <ReasonField
                      label="Why decline?"
                      variant="required"
                      size={phone ? "phone" : "default"}
                      options={declineResult(t)}
                      written={false}
                      disabled={pending}
                      value={declineValue}
                      onValueChange={setDeclineValue}
                    />
                    {duplicate && (
                      <Field
                        className={css.duplicateField}
                        invalid={duplicateInvalid}
                      >
                        <FieldLabel htmlFor={duplicateId}>
                          Duplicate task key
                        </FieldLabel>
                        <Input
                          id={duplicateId}
                          required
                          disabled={pending}
                          placeholder="T-41"
                          value={duplicateKey}
                          onChange={(event) => {
                            setDuplicateKey(event.target.value);
                          }}
                        />
                        {duplicateInvalid && (
                          <FieldError>
                            Enter another task’s key, such as T-41.
                          </FieldError>
                        )}
                      </Field>
                    )}
                  </div>
                ) : undefined
              }
            />
          </RadioGroup>
          {error && (
            <div className={css.error}>
              <OutcomeLine outcome={{ kind: "refused", message: error }} />
            </div>
          )}
        </form>
      </div>
      {footer}
    </div>
  );
}

function hiddenTextCount(view: TaskView) {
  const ids = new Set(
    view.files.filter(({ hiddenRun }) => hiddenRun).map(({ id }) => id),
  );
  for (const { id, hidden } of view.result?.task.result.deliverables ?? [])
    if (hidden.length) ids.add(id);
  return ids.size;
}

const decidedWords = {
  accepted: "accepted",
  changes: "returned",
  declined: "declined",
} as const;

function versionMessage(latest: number | undefined, from: number) {
  return `Nothing was recorded. ${
    latest === undefined
      ? "A newer result version is available."
      : `The result is at version ${String(latest)}.`
  } The answer was for version ${String(from)}.`;
}

function staleMessage(view: TaskView) {
  if (view.verdictConflict?.kind === "version_changed")
    return view.verdictConflict.message;
  return versionMessage(
    view.latestVersion,
    view.verdictConflict?.fromVersion ?? view.staleFromVersion ?? view.version,
  );
}

function changedMessage(view: TaskView) {
  const bound = view.reviewVersion;
  const latest = view.latestVersion ?? view.version;
  if (latest !== bound) return versionMessage(latest, bound);
  const decided = view.currentVerdict
    ? decidedWords[view.currentVerdict]
    : "decided";
  return `Nothing was recorded. Version ${String(bound)} was ${decided} while this review was open.`;
}

function reviewStale(view: TaskView): ReviewStale | undefined {
  if (view.stale)
    return {
      message: staleMessage(view),
      latestLabel:
        view.latestVersion === undefined
          ? "Review latest version"
          : `Review version ${String(view.latestVersion)}`,
      onLatest: view.latest,
    };
  if (!view.reviewChanged) return undefined;
  const next = view.latestVersion ?? view.version;
  return {
    message: changedMessage(view),
    latestLabel: `Review version ${String(next)}`,
    onLatest: view.reviewLatest,
  };
}

export function ReviewSheet({ view }: { view: TaskView }) {
  const open = view.reviewOpen;
  const version = view.reviewVersion;
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  useLayoutEffect(() => {
    if (!open || view.phone) return;
    const frame = requestAnimationFrame(() => {
      setAnchor(
        document.querySelector<HTMLElement>("[data-review-open]") ??
          document.querySelector<HTMLElement>("[data-task-menu]") ??
          document.querySelector<HTMLElement>("[data-task-status]"),
      );
    });
    return () => {
      cancelAnimationFrame(frame);
    };
  }, [open, view.phone, version, view.verdictDialog, view.reviewChanged]);
  if (!open) return null;
  const checks = {
    pips: view.tested.length > 0 ? <Pips items={view.tested} /> : undefined,
    words: view.tested.length
      ? (view.verifiedCount ?? checkedWords(view.tested))
      : "None stated",
    content: (
      <TestedContent
        view={view}
        onOpenEvidence={(file) => {
          view.closeVerdictDialog();
          view.openResultFile(file);
        }}
      />
    ),
  };
  const stale = reviewStale(view);
  const body = (
    <ReviewSheetBody
      key={`${String(version)}:${String(view.reviewRevision ?? "")}:${view.verdictDialog ?? ""}:${String(view.reviewKey)}`}
      version={version}
      agent={view.scene.agent}
      hearsNextChat={view.hearsNextChat}
      chosen={view.verdictDialog}
      mayAccept={view.canAccept}
      mayRequestChanges={view.canRequestChanges}
      authority={view.acceptanceAuthority}
      hiddenText={hiddenTextCount(view)}
      currentTaskKey={view.scene.key}
      checks={checks}
      stale={stale}
      pending={view.pendingVerdict}
      error={view.decisionError}
      phone={view.phone}
      onSubmit={view.decide}
      onCancel={view.closeVerdictDialog}
    />
  );
  if (view.phone)
    return (
      <PhoneSheet
        open
        onOpenChange={(next) => {
          if (!next) view.closeVerdictDialog();
        }}
      >
        <PhoneSheetContent
          className={css.sheet}
          variant="question"
          size="tall"
          context={`${view.scene.key} · ${view.scene.title}`}
          title={`Review version ${String(version)}`}
        >
          <div className={css.sheetBody}>{body}</div>
        </PhoneSheetContent>
      </PhoneSheet>
    );
  return (
    <Popover
      open={anchor !== null}
      onOpenChange={(next) => {
        if (!next) view.closeVerdictDialog();
      }}
      presentation="popover"
    >
      <PopoverContent
        anchor={anchor ?? undefined}
        align="end"
        sideOffset={6}
        className={css.popover}
      >
        <PopoverTitle className={css.title}>
          Review version {String(version)}
        </PopoverTitle>
        {body}
      </PopoverContent>
    </Popover>
  );
}
