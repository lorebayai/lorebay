"use client";

import { useTranslations } from "#translator";
import { useFormats } from "@lorebay/ui/format";
import { FrameWebBase } from "../../../../shell/app-frame";
import {
  viewStateKey,
  allowedSourceHref,
  sceneRouteHref,
  sceneScopeKey,
  type SceneNavigation,
} from "../../../../shell/route-navigation";
import { isReleased } from "../../../../capabilities";
import type { OverlayLifecycle } from "../../../../shell/overlay-presence";
import { Button } from "@lorebay/ui/button";
import { FileUploadList } from "@lorebay/ui/file-upload";
import { Input } from "@lorebay/ui/input";
import { Link } from "@lorebay/ui/link";
import { Notice } from "@lorebay/ui/notice";
import { OutcomeLine } from "@lorebay/ui/outcome-line";
import { RadioGroup, RadioOption } from "@lorebay/ui/radio-group";
import { measure, meetsTarget, targetWords } from "@lorebay/ui/target-readings";
import { Textarea } from "@lorebay/ui/textarea";
import { Paperclip } from "lucide-react";
import {
  useContext,
  useEffect,
  useId,
  useRef,
  useState,
  type ReactNode,
} from "react";
import {
  InlineUploadRow,
  type InlineUploadState,
} from "../../tasks/task-page/add-file";
import { CheckAuthor } from "../goal-page/check-author";
import { Cancel, DecisionShell } from "../decision-shell/decision-shell";
import type { GoalCheck } from "../goal-page/goal-model";
import css from "../decision-shell/decision-shell.module.css";

type Verdict = "passed" | "failed";
const isolate = (value: string) => `\u2068${value}\u2069`;
export interface CheckFinding {
  checkId: string;
  wordingVersion: string;
  verdict?: Verdict;
  evidenceVerdict?: Verdict;
  reading?: number;
  note: string;
  file?: File;
}

export interface CheckThisViewProps extends SceneNavigation {
  goalKey: string;
  checkScope: { spaceId: string; goalKey: string; checkId: string };
  check: GoalCheck;
  goal: ReactNode;
  wordingVersion: string;
  changed?: boolean;
  canDecide?: boolean;
  decider?: string;
  phone: boolean;
  initialNote?: string;
  initialReading?: string;
  initialVerdict?: Verdict;
  initialFile?: File;
  fileUpload?: InlineUploadState;
  onFileChange?: (file?: File) => void;
  onRetryFile?: () => void;
  error?: string;
  errorKind?: "refused" | "failed";
  busy?: boolean;
  canAttach?: boolean;
  readOnly?: boolean;
  onClose: () => void;
  onSave: (finding: CheckFinding) => void;
  lifecycle?: OverlayLifecycle;
}

export function CheckThisView(props: CheckThisViewProps) {
  const frameBase = useContext(FrameWebBase);
  const base = props.webBase ?? frameBase;
  const { check, checkScope, spaceId, goalKey, navigation } = props;
  const canWrite =
    !props.readOnly && Boolean(navigation.permissions?.has("write_content"));
  const [kept, setKept] = useState(canWrite);
  if (canWrite && !kept) setKept(true);
  if (
    (!canWrite && !kept) ||
    !isReleased("goal_check_forms", navigation.released) ||
    !sceneRouteHref(base, props, "goal", goalKey) ||
    checkScope.spaceId !== spaceId ||
    checkScope.goalKey !== goalKey ||
    checkScope.checkId !== check.id
  )
    return null;
  const href = allowedSourceHref(
    base,
    navigation,
    check.proof?.href,
    undefined,
    { spaceId },
  );
  return (
    <ScopedCheckThis
      key={sceneScopeKey(props, goalKey + "/" + check.id)}
      {...props}
      readOnly={!canWrite}
      proofHref={href}
    />
  );
}

function ScopedCheckThis({
  check,
  goal,
  wordingVersion,
  changed,
  canDecide,
  decider,
  phone,
  initialNote = "",
  initialReading = "",
  initialVerdict,
  initialFile,
  fileUpload,
  onFileChange,
  onRetryFile,
  error,
  errorKind = "refused",
  busy = false,
  canAttach = true,
  readOnly = false,
  onClose,
  onSave,
  lifecycle,
  proofHref,
}: CheckThisViewProps & { proofHref?: string }) {
  const t = useTranslations();
  const formats = useFormats();
  const id = useId();
  const fileInput = useRef<HTMLInputElement>(null);
  const attachButton = useRef<HTMLButtonElement>(null);
  const [note, setNote] = useState(initialNote);
  const [reading, setReading] = useState(initialReading);
  const [file, setFile] = useState<File | undefined>(initialFile);
  const wordingKey = viewStateKey(
    wordingVersion,
    check.title,
    check.target?.direction,
    check.target?.unit,
    check.target?.target,
  );
  const [version, setVersion] = useState(wordingKey);
  const [needsFreshJudgment, setNeedsFreshJudgment] = useState(false);
  const [verdict, setVerdict] = useState<Verdict | undefined>(initialVerdict);
  const [formError, setFormError] = useState<string>();
  const [dismissedError, setDismissedError] = useState<string>();
  const lastWordingKey = useRef(wordingKey);
  const fileErrorShown = Boolean(
    file && (fileUpload?.phase === "failed" || fileUpload?.phase === "refused"),
  );
  const refusal =
    !fileErrorShown && error !== dismissedError ? error : undefined;
  if (version !== wordingKey) {
    setVersion(wordingKey);
    setVerdict(undefined);
    setReading("");
    setFormError(undefined);
    if (readOnly) {
      setNeedsFreshJudgment(true);
    } else {
      setNote("");
      setFile(undefined);
      setNeedsFreshJudgment(false);
    }
  }
  useEffect(() => {
    if (lastWordingKey.current === wordingKey) return;
    lastWordingKey.current = wordingKey;
    if (!readOnly) onFileChange?.(undefined);
  }, [onFileChange, readOnly, wordingKey]);
  const target = check.target;
  const evidenceOnly = Boolean(decider && !canDecide);
  function submit() {
    if (readOnly || busy || lifecycle?.open === false) return;
    if (!note.trim() && !file) {
      setFormError(t("web.goals.checkThis.addEvidenceError"));
      return;
    }
    const finding: CheckFinding = {
      checkId: check.id,
      wordingVersion,
      note: note.trim(),
      file,
    };
    if (target) {
      const parts = /^([+-]?(?:\d+(?:\.\d+)?|\.\d+))\s*(\S+)?$/u.exec(
        reading.trim(),
      );
      const value = Number(parts?.[1]);
      if (!Number.isFinite(value)) {
        setFormError(
          t("web.goals.checkThis.readingNeedsUnit", {
            unit: isolate(target.unit),
          }),
        );
        return;
      }
      const unit = parts?.[2];
      if (unit && unit !== target.unit) {
        setFormError(
          t("web.goals.checkThis.readingWrongUnit", {
            expected: isolate(target.unit),
            actual: isolate(unit),
          }),
        );
        return;
      }
      finding.reading = value;
      finding.verdict = meetsTarget(value, target.direction, target.target)
        ? "passed"
        : "failed";
    } else {
      if (!verdict) {
        setFormError(t("web.goals.checkThis.chooseVerdict"));
        return;
      }
      if (evidenceOnly) finding.evidenceVerdict = verdict;
      else finding.verdict = verdict;
    }
    setDismissedError(undefined);
    onSave(finding);
  }
  return (
    <DecisionShell
      {...lifecycle}
      title={check.title}
      context={goal}
      phone={phone}
      answer
      onClose={onClose}
      actions={
        <>
          <Button
            variant="primary"
            size={phone ? "touch" : "lg"}
            type="submit"
            form={id}
            disabled={readOnly}
            loading={busy}
          >
            {evidenceOnly
              ? t("web.goals.checkThis.addEvidence")
              : t("web.goals.checkThis.saveCheck")}
          </Button>
          <Cancel phone={phone} onClick={onClose} />
        </>
      }
    >
      <form
        id={id}
        className={css.form}
        noValidate
        onSubmit={(event) => {
          event.preventDefault();
          submit();
        }}
      >
        {readOnly && (
          <Notice role="status">{t("web.goals.checkThis.readOnly")}</Notice>
        )}
        {(changed || needsFreshJudgment) && (
          <Notice tone="warning" role="alert">
            {t("web.goals.checkThis.wordingChanged")}
          </Notice>
        )}
        {target && (
          <p>
            {t("web.goals.checkThis.targetLine", {
              target: targetWords(
                t,
                formats,
                target.direction,
                target.target,
                target.unit,
              ),
              baseline: measure(t, formats, target.baseline, target.unit),
            })}
          </p>
        )}
        {check.proof && (
          <p>
            {t.rich("web.goals.checkThis.proofToLookFor", {
              label: check.proof.label,
              v: (chunks) => <bdi>{chunks}</bdi>,
            })}
          </p>
        )}
        {check.by && check.proof && !changed && (
          <div className={css.finding}>
            <CheckAuthor check={check} />
            <Link href={proofHref} render={proofHref ? undefined : <span />}>
              {t("web.goals.checkThis.latestEvidence", {
                claimed: check.state === "claimed" ? "yes" : "no",
                dated: check.observedOn ? "yes" : "no",
                date: check.observedOn ?? "",
              })}
            </Link>
          </div>
        )}
        {evidenceOnly && (
          <Notice>
            {t.rich("web.goals.checkThis.evidenceOnly", {
              decider: decider ?? "",
              v: (chunks) => <bdi>{chunks}</bdi>,
            })}
          </Notice>
        )}
        {target ? (
          <div className={css.field}>
            <label htmlFor={id + "-reading"}>
              {t("web.goals.checkThis.whatDidYouFind")}
            </label>
            <div className={css.reading}>
              <Input
                id={id + "-reading"}
                inputMode="decimal"
                readOnly={readOnly}
                value={reading}
                onValueChange={(value) => {
                  setReading(value);
                  setNeedsFreshJudgment(false);
                  setFormError(undefined);
                  setDismissedError(error);
                }}
              />
              <span>{target.unit}</span>
            </div>
          </div>
        ) : (
          <RadioGroup
            aria-label={t("web.goals.checkThis.whatDidYouFind")}
            value={verdict ?? ""}
            size={phone ? "phone" : "default"}
            onValueChange={(value) => {
              if (value === "passed" || value === "failed") {
                setVerdict(value);
                setNeedsFreshJudgment(false);
                setFormError(undefined);
                setDismissedError(error);
              }
            }}
          >
            <RadioOption
              value="passed"
              disabled={readOnly}
              label={t("web.goals.checkThis.pass")}
            />
            <RadioOption
              value="failed"
              disabled={readOnly}
              label={t("web.goals.checkThis.fail")}
            />
          </RadioGroup>
        )}
        <div className={css.field}>
          <label htmlFor={id + "-note"}>
            {t("web.goals.checkThis.linkOrNote")}
          </label>
          <Textarea
            id={id + "-note"}
            rows={2}
            readOnly={readOnly}
            value={note}
            onChange={(event) => {
              setNote(event.target.value);
              setFormError(undefined);
              setDismissedError(error);
            }}
            placeholder={t("web.goals.checkThis.notePlaceholder")}
          />
          {canAttach && (
            <>
              <input
                key={wordingKey}
                type="file"
                hidden
                ref={fileInput}
                onChange={(event) => {
                  const next = event.currentTarget.files?.[0];
                  setFile(next);
                  onFileChange?.(next);
                  event.currentTarget.value = "";
                  setFormError(undefined);
                  setDismissedError(error);
                }}
              />
              <div>
                <Button
                  ref={attachButton}
                  variant="ghost"
                  className={css.fileAction}
                  type="button"
                  size={phone ? "touch" : "lg"}
                  leadingIcon={Paperclip}
                  disabled={readOnly || busy}
                  onClick={() => {
                    fileInput.current?.click();
                  }}
                >
                  {file
                    ? t("web.goals.checkThis.replaceFile")
                    : t("web.goals.checkThis.attachFile")}
                </Button>
              </div>
              {file && (
                <FileUploadList phone={phone}>
                  <InlineUploadRow
                    file={file}
                    state={fileUpload}
                    phone={phone}
                    onRetry={
                      readOnly || busy ? undefined : (onRetryFile ?? submit)
                    }
                    onDismiss={
                      readOnly || busy
                        ? undefined
                        : () => {
                            setFile(undefined);
                            onFileChange?.(undefined);
                            setDismissedError(error);
                            requestAnimationFrame(() => {
                              attachButton.current?.focus();
                            });
                          }
                    }
                  />
                </FileUploadList>
              )}
            </>
          )}
        </div>
        {formError ? (
          <Notice tone="danger" role="alert">
            {formError}
          </Notice>
        ) : (
          <OutcomeLine
            outcome={
              refusal ? { kind: errorKind, message: refusal } : undefined
            }
          />
        )}
      </form>
    </DecisionShell>
  );
}
