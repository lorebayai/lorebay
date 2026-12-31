"use client";

import type { Translate } from "@lorebay/ui/messages";
import { useTranslations } from "#translator";
import { useFormats } from "@lorebay/ui/format";
import { Button } from "@lorebay/ui/button";
import {
  Dialog,
  DialogBackdrop,
  DialogContent,
  DialogTitle,
} from "@lorebay/ui/dialog";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "@lorebay/ui/disclosure";
import {
  isTextRead,
  ReadFirstButton,
  showRest,
  useReadFirstVersion,
} from "@lorebay/ui/read-first";
import { Field, FieldError, FieldLabel } from "@lorebay/ui/field";
import { Icon } from "@lorebay/ui/icon";
import { Input, useScalarLimit } from "@lorebay/ui/input";
import { Notice } from "@lorebay/ui/notice";
import { OutcomeLine, type WriteOutcome } from "@lorebay/ui/outcome-line";
import { PhoneSheet, PhoneSheetContent } from "@lorebay/ui/phone-sheet";
import { Popover, PopoverContent, PopoverTitle } from "@lorebay/ui/popover";
import { RadioGroup, RadioOption } from "@lorebay/ui/radio-group";
import { ReasonField, type ReasonFieldValue } from "@lorebay/ui/reason-field";
import { Textarea } from "@lorebay/ui/textarea";
import { UnsentWords } from "@lorebay/ui/unsent-words";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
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
import { useKeptDraft } from "../../../../shell/kept-draft";
import {
  hasUnavailableHiddenRuns,
  hiddenTextFilesCount,
  revealUnreadPart,
  unreadResultPart,
} from "./result-read";
import {
  changeTags,
  declineResult,
} from "../../requests/waiting-on-you/decision-reason";
import type { DecisionDetails } from "../../requests/request";
import type { ResultVerdict } from "../../requests/waiting-on-you/result-verdict";
import { Pips } from "./frame";
import { acceptWords } from "./model";
import { CheckDraftList, TestedContent } from "./tested-popover";
import { isOtherTaskKey } from "./task-verdict-reason";
import { checkedWords, type ReviewDraft, type TaskView } from "./use-task";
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
  agentGone?: boolean;
  hearsNextChat?: boolean;
  draft: ReviewDraft;
  onDraftChange: (draft: ReviewDraft) => void;
  mayAccept: boolean;
  mayRequestChanges?: boolean;
  authority?: string;
  takenBack?: readonly { id: string; words: string }[];
  hiddenText?: number;
  unavailableHidden?: boolean;
  currentTaskKey?: string;
  readKey?: string;
  acceptBlocked?: boolean;
  onShowRest?: () => void;
  /** The result being decided, where the sheet covers it. */
  summary?: ReactNode;
  checks?: ReviewChecks;
  checksOpen?: boolean;
  checkDrafts?: readonly {
    key: string;
    itemTitle: string;
    words: string;
  }[];
  onDiscardCheckDraft?: (key: string) => void;
  stale?: ReviewStale;
  /** Shown in place of the stale notice once the open review's version is accepted elsewhere. */
  accepted?: string;
  isAccepted?: boolean;
  pending?: boolean;
  readOnly?: boolean;
  error?: string;
  decisionStatus?: WriteOutcome;
  phone?: boolean;
  /** Opened straight from "Ask for changes": show only the reason field and a quiet Decline link. */
  focusedChanges?: boolean;
  onSubmit: (
    verdict: ResultVerdict,
    reason?: string,
    pointer?: boolean,
    details?: DecisionDetails,
  ) => void;
  onCancel: () => void;
}

const blankReason: ReasonFieldValue = { selectedId: null, text: "" };

export function blankReviewDraft(
  key: string,
  picked: ResultVerdict | null,
): ReviewDraft {
  return {
    key,
    picked,
    changes: blankReason,
    decline: blankReason,
    duplicateKey: "",
  };
}

function verdictValue(value: unknown): ResultVerdict | null {
  return value === "accepted" || value === "changes" || value === "declined"
    ? value
    : null;
}

export function ReviewSheetBody({
  version,
  agent,
  hearsNextChat,
  agentGone,
  draft,
  onDraftChange,
  mayAccept,
  mayRequestChanges = true,
  authority,
  takenBack,
  hiddenText = 0,
  unavailableHidden = false,
  currentTaskKey,
  readKey,
  acceptBlocked: acceptBlockedProp,
  onShowRest,
  summary,
  checks,
  checksOpen = false,
  checkDrafts,
  onDiscardCheckDraft,
  stale,
  accepted,
  isAccepted = Boolean(accepted),
  pending = false,
  readOnly = false,
  error,
  decisionStatus,
  phone = false,
  focusedChanges = false,
  onSubmit,
  onCancel,
}: ReviewSheetBodyProps) {
  const t = useTranslations();
  const {
    picked: pickedState,
    changes: changeValue,
    decline: declineValue,
    duplicateKey,
  } = draft;
  const [testedOpen, setTestedOpen] = useState(checksOpen);
  const duplicateId = useId();
  const blockedId = useId();
  const changesEffectId = useId();
  const formId = useId();
  const formRef = useRef<HTMLFormElement>(null);
  const latestAction = useRef<HTMLButtonElement>(null);
  const staleShown = Boolean(stale);
  const hasDraft = Boolean(
    changeValue.text.trim() || duplicateKey.trim() || checkDrafts?.length,
  );
  const locked = readOnly || staleShown || Boolean(accepted);
  function changeReviewText(text: string) {
    onDraftChange({ ...draft, changes: { ...changeValue, text } });
  }
  const { composition, limitChange } = useScalarLimit(
    changeValue.text,
    2_000,
    changeReviewText,
  );
  const picked = locked
    ? pickedState
    : (pickedState === "accepted" && !mayAccept) ||
        (pickedState === "changes" && !mayRequestChanges)
      ? null
      : pickedState;
  // The stale or accepted notice replaces the form, so focus moves to its control when the focused field went with it.
  useLayoutEffect(() => {
    if ((staleShown || accepted) && document.activeElement === document.body)
      latestAction.current?.focus();
  }, [staleShown, accepted]);
  useLayoutEffect(() => {
    if (!focusedChanges || picked !== "changes") return;
    const frame = requestAnimationFrame(() => {
      formRef.current?.querySelector<HTMLTextAreaElement>("textarea")?.focus();
    });
    return () => {
      cancelAnimationFrame(frame);
    };
  }, [focusedChanges, picked]);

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
  useReadFirstVersion();
  const acceptBlocked =
    picked === "accepted" &&
    (acceptBlockedProp ?? (readKey !== undefined && !isTextRead(readKey)));
  const canSubmit =
    !pending &&
    !readOnly &&
    !stale &&
    !accepted &&
    ((picked === "accepted" && mayAccept && !acceptBlocked) ||
      (picked === "changes" && mayRequestChanges && Boolean(changeWords)) ||
      canDecline);
  const changesEffect = t(
    agentGone
      ? "web.tasks.reviewSheet.agentGone"
      : hearsNextChat
        ? "web.tasks.reviewSheet.hearsNextChat"
        : "web.tasks.reviewSheet.hearsNextCall",
    { agent },
  );
  const submitLabel =
    picked === "accepted"
      ? acceptWords(t, version, !agentGone)
      : picked === "changes"
        ? t("web.tasks.taskReview.requestChanges")
        : picked === "declined"
          ? t("web.tasks.taskReview.declineAction")
          : undefined;
  const blockedReason = readOnly
    ? t("web.tasks.taskReview.readOnly")
    : pending || stale
      ? undefined
      : picked === "changes" && !changeWords
        ? t("web.tasks.taskReview.writeWhatShouldChange")
        : picked === "declined" && !declineTag
          ? t("web.tasks.taskReview.chooseWhyToDecline")
          : picked === "declined" && duplicate && !duplicateTrimmed
            ? t("web.tasks.taskReview.duplicateKeyInvalid")
            : undefined;

  function submit(event: SyntheticEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!picked) return;
    if (picked === "accepted" && (acceptBlockedProp || !isTextRead(readKey))) {
      if (onShowRest) onShowRest();
      else if (readKey) {
        onCancel();
        requestAnimationFrame(() => showRest(readKey));
      }
      return;
    }
    if (!canSubmit) return;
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
    const reason = duplicate
      ? t("web.tasks.taskReview.duplicateOf", { key })
      : declineTag?.label;
    const details: DecisionDetails = {
      reasonChoice: declineValue.selectedId,
      ...(duplicate ? { reasonText: key } : {}),
    };
    onSubmit("declined", reason, pointer, details);
  }

  if (accepted && !hasDraft) {
    return (
      <div className={css.body} data-phone={phone || undefined}>
        <Notice tone="info" role="status">
          {accepted}
        </Notice>
        <div className={css.staleActions}>
          <Button
            ref={latestAction}
            variant="secondary"
            size={phone ? "touch" : "lg"}
            onClick={onCancel}
          >
            {t("web.tasks.taskPage.closeAction")}
          </Button>
        </div>
      </div>
    );
  }

  if (stale && !hasDraft) {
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
              {t("web.tasks.taskPage.cancelAction")}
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
          <span>{t("web.tasks.taskReview.testedLabel")}</span>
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

  const smallPhoneChanges = phone && focusedChanges && picked === "changes";
  const simpleChanges =
    focusedChanges && picked === "changes" && (phone || agentGone);
  const footer =
    smallPhoneChanges || (phone && !picked && !accepted) ? null : (
      <div className={css.footer} data-phone={phone || undefined}>
        <div
          className={css.footerActions}
          data-changes={focusedChanges || undefined}
        >
          {!phone && (
            <Button
              type="button"
              variant="secondary"
              size="lg"
              disabled={pending}
              onClick={onCancel}
            >
              {t("web.tasks.taskPage.cancelAction")}
            </Button>
          )}
          {picked && submitLabel && (
            <ReadFirstButton
              textKey={picked === "accepted" ? readKey : undefined}
              needsRest={picked === "accepted" && acceptBlocked}
              onShowRest={
                picked === "accepted"
                  ? (onShowRest ??
                    (readKey
                      ? () => {
                          onCancel();
                          requestAnimationFrame(() => showRest(readKey));
                        }
                      : undefined))
                  : undefined
              }
              type="submit"
              form={formId}
              variant={picked === "declined" ? "danger" : "primary"}
              size={phone ? "touch" : "lg"}
              loading={pending && !decisionStatus}
              disabled={!canSubmit}
              aria-describedby={blockedReason ? blockedId : undefined}
              className={css.submit}
            >
              {submitLabel}
            </ReadFirstButton>
          )}
          {phone && accepted && (
            <Button
              type="button"
              variant="secondary"
              size="touch"
              onClick={onCancel}
            >
              {t("web.tasks.taskPage.closeAction")}
            </Button>
          )}
        </div>
        {blockedReason && (
          <p id={blockedId} className={css.blockedReason}>
            {blockedReason}
          </p>
        )}
      </div>
    );

  return (
    <div className={css.panel} data-phone={phone || undefined}>
      <div className={css.scroll}>
        {accepted ? (
          <Notice tone="info" role="status">
            {accepted}
          </Notice>
        ) : (
          stale && (
            <OutcomeLine
              outcome={{ kind: "refused", message: stale.message }}
              action={{ label: stale.latestLabel, onClick: stale.onLatest }}
            />
          )
        )}
        {locked && picked !== "changes" && changeValue.text.trim() && (
          <UnsentWords
            title={t("web.tasks.taskReview.whatShouldChange")}
            words={changeValue.text}
            phone={phone}
          />
        )}
        {locked &&
          (picked !== "declined" || !duplicate) &&
          duplicateKey.trim() && (
            <UnsentWords
              title={t("web.tasks.taskReview.duplicateTaskKey")}
              words={duplicateKey}
              phone={phone}
            />
          )}
        {checkDrafts && checkDrafts.length > 0 && onDiscardCheckDraft && (
          <CheckDraftList
            drafts={checkDrafts}
            phone={phone}
            onDismiss={onDiscardCheckDraft}
          />
        )}
        {takenBack?.map(({ id, words }) => (
          <Notice key={id}>{words}</Notice>
        ))}
        {!(focusedChanges && picked === "changes") && summary}
        {!(focusedChanges && picked === "changes") && checksLine}
        {unavailableHidden && (
          <p className={css.authority}>
            {t("web.tasks.taskPage.hiddenTextScanUnavailable")}
          </p>
        )}
        {!(focusedChanges && picked === "changes") &&
          !mayAccept &&
          !isAccepted && (
            <p className={css.authority}>
              {authority || t("web.tasks.taskReview.spaceAcceptanceAuthority")}
            </p>
          )}
        {/* Tested holds check forms of its own, so the verdict form wraps only the choices; the submit joins it by id. */}
        <form
          noValidate
          ref={formRef}
          id={formId}
          className={css.choices}
          onSubmit={submit}
        >
          {simpleChanges ? (
            <div className={css.phoneChangesForm}>
              {agentGone && (
                <p className={css.authority} id={changesEffectId}>
                  {changesEffect}
                </p>
              )}
              <Textarea
                className={css.phoneChangesTextarea}
                dir="auto"
                rows={4}
                {...composition}
                disabled={pending}
                readOnly={locked}
                aria-label={t("web.tasks.taskReview.whatShouldChange")}
                aria-describedby={agentGone ? changesEffectId : undefined}
                placeholder={t("web.tasks.taskReview.inYourOwnWords")}
                value={changeValue.text}
                onChange={(event) => {
                  changeReviewText(limitChange(event.currentTarget.value));
                }}
              />
              {smallPhoneChanges && (
                <div className={css.phoneChangesButtons}>
                  <Button
                    type="submit"
                    form={formId}
                    variant="primary"
                    size="touch"
                    loading={pending && !decisionStatus}
                    disabled={!canSubmit}
                    aria-describedby={blockedReason ? blockedId : undefined}
                  >
                    {submitLabel}
                  </Button>
                  <Button
                    type="button"
                    variant="secondary"
                    size="touch"
                    disabled={pending}
                    onClick={onCancel}
                  >
                    {t("web.tasks.taskPage.cancelAction")}
                  </Button>
                </div>
              )}
              {smallPhoneChanges &&
                blockedReason &&
                (readOnly ? (
                  <p id={blockedId} className={css.blockedReason}>
                    {blockedReason}
                  </p>
                ) : (
                  <VisuallyHidden id={blockedId}>
                    {blockedReason}
                  </VisuallyHidden>
                ))}
              <Disclosure defaultOpen={Boolean(changeValue.selectedId)}>
                <DisclosureTrigger
                  variant="detail"
                  className={css.phoneChangesMoreTrigger}
                >
                  {t("web.tasks.taskReview.more")}
                </DisclosureTrigger>
                <DisclosurePanel>
                  <div className={css.phoneChangesMoreBody}>
                    {!agentGone && (
                      <p className={css.authority}>{changesEffect}</p>
                    )}
                    <ReasonField
                      label={t("web.tasks.taskReview.whatShouldChange")}
                      variant="optional"
                      size={phone ? "phone" : "default"}
                      options={changeTags(t)}
                      written={false}
                      disabled={pending}
                      readOnly={locked}
                      value={changeValue}
                      onValueChange={(changes) => {
                        onDraftChange({ ...draft, changes });
                      }}
                    />
                    {!locked && (
                      <Button
                        type="button"
                        variant="ghost"
                        size={phone ? "touch" : "sm"}
                        disabled={pending}
                        onClick={() => {
                          onDraftChange({ ...draft, picked: "declined" });
                        }}
                      >
                        {t("web.tasks.taskReview.declineAction")}
                      </Button>
                    )}
                  </div>
                </DisclosurePanel>
              </Disclosure>
            </div>
          ) : focusedChanges && picked === "changes" ? (
            <div className={css.reasonFields}>
              <p className={css.authority}>{changesEffect}</p>
              <ReasonField
                label={t("web.tasks.taskReview.whatShouldChange")}
                variant="required"
                size={phone ? "phone" : "default"}
                options={changeTags(t)}
                placeholder={t("web.tasks.taskReview.inYourOwnWords")}
                maxLength={2_000}
                disabled={pending}
                readOnly={locked}
                value={changeValue}
                onValueChange={(changes) => {
                  onDraftChange({ ...draft, changes });
                }}
              />
              {!locked && (
                <Button
                  type="button"
                  variant="ghost"
                  size={phone ? "touch" : "sm"}
                  disabled={pending}
                  onClick={() => {
                    onDraftChange({ ...draft, picked: "declined" });
                  }}
                >
                  {t("web.tasks.taskReview.declineAction")}
                </Button>
              )}
            </div>
          ) : (
            <RadioGroup
              name="verdict"
              aria-label={t("web.tasks.taskReview.verdictLabel")}
              variant="cards"
              size={phone ? "phone" : "default"}
              layout="inline"
              value={picked}
              onValueChange={(value) => {
                onDraftChange({ ...draft, picked: verdictValue(value) });
              }}
            >
              {mayAccept && (
                <RadioOption
                  value="accepted"
                  icon={Check}
                  disabled={pending || locked}
                  label={acceptWords(t, version, !agentGone)}
                  description={
                    <>
                      {agentGone
                        ? t("web.tasks.reviewSheet.closes")
                        : t.rich("web.tasks.taskReview.closesAndTells", {
                            agent,
                            bdi: (chunks) => <bdi>{chunks}</bdi>,
                          })}
                      {hiddenText > 0 && (
                        <span className={css.hiddenText}>
                          <Icon icon={EyeOff} />
                          {t("web.tasks.taskReview.hiddenTextCount", {
                            count: hiddenText,
                          })}
                        </span>
                      )}
                    </>
                  }
                />
              )}
              {(mayRequestChanges || (locked && picked === "changes")) && (
                <RadioOption
                  value="changes"
                  icon={Pencil}
                  disabled={pending || locked}
                  label={t("web.tasks.taskReview.requestChanges")}
                  description={changesEffect}
                  detail={
                    picked === "changes" ? (
                      <ReasonField
                        label={t("web.tasks.taskReview.whatShouldChange")}
                        variant="required"
                        size={phone ? "phone" : "default"}
                        options={changeTags(t)}
                        placeholder={t("web.tasks.taskReview.inYourOwnWords")}
                        maxLength={2_000}
                        disabled={pending}
                        readOnly={locked}
                        value={changeValue}
                        onValueChange={(changes) => {
                          onDraftChange({ ...draft, changes });
                        }}
                      />
                    ) : undefined
                  }
                />
              )}
              <RadioOption
                value="declined"
                icon={X}
                disabled={pending || locked}
                label={t("web.tasks.taskReview.declineAction")}
                description={t("web.tasks.taskReview.closesWithReason")}
                detail={
                  picked === "declined" ? (
                    <div className={css.reasonFields}>
                      <ReasonField
                        label={t("web.tasks.taskReview.whyDecline")}
                        variant="required"
                        size={phone ? "phone" : "default"}
                        options={declineResult(t)}
                        written={false}
                        disabled={pending || locked}
                        value={declineValue}
                        onValueChange={(decline) => {
                          onDraftChange({ ...draft, decline });
                        }}
                      />
                      {duplicate && (
                        <Field
                          className={css.duplicateField}
                          invalid={duplicateInvalid}
                        >
                          <FieldLabel htmlFor={duplicateId}>
                            {t("web.tasks.taskReview.duplicateTaskKey")}
                          </FieldLabel>
                          <Input
                            dir="ltr"
                            id={duplicateId}
                            aria-required
                            disabled={pending}
                            readOnly={locked}
                            placeholder={t(
                              "web.tasks.taskReview.duplicateKeyPlaceholder",
                            )}
                            value={duplicateKey}
                            onChange={(event) => {
                              onDraftChange({
                                ...draft,
                                duplicateKey: event.target.value,
                              });
                            }}
                          />
                          {duplicateInvalid && (
                            <FieldError>
                              {t("web.tasks.taskReview.duplicateKeyInvalid")}
                            </FieldError>
                          )}
                        </Field>
                      )}
                    </div>
                  ) : undefined
                }
              />
            </RadioGroup>
          )}
          {(decisionStatus || error) && (
            <div className={css.error}>
              <OutcomeLine
                outcome={
                  decisionStatus ??
                  (error ? { kind: "refused", message: error } : undefined)
                }
              />
            </div>
          )}
        </form>
      </div>
      {footer}
    </div>
  );
}

function versionMessage(
  t: Translate,
  latest: number | undefined,
  from: number,
) {
  return t("web.tasks.taskReview.staleVersionMessage", {
    hasLatest: latest === undefined ? "no" : "yes",
    latest: latest ?? 0,
    from,
  });
}

function staleMessage(t: Translate, view: TaskView) {
  if (view.verdictConflict?.kind === "version_changed")
    return view.verdictConflict.message;
  return versionMessage(
    t,
    view.latestVersion,
    view.verdictConflict?.fromVersion ?? view.staleFromVersion ?? view.version,
  );
}

function changedMessage(t: Translate, view: TaskView) {
  const bound = view.reviewVersion;
  const latest = view.latestVersion ?? view.version;
  if (latest !== bound) return versionMessage(t, latest, bound);
  return t("web.tasks.taskReview.versionDecidedWhileOpen", {
    version: bound,
    state: view.currentVerdict ?? "decided",
  });
}

function reviewStale(t: Translate, view: TaskView): ReviewStale | undefined {
  if (view.stale)
    return {
      message: staleMessage(t, view),
      latestLabel:
        view.latestVersion === undefined
          ? t("web.tasks.taskReview.reviewLatestVersion")
          : t("web.tasks.taskReview.reviewVersion", {
              version: view.latestVersion,
            }),
      onLatest: view.latest,
    };
  if (!view.reviewChanged) return undefined;
  const next = view.latestVersion ?? view.version;
  return {
    message: changedMessage(t, view),
    latestLabel: t("web.tasks.taskReview.reviewVersion", { version: next }),
    onLatest: view.reviewLatest,
  };
}

function ResultSummary({
  parts,
  notes,
}: {
  parts: NonNullable<TaskView["resultParts"]>;
  notes: number;
}) {
  const t = useTranslations();
  const format = useFormats();
  const delivered = parts.deliverables.filter(
    (item) => item.role !== "supporting",
  );
  const folded = [
    [t("web.tasks.taskPage.sectionDeliverables"), delivered.length],
    [t("web.tasks.taskPage.sectionDecisions"), parts.decisions.length],
    [t("web.tasks.taskPage.reviewerNotesLabel"), notes],
  ] as const;
  const names = folded
    .filter(([, count]) => count > 0)
    .map(([label, count]) => `${label} ${format.number(count)}`);
  return (
    <>
      {parts.headline && (
        <p className={css.headline} dir="auto">
          {parts.headline}
        </p>
      )}
      {names.length > 0 && (
        <p className={css.authority}>{format.list(names, "dot")}</p>
      )}
    </>
  );
}

export function ReviewSheet({ view }: { view: TaskView }) {
  const t = useTranslations();
  const open = view.reviewOpen;
  const version = view.reviewVersion;
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  useLayoutEffect(() => {
    if (!open || view.phone) return;
    const frame = requestAnimationFrame(() => {
      const root = view.rootRef.current;
      setAnchor(
        root?.querySelector<HTMLElement>("[data-review-open]") ??
          root?.querySelector<HTMLElement>("[data-task-menu]") ??
          root?.querySelector<HTMLElement>("[data-task-status]") ??
          root?.querySelector<HTMLElement>("[data-task-heading]") ??
          null,
      );
    });
    return () => {
      cancelAnimationFrame(frame);
    };
  }, [
    open,
    view.phone,
    view.rootRef,
    version,
    view.verdictDialog,
    view.reviewChanged,
  ]);
  // The page's own form lays its words out differently, so the sheet keeps its own.
  const keptAs = open ? `${view.scene.id}:${String(version)}` : undefined;
  const [changes, setChanges] = useKeptDraft(
    keptAs,
    "sheet-changes",
    blankReason,
  );
  const [decline, setDecline] = useKeptDraft(
    keptAs,
    "sheet-decline",
    blankReason,
  );
  const [duplicateKey, setDuplicateKey] = useKeptDraft(
    keptAs,
    "sheet-duplicate",
    "",
  );
  if (!open) return null;
  // The phone sheet covers the result, so its failed checks lead.
  const covering = view.phone
    ? {
        ...view,
        tested: [...view.tested].sort(
          (a, b) => Number(b.state === "failed") - Number(a.state === "failed"),
        ),
      }
    : view;
  const checks =
    view.version === version
      ? {
          pips:
            view.tested.length > 0 ? <Pips items={view.tested} /> : undefined,
          words: view.tested.length
            ? (view.verifiedCount ?? checkedWords(view.tested, t))
            : t("web.tasks.taskReview.noneStated"),
          content: (
            <TestedContent
              view={covering}
              onOpenEvidence={(file) => {
                view.closeVerdictDialog();
                view.openResultFile(file);
              }}
            />
          ),
        }
      : undefined;
  const acceptedHere =
    !view.stale &&
    view.reviewChanged &&
    view.currentVerdict === "accepted" &&
    (view.latestVersion ?? view.version) === version;
  const acceptedMessage = acceptedHere
    ? view.scene.why || t("web.tasks.taskReview.statusAccepted")
    : undefined;
  const stale =
    acceptedHere ||
    view.readOnly ||
    (view.reviewReadOnly && !(view.reviewConflict && view.canDecideResult))
      ? undefined
      : reviewStale(t, view);
  const boundDrafts =
    !checks ||
    view.version !== view.latestVersion ||
    Boolean(stale) ||
    acceptedHere
      ? Object.entries(view.checkDrafts).flatMap(([key, entry]) =>
          entry.version === version && entry.words.trim()
            ? [{ key, ...entry }]
            : [],
        )
      : [];
  const reviewKey = `${String(version)}:${String(view.reviewRevision ?? "")}:${view.verdictDialog ?? ""}:${String(view.reviewKey)}`;
  const parts = view.version === version ? view.resultParts : undefined;
  // A failed check is read before its result can be called good, so a phone picks nothing.
  const unpicked =
    view.phone &&
    view.verdictDialog === "accepted" &&
    view.tested.some(({ state }) => state === "failed");
  const written = changes.text || changes.selectedId ? "changes" : null;
  const kept = written ?? (decline.selectedId ? "declined" : null);
  const draft =
    view.reviewDraft?.key === reviewKey
      ? view.reviewDraft
      : {
          ...blankReviewDraft(
            reviewKey,
            unpicked ? null : (view.verdictDialog ?? kept),
          ),
          changes,
          decline,
          duplicateKey,
        };
  const partUnread = unreadResultPart(view, version);
  const acceptBlocked =
    Boolean(partUnread) ||
    view.failedDocuments.length > 0 ||
    view.compareOpen ||
    view.version !== version;
  const revealUnread = () => {
    if (!partUnread) {
      view.closeVerdictDialog();
      return;
    }
    revealUnreadPart(view, partUnread, version, () => {
      view.closeVerdictDialog();
    });
  };
  const body = (
    <ReviewSheetBody
      key={reviewKey}
      version={version}
      agent={view.scene.agent}
      hearsNextChat={view.hearsNextChat}
      agentGone={view.scene.agentGone}
      draft={draft}
      onDraftChange={(next) => {
        setChanges(next.changes);
        setDecline(next.decline);
        setDuplicateKey(next.duplicateKey);
        view.setReviewDraft(next);
      }}
      mayAccept={view.canAccept}
      mayRequestChanges={view.canRequestChanges}
      authority={view.acceptanceAuthority}
      takenBack={view.takenBackDecisions}
      hiddenText={hiddenTextFilesCount(view)}
      unavailableHidden={hasUnavailableHiddenRuns(view)}
      currentTaskKey={view.scene.key}
      readKey={partUnread?.key}
      acceptBlocked={acceptBlocked}
      onShowRest={revealUnread}
      summary={
        view.phone &&
        parts && (
          <ResultSummary
            parts={parts}
            notes={view.details?.notes.length ?? 0}
          />
        )
      }
      checks={checks}
      checksOpen={view.phone && view.tested.length > 0}
      checkDrafts={boundDrafts}
      onDiscardCheckDraft={(key) => {
        view.discardCheckDraft(key);
      }}
      stale={stale}
      accepted={acceptedMessage}
      isAccepted={view.currentVerdict === "accepted"}
      pending={view.pendingVerdict}
      readOnly={view.reviewReadOnly}
      error={view.decisionError}
      decisionStatus={view.verdictStatus}
      phone={view.phone}
      focusedChanges={view.verdictDialog === "changes"}
      onSubmit={view.decide}
      onCancel={() => {
        setChanges(blankReason);
        setDecline(blankReason);
        setDuplicateKey("");
        view.closeVerdictDialog();
      }}
    />
  );
  const isSmallPhoneChanges =
    view.phone &&
    view.verdictDialog === "changes" &&
    draft.picked === "changes";
  const sheetTitle = acceptedHere
    ? t("web.tasks.taskReview.statusAccepted")
    : draft.picked === "changes" && view.verdictDialog === "changes"
      ? t("web.tasks.taskReview.requestChanges")
      : view.scene.agentGone
        ? t("web.tasks.taskReview.reviewAct")
        : t("web.tasks.taskReview.reviewVersion", { version });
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
          size={isSmallPhoneChanges ? "resting" : "tall"}
          context={
            isSmallPhoneChanges
              ? undefined
              : view.scene.agentGone
                ? view.scene.title
                : `${view.scene.key} · ${view.scene.title}`
          }
          title={sheetTitle}
        >
          <div className={css.sheetBody}>{body}</div>
        </PhoneSheetContent>
      </PhoneSheet>
    );
  if (view.verdictDialog === "changes")
    return (
      <div className={css.changesOverlay}>
        <Dialog
          open={anchor !== null}
          presentation="dialog"
          onOpenChange={(next) => {
            if (!next) view.closeVerdictDialog();
          }}
        >
          <DialogBackdrop />
          <DialogContent
            className={css.changesDialog}
            finalFocus={anchor ?? undefined}
          >
            <DialogTitle className={css.title}>{sheetTitle}</DialogTitle>
            {body}
          </DialogContent>
        </Dialog>
      </div>
    );
  return (
    <Popover
      open={anchor !== null}
      onOpenChange={(next, details) => {
        // A side panel goes full screen and takes focus before this view hears of the phone width.
        if (
          details.reason === "focus-out" &&
          view.rootRef.current?.closest("[data-side-panel-screen]")
        ) {
          details.cancel();
          return;
        }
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
        <PopoverTitle className={css.title}>{sheetTitle}</PopoverTitle>
        {body}
      </PopoverContent>
    </Popover>
  );
}
