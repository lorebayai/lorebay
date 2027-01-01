import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { CopyButton } from "@lorebay/ui/copy-button";
import {
  arrangeDialogActions,
  Dialog,
  DialogBackdrop,
  DialogBody,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@lorebay/ui/dialog";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "@lorebay/ui/disclosure";
import { Link } from "@lorebay/ui/link";
import { OtpInput } from "@lorebay/ui/otp-input";
import { fitsQrCode, QrCode } from "@lorebay/ui/qr-code";
import { StepProgress } from "@lorebay/ui/steps";
import {
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";

import {
  AccountFocused,
  AccountTextField,
  type AccountFormControls,
} from "../sign-up/account-parts";
import { useEarlyCode } from "../use-early-code";
import type { AuthenticatorSetup } from "./security-model";
import styles from "./security-view.module.css";

export type AuthenticatorSetupViewProps = {
  setup: AuthenticatorSetup;
  phone: boolean;
  recovery?: boolean;
  native?: boolean;
  busy?: boolean;
  controls?: AccountFormControls;
  backHref?: string;
  onClose: () => void;
  onVerify: (code: string) => void;
};

export function AuthenticatorSetupView(props: AuthenticatorSetupViewProps) {
  const t = useTranslations();
  const { setup, phone, recovery, native, busy, onClose, backHref } = props;
  const [step, setStep] = useState(setup.initialStep ?? "scan");
  const [manual, setManual] = useState(setup.initialManual ?? false);
  const [returningToScan, setReturningToScan] = useState(false);
  const [earlyCode, setEarlyCode] = useState<string>();
  const earlyField = useEarlyCode((value) => {
    if (native && setup.verification?.status !== "locked") setEarlyCode(value);
  });
  const scan = step === "scan";
  const feedback = setup.verification;
  const locked = !scan && feedback?.status === "locked";
  const form = useId();
  const progressId = useId();
  const titleId = useId();
  const titleRef = useRef<HTMLSpanElement>(null);
  const qr =
    setup.qrPayload && fitsQrCode(setup.qrPayload)
      ? setup.qrPayload
      : undefined;
  const app = qr ? setup.authenticatorHref : undefined;

  useLayoutEffect(() => {
    if (!scan && !locked) return;
    const heading = titleRef.current?.closest<HTMLElement>("h1,h2");
    if (!heading) return;
    heading.tabIndex = -1;
    heading.focus({ preventScroll: true });
  }, [locked, scan]);

  const enterCode = () => {
    setStep("code");
  };
  const title = locked
    ? feedback.retryTime
      ? t("web.account.security.setup.lockTitle", {
          retryTime: feedback.retryTime,
        })
      : t("web.account.security.setup.lockLater")
    : scan || native
      ? t(
          recovery
            ? "web.account.security.setup.recoveryTitle"
            : phone || !qr
              ? "web.account.security.setup.phoneTitle"
              : "web.account.security.setup.scanTitle",
        )
      : t(
          setup.codeFormat === "six-digits"
            ? "web.account.security.setup.digitsTitle"
            : "web.account.security.setup.codeTitle",
        );
  const cancelLabel = t(
    recovery
      ? "web.account.security.setup.backToSignIn"
      : "web.account.security.setup.cancel",
  );
  const cancel = (inline = false, close = false) =>
    (!recovery || backHref) && (
      <Button
        size="answer"
        variant={inline ? "ghost" : "secondary"}
        className={inline ? styles.setupCancel : undefined}
        render={backHref ? <a href={backHref} /> : undefined}
        onClick={backHref ? undefined : onClose}
      >
        {close ? t("web.account.security.setup.close") : cancelLabel}
      </Button>
    );
  const showPhoneApp = scan && phone && !!app && !native;
  const progress = !native && (
    <div className={styles.setupProgress}>
      <div className={styles.setupLabel}>
        <span>{t("web.account.security.setup.progress")}</span>
        {showPhoneApp && cancel(true)}
      </div>
      <StepProgress
        step={scan ? 1 : 2}
        total={setup.backupCodesOffered === false ? 2 : 3}
        id={progressId}
      />
    </div>
  );
  // Keep Continue's active click from becoming a submit when this footer changes steps.
  const submit = (
    <Button
      key="verify-code"
      type="submit"
      form={form}
      variant="primary"
      size="answer"
      loading={busy}
      loadingLabel={t("web.account.security.setup.checking")}
    >
      {t("web.account.security.setup.submit")}
    </Button>
  );
  let actions: ReactNode;
  if (native)
    actions = (
      <>
        {cancel()}
        {submit}
      </>
    );
  else if (scan)
    actions = showPhoneApp ? (
      <>
        <OpenAuthenticator
          href={app}
          onReturn={enterCode}
          onOpenKey={() => {
            setManual(true);
          }}
        />
        <Button variant="secondary" size="answer" onClick={enterCode}>
          {t("web.account.security.setup.added")}
        </Button>
      </>
    ) : (
      <>
        {cancel()}
        <Button variant="primary" size="answer" onClick={enterCode}>
          {t("web.account.security.setup.continueSetup")}
        </Button>
      </>
    );
  else if (locked) actions = cancel(false, true);
  else
    actions = (
      <>
        <Button
          className={styles.setupBack}
          variant="secondary"
          size="answer"
          disabled={busy}
          onClick={() => {
            setEarlyCode(undefined);
            setReturningToScan(true);
            setStep("scan");
          }}
        >
          {t("web.account.security.setup.back")}
        </Button>
        {submit}
      </>
    );

  const body = (
    <div
      className={[styles.setupStep, styles.setupTransition].join(" ")}
      key={native ? "native" : locked ? "lock" : step}
    >
      {(scan || native) && (
        <ScanAuthenticator
          {...{
            setup,
            qr,
            app,
            phone,
            native,
            recovery,
            manual,
            setManual,
            returningToScan,
          }}
        />
      )}
      {!native && locked ? (
        <p role="status">
          {t(
            feedback.retryTime
              ? "web.account.security.setup.lockLead"
              : "web.account.security.setup.lockNoTime",
          )}
        </p>
      ) : (
        (native || !scan) && (
          <SetupCode
            form={form}
            progressId={native ? undefined : `${progressId} ${titleId}`}
            preservedCode={earlyCode}
            onNativeEdit={setEarlyCode}
            onAccepted={() => {
              setEarlyCode(undefined);
            }}
            {...props}
          />
        )
      )}
    </div>
  );

  const heading = (
    <span ref={titleRef} id={titleId} className={styles.setupTitle}>
      {title}
    </span>
  );
  if (recovery) {
    return (
      <AccountFocused
        appearance="outcome"
        title={heading}
        trust={progress}
        titleDescribedBy={native ? undefined : progressId}
        align="center"
        titleSize="section"
        className={styles.setupRecovery}
      >
        <div ref={earlyField}>{body}</div>
        <div
          className={styles.setupRecoveryActions}
          data-phone={phone || undefined}
          data-native={native || undefined}
        >
          {phone && !native && !showPhoneApp && !locked
            ? arrangeDialogActions(actions, true)
            : actions}
        </div>
      </AccountFocused>
    );
  }

  return (
    <Dialog
      key={phone ? "sheet" : "dialog"}
      open
      presentation={phone ? "sheet" : "dialog"}
      dismissible={!busy}
      onOpenChange={(open) => {
        if (!open && !busy) onClose();
      }}
    >
      <DialogBackdrop />
      <DialogContent
        layout="form"
        initialFocus={() =>
          document
            .getElementById(form)
            ?.querySelector<HTMLInputElement>("input[name=code]") ??
          titleRef.current?.closest<HTMLElement>("h1,h2") ??
          null
        }
        className={styles.setupDialog}
        data-setup-step={scan ? "scan" : locked ? undefined : "code"}
        aria-describedby={progressId}
      >
        <DialogHeader className={styles.setupHeader}>
          {progress}
          <DialogTitle>{heading}</DialogTitle>
        </DialogHeader>
        <DialogBody scrollFade>{body}</DialogBody>
        <DialogFooter keepOrder={showPhoneApp}>{actions}</DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

function ScanAuthenticator({
  setup,
  qr,
  app,
  phone,
  native,
  recovery,
  manual,
  setManual,
  returningToScan,
}: {
  setup: AuthenticatorSetup;
  qr?: string;
  app?: string;
  phone: boolean;
  native?: boolean;
  recovery?: boolean;
  manual: boolean;
  setManual: (open: boolean) => void;
  returningToScan: boolean;
}) {
  const t = useTranslations();
  const key = useRef<HTMLElement>(null);
  const plate = useRef<HTMLDivElement>(null);
  const [revealOnMount] = useState(() => returningToScan && manual);

  const revealKey = useCallback(
    (open: boolean) => {
      const element = plate.current;
      if (!open || !element) return;
      const body = element.closest<HTMLElement>('[data-slot="dialog-body"]');
      if (body && getComputedStyle(body).overflowY !== "visible") {
        body.scrollTop = body.scrollHeight;
      } else if (phone) {
        element.scrollIntoView({ block: "nearest" });
      }
    },
    [phone],
  );

  useLayoutEffect(() => {
    if (!revealOnMount) return;
    const frame = requestAnimationFrame(() => {
      revealKey(true);
    });
    return () => {
      cancelAnimationFrame(frame);
    };
  }, [revealKey, revealOnMount]);

  const detail = (
    <div className={styles.setupManual}>
      <p>{t("web.account.security.setup.keyHint")}</p>
      <div className={styles.setupKey} ref={plate}>
        <code ref={key} dir="ltr">
          {setup.key.match(/.{1,4}/gu)?.join(" ")}
        </code>
        {!native && (
          <CopyButton
            size="answer"
            variant="ghost"
            hideIcon
            text={setup.key}
            selectionRef={key}
            idleAccessibleLabel={t("web.account.security.setup.copyKey")}
          />
        )}
      </div>
      {!phone && app && !native && (
        <p>
          <span className={styles.setupComputer}>
            {t.rich("web.account.security.setup.openOnComputer", {
              open: (words) => <Link href={app}>{words}</Link>,
            })}
          </span>
          <span className={styles.setupDevice}>
            {t.rich("web.account.security.setup.openOnDevice", {
              open: (words) => <Link href={app}>{words}</Link>,
            })}
          </span>
        </p>
      )}
    </div>
  );
  return (
    <>
      {(qr || recovery) && (
        <p>
          {t(
            recovery
              ? "web.account.security.setup.recoveryLead"
              : phone
                ? "web.account.security.setup.phoneLead"
                : "web.account.security.setup.scanLead",
          )}
        </p>
      )}
      {qr && (
        <QrCode
          variant="authenticator"
          value={qr}
          aria-label={t("web.account.security.setup.qrLabel")}
        />
      )}
      {qr && !native ? (
        <Disclosure
          open={manual}
          onOpenChange={setManual}
          onOpenChangeComplete={revealKey}
        >
          <DisclosureTrigger
            className={styles.setupDisclosure}
            variant="detail"
          >
            {t("web.account.security.setup.cantScan")}
          </DisclosureTrigger>
          <DisclosurePanel>{detail}</DisclosurePanel>
        </Disclosure>
      ) : (
        detail
      )}
    </>
  );
}

function OpenAuthenticator({
  href,
  onReturn,
  onOpenKey,
}: {
  href: string;
  onReturn: () => void;
  onOpenKey: () => void;
}) {
  const t = useTranslations();
  const stop = useRef<() => void>(undefined);
  useEffect(() => () => stop.current?.(), []);

  function watchReturn() {
    stop.current?.();
    onOpenKey();
    let hidden = false;
    function cleanup() {
      document.removeEventListener("visibilitychange", visibility);
      document.removeEventListener("pointerdown", cleanup, true);
      document.removeEventListener("keydown", cleanup, true);
      window.removeEventListener("pagehide", cleanup);
      stop.current = undefined;
    }
    function visibility() {
      if (document.hidden) {
        hidden = true;
      } else if (hidden) {
        cleanup();
        onReturn();
      }
    }

    document.addEventListener("visibilitychange", visibility);
    document.addEventListener("pointerdown", cleanup, true);
    document.addEventListener("keydown", cleanup, true);
    window.addEventListener("pagehide", cleanup);
    stop.current = cleanup;
  }

  return (
    <Button
      variant="primary"
      size="answer"
      render={<a href={href} />}
      onClick={(event) => {
        if (
          event.defaultPrevented ||
          event.metaKey ||
          event.ctrlKey ||
          event.shiftKey ||
          event.altKey
        )
          return;
        watchReturn();
      }}
    >
      {t("web.account.security.setup.openApp")}
    </Button>
  );
}

function SetupCode({
  form,
  progressId,
  setup,
  busy,
  native,
  controls,
  onVerify,
  preservedCode,
  onNativeEdit,
  onAccepted,
}: AuthenticatorSetupViewProps & {
  form: string;
  progressId?: string;
  preservedCode?: string;
  onNativeEdit: (code: string) => void;
  onAccepted: () => void;
}) {
  const t = useTranslations();
  const id = useId();
  const errorId = useId();
  const node = useRef<HTMLFormElement>(null);
  const queued = useRef<string>(undefined);
  const feedback = setup.verification;
  const six = !native && setup.codeFormat === "six-digits";
  const [code, setCode] = useState(() => {
    if (feedback?.status === "wrong") return "";
    const value = preservedCode ?? feedback?.value ?? "";
    return six ? value.replace(/\D/gu, "").slice(0, 6) : value;
  });
  const [attempt, setAttempt] = useState(feedback?.attempt);
  const [reset, setReset] = useState(0);
  const [edited, setEdited] = useState(false);
  const [early, setEarly] = useState(false);
  if (feedback?.attempt !== undefined && feedback.attempt !== attempt) {
    setAttempt(feedback.attempt);
    setEdited(false);
    if (feedback.status === "wrong") {
      setCode("");
      setReset(reset + 1);
    }
  }
  const wrong = feedback?.status === "wrong" && !edited && !busy;
  const error = early
    ? t(
        six
          ? "web.account.security.code.tooShort"
          : "web.account.security.code.empty",
      )
    : wrong
      ? t("web.account.security.code.wrongSetup")
      : !busy && !edited
        ? feedback?.message
        : undefined;

  useLayoutEffect(() => {
    if (!native)
      node.current
        ?.querySelector<HTMLInputElement>("input[name=code]")
        ?.focus({ preventScroll: true });
  }, [native, reset]);

  useLayoutEffect(() => {
    if (queued.current === undefined) return;
    const next = queued.current;
    queued.current = undefined;
    if (next === code && !busy) node.current?.requestSubmit();
  }, [busy, code]);

  function edit(next: string) {
    setCode(next);
    if (native) onNativeEdit(next);
    setEdited(true);
    setEarly(false);
  }

  const label = t("web.account.security.code.label");
  const describedBy = [progressId, id, error ? errorId : undefined]
    .filter(Boolean)
    .join(" ");
  return (
    <form
      id={form}
      ref={node}
      action={controls?.action}
      className={styles.setupStep}
      noValidate
      aria-busy={busy || undefined}
      onSubmit={(event) => {
        const value = new FormData(event.currentTarget).get("code");
        const typed = typeof value === "string" ? value.trim() : "";
        if (busy || !typed || (six && typed.length !== 6)) {
          event.preventDefault();
          if (!busy) setEarly(true);
        } else {
          onAccepted();
          if (controls) controls.onSubmit?.(event);
          else {
            event.preventDefault();
            onVerify(typed);
          }
        }
      }}
    >
      {controls?.hidden}
      <p id={id}>
        {t("web.account.security.setup.codeLead", { brand: t("brand") })}
      </p>
      {six ? (
        <OtpInput
          name="code"
          variant="setup"
          autoComplete="one-time-code"
          aria-label={label}
          aria-describedby={describedBy}
          aria-invalid={early || wrong || undefined}
          value={code}
          readOnly={busy}
          status={busy ? "verifying" : wrong ? "wrong" : "idle"}
          hideFeedback
          onValueChange={edit}
          onValueCommit={(next) => {
            queued.current = next;
          }}
        />
      ) : (
        <AccountTextField
          name="code"
          label={label}
          autoComplete="one-time-code"
          aria-describedby={describedBy}
          invalid={early || wrong}
          hint={setup.codeRule}
          value={code}
          readOnly={busy}
          onChange={edit}
        />
      )}
      {error && (
        <p
          id={errorId}
          key={reset}
          className={styles.setupError}
          role="alert"
          dir="auto"
        >
          {error}
        </p>
      )}
    </form>
  );
}
