import { useTranslations } from "#translator";
import type { OverlayLifecycle } from "../../../../shell/overlay-presence";
import {
  newIdempotencyKey,
  refusalText,
  type ActionResult,
} from "../../../../shell/action-result";
import { Button } from "@lorebay/ui/button";
import type { ConfirmationPresence } from "../../../../shell/confirm-dialog-presence";
import { ConfirmDialog } from "@lorebay/ui/confirm-dialog";
import { CopyButton } from "@lorebay/ui/copy-button";
import {
  Dialog,
  DialogBackdrop,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogTitle,
} from "@lorebay/ui/dialog";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@lorebay/ui/menu";
import { Notice } from "@lorebay/ui/notice";
import { Textarea } from "@lorebay/ui/textarea";
import { ChevronDown } from "lucide-react";
import { useId, useRef, useState, type RefObject } from "react";
import { Who } from "./frame";
import css from "./decision-dialogs.module.css";

export function AskForReview({
  phone,
  reviewers,
  onSelect,
  initialOpen = false,
}: {
  phone: boolean;
  reviewers: readonly string[];
  onSelect: (name: string) => void;
  initialOpen?: boolean;
}) {
  const t = useTranslations();
  return (
    <Menu presentation={phone ? "sheet" : "popover"} defaultOpen={initialOpen}>
      <MenuTrigger
        render={
          <Button
            className={phone ? css.phoneReviewTrigger : undefined}
            size={phone ? "touch" : "lg"}
            trailingIcon={ChevronDown}
          />
        }
      >
        {t("web.tasks.taskReview.askForReview")}
      </MenuTrigger>
      <MenuContent aria-label={t("web.tasks.taskReview.chooseReviewer")}>
        {reviewers.map((name) => (
          <MenuItem
            key={name}
            onSelect={() => {
              onSelect(name);
            }}
          >
            <Who name={name} size="sm" />
          </MenuItem>
        ))}
      </MenuContent>
    </Menu>
  );
}

export function CancelTaskDialog({
  presence,
  focusRoot,
  phone,
  agent,
  harness,
  sponsor,
  sponsorIsViewer,
  personIsAgentSponsor,
  pending = false,
  error,
  refused = false,
  readOnly = false,
  onCancel,
  onConfirm,
}: {
  presence: ConfirmationPresence;
  focusRoot: RefObject<HTMLElement | null>;
  phone: boolean;
  agent: string;
  harness?: string;
  sponsor: string;
  sponsorIsViewer: boolean;
  personIsAgentSponsor?: boolean;
  pending?: boolean;
  error?: string;
  /** Set once the server says the task can't be canceled, so a repeat can't help. */
  refused?: boolean;
  readOnly?: boolean;
  onCancel: () => void;
  onConfirm: (reason: string) => void;
}) {
  const t = useTranslations();
  const [reason, setReason] = useState("");
  const inputId = useId();
  const origin = useRef(
    typeof document === "undefined" ? null : document.activeElement,
  );
  const trimmedReason = reason.trim();
  const confirmLabel = t("web.tasks.cancelTask.confirm");
  const consequence = sponsorIsViewer
    ? t("web.tasks.cancelTask.consequence", { agent })
    : t("web.tasks.cancelTask.consequenceWithNotice", { agent, sponsor });
  return (
    <ConfirmDialog
      className={css.cancel}
      presentation={phone ? "sheet" : "dialog"}
      {...presence}
      dismissible={!pending}
      onOpenChange={(open, details) => {
        if (open || pending) return;
        if (details.returnValue !== "confirm") {
          onCancel();
          return;
        }
        details.cancel();
        if (!readOnly) onConfirm(trimmedReason);
      }}
      finalFocus={() => {
        const root = focusRoot.current;
        const opener = root?.querySelector<HTMLElement>("[data-cancel-task]");
        const status = root?.querySelector<HTMLElement>("[data-task-status]");
        if (status && !opener) return status;
        return origin.current instanceof HTMLElement &&
          origin.current.isConnected &&
          origin.current !== document.body
          ? origin.current
          : (opener ?? root?.querySelector<HTMLElement>("[data-task-menu]"));
      }}
      variant="required-reason"
      tone="danger"
      title={confirmLabel}
      description={
        <span className={css.cancelDescription}>
          <span className={css.people}>
            {personIsAgentSponsor ? (
              <Who name={agent} size="sm" harness={harness} />
            ) : (
              t.rich("web.tasks.cancelTask.actor", {
                agent: () => (
                  <bdi>
                    <Who name={agent} size="sm" harness={harness} />
                  </bdi>
                ),
                sponsor: () => (
                  <bdi>
                    <Who name={sponsor} size="sm" />
                  </bdi>
                ),
              })
            )}
          </span>
          <span>{consequence}</span>
        </span>
      }
      reason={
        <div className={css.field}>
          <label htmlFor={inputId}>{t("web.tasks.cancelTask.reason")}</label>
          <Textarea
            id={inputId}
            rows={3}
            maxLength={2000}
            required
            readOnly={pending || readOnly}
            value={reason}
            onChange={(event) => {
              setReason(event.currentTarget.value);
            }}
          />
        </div>
      }
      reasonFilled={Boolean(trimmedReason)}
      blockedLabel={t("web.tasks.cancelTask.addReason")}
      cancelLabel={t("web.tasks.cancelTask.keep")}
      confirmLabel={confirmLabel}
      confirmDisabled={pending || refused || readOnly}
      confirmLoading={refused ? false : pending || undefined}
      confirmLoadingLabel={confirmLabel}
    >
      {readOnly && !pending && (
        <Notice role="status">{t("web.tasks.taskReview.readOnly")}</Notice>
      )}
      {error && !pending && (
        <Notice role="alert" tone="danger" variant="tinted">
          {error}
        </Notice>
      )}
    </ConfirmDialog>
  );
}

export function StopPromptDialog({
  lifecycle,
  phone,
  agent,
  text,
  onClose,
  finalFocus,
}: {
  lifecycle: OverlayLifecycle;
  phone: boolean;
  agent: string;
  text: string;
  onClose: () => void;
  finalFocus: () => HTMLElement | null;
}) {
  const t = useTranslations();
  const prompt = useRef<HTMLParagraphElement>(null);
  return (
    <Dialog
      presentation={phone ? "sheet" : "dialog"}
      {...lifecycle}
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
    >
      <DialogBackdrop />
      <DialogContent
        inert={!lifecycle.open}
        finalFocus={finalFocus}
        className={css.dialog}
        data-phone={phone || undefined}
        initialFocus="content"
      >
        <div className={css.form}>
          <div className={css.body}>
            <DialogTitle className={css.title}>
              {t.rich("web.tasks.taskPage.stopPromptTitle", {
                agent,
                bdi: (chunks) => <bdi>{chunks}</bdi>,
              })}
            </DialogTitle>
            <DialogDescription className={css.description}>
              {t.rich("web.tasks.taskPage.stoppingInOwnChat", {
                agent,
                bdi: (chunks) => <bdi>{chunks}</bdi>,
              })}
            </DialogDescription>
            <p className={css.promptText} ref={prompt}>
              {text}
            </p>
          </div>
          <DialogFooter className={css.actions}>
            <CopyButton
              text={text}
              label={t("web.tasks.taskPage.copyStopPrompt")}
              selectionRef={prompt}
              copiedLabel={t("web.tasks.taskPage.copied")}
              size={phone ? "touch" : "lg"}
            />
          </DialogFooter>
        </div>
        <DialogClose className={css.close} />
      </DialogContent>
    </Dialog>
  );
}

export type SendSponsorQuestion = (
  words: string,
  key: string,
) => Promise<ActionResult<string>>;

export function AskQuietSponsor({
  phone,
  sponsor,
  agent,
  send,
}: {
  phone: boolean;
  sponsor: string;
  agent: string;
  send: SendSponsorQuestion;
}) {
  const t = useTranslations();
  const trigger = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  const [sentTo, setSentTo] = useState<string>();
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string>();
  const submission = useRef<{ words: string; key: string }>(undefined);
  const label = t("web.tasks.taskPage.askSponsorAboutAgent", {
    sponsor: sponsor.split(" ")[0] ?? sponsor,
    agent,
  });
  async function submit(words: string) {
    const key =
      submission.current?.words === words
        ? submission.current.key
        : newIdempotencyKey();
    submission.current = { words, key };
    setPending(true);
    setError(undefined);
    const fallback = t("web.tasks.taskPage.sponsorQuestionFailed");
    try {
      const answer = await send(words, key);
      if (answer.ok) {
        submission.current = undefined;
        setSentTo(answer.value);
        setOpen(false);
      } else setError(refusalText(t, answer) ?? fallback);
    } catch {
      setError(fallback);
    } finally {
      setPending(false);
    }
  }
  return (
    <>
      <Button
        ref={trigger}
        variant="ghost"
        size={phone ? "touch" : "md"}
        aria-haspopup="dialog"
        onClick={() => {
          setOpen(true);
        }}
      >
        {label}…
      </Button>
      {sentTo && (
        <small role="status">
          {t("web.tasks.taskPage.questionSentTo", { sponsor: sentTo })}
        </small>
      )}
      {open && (
        <AskSponsorDialog
          phone={phone}
          sponsor={sponsor}
          subject={label}
          finalFocus={() => trigger.current}
          pending={pending}
          error={error}
          onClose={() => {
            setOpen(false);
            setError(undefined);
          }}
          onSend={(words) => {
            void submit(words);
          }}
        />
      )}
    </>
  );
}

export function AskSponsorDialog({
  lifecycle,
  phone,
  sponsor,
  subject,
  onClose,
  onSend,
  pending = false,
  error,
  finalFocus,
}: {
  lifecycle?: OverlayLifecycle;
  phone: boolean;
  sponsor: string;
  subject: string;
  onClose: () => void;
  onSend: (words: string) => void;
  pending?: boolean;
  error?: string;
  finalFocus?: () => HTMLElement | null;
}) {
  const t = useTranslations();
  const [words, setWords] = useState("");
  const input = useId();
  return (
    <Dialog
      presentation={phone ? "sheet" : "dialog"}
      open={lifecycle?.open ?? true}
      onOpenChangeComplete={lifecycle?.onOpenChangeComplete}
      onOpenChange={(open) => {
        if (!open && !pending) onClose();
      }}
    >
      <DialogBackdrop />
      <DialogContent
        inert={lifecycle?.open === false}
        finalFocus={finalFocus}
        className={css.dialog}
        data-phone={phone || undefined}
        initialFocus="content"
      >
        <form
          className={css.form}
          onSubmit={(event) => {
            event.preventDefault();
            if (!pending && words.trim()) onSend(words.trim());
          }}
        >
          <div className={css.body}>
            <DialogTitle className={css.title}>{subject}</DialogTitle>
            <DialogDescription className={css.description}>
              {t.rich("web.tasks.taskPage.questionWillWaitOn", {
                sponsor,
                bdi: (chunks) => <bdi>{chunks}</bdi>,
              })}
            </DialogDescription>
            <div className={css.field}>
              <label htmlFor={input}>
                {t("web.tasks.taskPage.yourQuestion")}
              </label>
              <Textarea
                id={input}
                rows={3}
                required
                readOnly={pending}
                value={words}
                onChange={(event) => {
                  setWords(event.currentTarget.value);
                }}
              />
            </div>
          </div>
          {error && (
            <Notice role="alert" tone="danger" variant="tinted">
              {error}
            </Notice>
          )}
          <DialogFooter className={css.actions}>
            <Button
              type="submit"
              size={phone ? "touch" : "lg"}
              loading={pending}
              disabled={pending || !words.trim()}
            >
              {t("web.tasks.taskPage.sendQuestion")}
            </Button>
          </DialogFooter>
        </form>
        <DialogClose className={css.close} disabled={pending} />
      </DialogContent>
    </Dialog>
  );
}
