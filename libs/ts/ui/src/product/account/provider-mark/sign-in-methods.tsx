"use client";

import { useTranslations } from "#translator";
import { useContext, useLayoutEffect, useRef, useState } from "react";
import type { SignInProvider } from "../../../blocks/auth/oauth-buttons";
import { SettingsRow } from "../../../patterns/settings-row";
import { Button } from "../../../primitives/button";
import {
  Dialog,
  DialogBackdrop,
  DialogClose,
  DialogContent,
  DialogFooter,
  DialogDescription,
  DialogTitle,
  type DialogProps,
} from "../../../primitives/dialog";
import { Spinner } from "../../../primitives/spinner";
import {
  createToaster,
  LongToastDuration,
  Toast,
  ToastRegion,
  ToastTitle,
} from "../../../primitives/toast";
import {
  ProviderMark,
  signInMethodLabel,
  type SignInMethod,
} from "./provider-mark";
import styles from "./provider-mark.module.css";

export type SignInMethodsState = Readonly<{
  /** Display date of the last password change, or null when no password is set. */
  password: string | null;
  /** Linked account address per provider ID; null or absent when not linked. */
  linked: Readonly<Record<string, string | null>>;
}>;

export type SignInMethodChange =
  | { action: "link"; provider: string; address: null }
  | { action: "unlink"; provider: string; address: string };

export type SignInMethodsProps = {
  providers: readonly SignInProvider[];
  methods: SignInMethodsState;
  /** Whether the caller's sign-in is fresh enough for the change. */
  recentSignIn: boolean;
  /** Human-readable age of the last sign-in, such as "3 h ago". */
  lastSignIn: string;
  variant?: "columns" | "stacked";
  presentation?: DialogProps["presentation"];
  onPassword: () => void;
  /** Resolve true after the selected existing method verifies the current account. */
  onReauthenticate: (
    method: SignInMethod,
    signal: AbortSignal,
  ) => boolean | Promise<boolean>;
  /** Check freshness and method availability on the server and resolve true after updating the methods. */
  onChange: (change: SignInMethodChange) => boolean | Promise<boolean>;
};

type Verification = {
  method: SignInMethod;
  value: string;
  controller: AbortController;
};

type Operation = {
  change: SignInMethodChange;
  phase: "confirm" | "authorized" | "change";
  verification?: Verification;
};

type Confirmation = {
  open: boolean;
  change: SignInMethodChange;
  verification?: Verification;
  error?: boolean;
};

function linkedAddress(methods: SignInMethodsState, provider: string) {
  return Object.hasOwn(methods.linked, provider)
    ? (methods.linked[provider] ?? null)
    : null;
}

function methodValue(methods: SignInMethodsState, method: SignInMethod) {
  return method.kind === "password"
    ? methods.password
    : linkedAddress(methods, method.provider.id);
}

function methodKey(method: SignInMethod) {
  return method.kind === "password"
    ? "password"
    : `provider:${method.provider.id}`;
}

type SignInChoices = Pick<SignInMethodsProps, "methods" | "providers">;

function availableMethods({ methods, providers }: SignInChoices) {
  const available: SignInMethod[] = [];
  if (methods.password !== null) available.push({ kind: "password" });
  for (const provider of providers) {
    if (linkedAddress(methods, provider.id) !== null)
      available.push({ kind: "provider", provider });
  }
  return available;
}

function canChange(
  { methods, providers }: SignInChoices,
  change: SignInMethodChange,
) {
  return (
    providers.some(({ id }) => id === change.provider) &&
    linkedAddress(methods, change.provider) === change.address &&
    (change.action === "link" ||
      availableMethods({ methods, providers }).length > 1)
  );
}

function canContinue(
  choices: SignInChoices,
  { change, verification }: Pick<Operation, "change" | "verification">,
) {
  return (
    canChange(choices, change) &&
    (!verification ||
      (methodValue(choices.methods, verification.method) ===
        verification.value &&
        availableMethods(choices).some(
          (method) => methodKey(method) === methodKey(verification.method),
        )))
  );
}

function canConfirm(
  choices: SignInChoices,
  confirmation: Pick<Operation, "change" | "verification">,
) {
  return (
    availableMethods(choices).length > 0 && canContinue(choices, confirmation)
  );
}

const isolate = (value: string) => `\u2068${value}\u2069`;

export function SignInMethods({
  providers,
  methods,
  recentSignIn,
  lastSignIn,
  variant,
  presentation = "dialog",
  onPassword,
  onReauthenticate,
  onChange,
}: SignInMethodsProps) {
  const t = useTranslations();
  const [confirmation, setConfirmation] = useState<Confirmation | null>(null);
  const [changing, setChanging] = useState<SignInMethodChange | null>(null);
  const longToastDuration = useContext(LongToastDuration);
  const [toaster] = useState(() =>
    createToaster({ duration: longToastDuration }),
  );
  const choices = { methods, providers };
  const latest = useRef({ ...choices, onReauthenticate, onChange });
  const operation = useRef<Operation | null>(null);
  const passwordAction = useRef<HTMLButtonElement>(null);
  const actions = useRef(new Map<string, HTMLButtonElement>());
  const rows = useRef(new Map<string, HTMLDivElement>());
  const focusedActionProvider = useRef<string | null>(null);

  const invalidConfirmation =
    confirmation?.open && !canConfirm(choices, confirmation);
  if (invalidConfirmation) {
    setConfirmation({ ...confirmation, open: false });
  }

  useLayoutEffect(() => {
    const current = { methods, providers, onReauthenticate, onChange };
    latest.current = current;
    const active = operation.current;
    if (active && active.phase !== "change" && !canConfirm(current, active)) {
      operation.current = null;
      active.verification?.controller.abort();
    }
  }, [methods, providers, onReauthenticate, onChange]);

  useLayoutEffect(() => {
    const provider = focusedActionProvider.current;
    focusedActionProvider.current = null;
    if (provider === null || actions.current.has(provider)) return;
    const fallback = rows.current.get(provider) ?? passwordAction.current;
    if (
      fallback &&
      fallback.ownerDocument.activeElement === fallback.ownerDocument.body
    ) {
      fallback.focus({ preventScroll: true });
    }
  });

  useLayoutEffect(
    () => () => {
      const active = operation.current;
      operation.current = null;
      active?.verification?.controller.abort();
      toaster.dismiss();
    },
    [toaster],
  );

  async function changeMethod(active: Operation) {
    if (operation.current !== active || !canContinue(latest.current, active)) {
      return;
    }
    active.phase = "change";
    const { change } = active;
    const name =
      latest.current.providers.find(({ id }) => id === change.provider)?.name ??
      change.provider;
    setChanging(change);
    let changed = false;
    try {
      changed = await latest.current.onChange(change);
    } catch {
      changed = false;
    }
    if (operation.current !== active) return;
    operation.current = null;
    setChanging(null);
    toaster.dismiss();
    if (changed) {
      toaster(
        t(
          change.action === "link"
            ? "ui.account.signInMethods.linkedToast"
            : "ui.account.signInMethods.unlinkedToast",
          { name: isolate(name) },
        ),
        { dismissible: false },
      );
    } else {
      toaster(
        t(
          change.action === "link"
            ? "ui.account.signInMethods.linkErrorToast"
            : "ui.account.signInMethods.unlinkErrorToast",
          { name: isolate(name) },
        ),
        { type: "error" },
      );
    }
  }

  function requestChange(change: SignInMethodChange) {
    if (
      operation.current ||
      !canChange(choices, change) ||
      (!recentSignIn && availableMethods(choices).length === 0)
    )
      return;
    const active: Operation = { change, phase: "confirm" };
    operation.current = active;
    if (recentSignIn) {
      void changeMethod(active);
    } else {
      setConfirmation({ open: true, change });
    }
  }

  function dismissConfirmation() {
    const active = operation.current;
    if (active?.phase === "confirm") {
      operation.current = null;
      active.verification?.controller.abort();
    }
    setConfirmation((current) => current && { ...current, open: false });
  }

  async function verify(method: SignInMethod) {
    const active = operation.current;
    const value = methodValue(latest.current.methods, method);
    if (
      !active ||
      active.phase !== "confirm" ||
      active.verification ||
      value === null
    ) {
      return;
    }
    const verification = { method, value, controller: new AbortController() };
    active.verification = verification;
    setConfirmation({ open: true, change: active.change, verification });
    let verified = false;
    try {
      verified = await latest.current.onReauthenticate(
        method,
        verification.controller.signal,
      );
    } catch {
      verified = false;
    }
    if (operation.current !== active) return;
    if (verified) {
      active.phase = "authorized";
      setConfirmation({ open: false, change: active.change, verification });
    } else {
      active.verification = undefined;
      setConfirmation({ open: true, change: active.change, error: true });
    }
  }

  function finishConfirmation() {
    const active = operation.current;
    setConfirmation((current) => (current?.open ? current : null));
    if (active?.phase === "authorized") void changeMethod(active);
  }

  const passwordLabel =
    methods.password === null
      ? t("ui.account.signInMethods.setPassword")
      : t("ui.account.signInMethods.changePassword");
  const available = availableMethods(choices);

  return (
    <>
      <div className={styles.rows}>
        <SettingsRow
          variant={variant}
          leading={<ProviderMark method={{ kind: "password" }} decorative />}
          label={t("ui.account.signInMethods.password")}
          value={
            methods.password === null
              ? t("ui.account.signInMethods.notSet")
              : t("ui.account.signInMethods.changed", {
                  date: methods.password,
                })
          }
          action={
            <Button ref={passwordAction} onClick={onPassword}>
              {passwordLabel}
            </Button>
          }
        />
        {providers.map((signInProvider) => {
          const { id: provider, name } = signInProvider;
          const address = linkedAddress(methods, provider);
          const busy = changing?.provider === provider;
          const linking = busy && changing.action === "link";
          const actionKind = busy
            ? linking
              ? "linking"
              : "unlinking"
            : address === null
              ? "link"
              : "unlink";
          const actionText = t(
            busy
              ? linking
                ? "ui.account.signInMethods.linking"
                : "ui.account.signInMethods.unlinking"
              : address === null
                ? "ui.account.signInMethods.link"
                : "ui.account.signInMethods.unlink",
          );
          const locked = available.length === 1 && address !== null;

          return (
            <SettingsRow
              key={provider}
              ref={(element) => {
                if (element) rows.current.set(provider, element);
                else rows.current.delete(provider);
              }}
              tabIndex={-1}
              variant={variant}
              leading={
                <ProviderMark
                  method={{ kind: "provider", provider: signInProvider }}
                  decorative
                />
              }
              label={name}
              value={
                busy ? (
                  <span className={styles.waiting} role="status">
                    <Spinner />
                    <span>
                      {t.rich(
                        linking
                          ? "ui.account.signInMethods.waitingLink"
                          : "ui.account.signInMethods.waitingUnlink",
                        {
                          name: () => <bdi>{name}</bdi>,
                        },
                      )}
                    </span>
                  </span>
                ) : (
                  (address ?? t("ui.account.signInMethods.notLinked"))
                )
              }
              {...(locked && !busy
                ? { reason: t("ui.account.signInMethods.onlyWay") }
                : {
                    action: (
                      <Button
                        ref={(element) => {
                          const action = actions.current.get(provider);
                          if (
                            !element &&
                            action &&
                            action.ownerDocument.activeElement === action
                          ) {
                            focusedActionProvider.current = provider;
                          }
                          if (element) actions.current.set(provider, element);
                          else actions.current.delete(provider);
                        }}
                        aria-label={t("ui.account.signInMethods.actionLabel", {
                          action: actionKind,
                          name: isolate(name),
                        })}
                        disabled={
                          changing !== null ||
                          (available.length === 0 && !recentSignIn)
                        }
                        focusableWhenDisabled
                        onClick={() => {
                          requestChange(
                            address === null
                              ? { action: "link", provider, address }
                              : { action: "unlink", provider, address },
                          );
                        }}
                      >
                        {actionText}
                      </Button>
                    ),
                  })}
            />
          );
        })}
      </div>
      <Dialog
        open={confirmation?.open === true && !invalidConfirmation}
        presentation={presentation}
        onOpenChange={(open) => {
          if (!open) dismissConfirmation();
        }}
        onOpenChangeComplete={(open) => {
          if (!open) finishConfirmation();
        }}
      >
        <DialogBackdrop />
        <DialogContent
          className={styles.dialog}
          finalFocus={() => {
            if (!confirmation) return null;
            const { provider } = confirmation.change;
            return (
              actions.current.get(provider) ??
              rows.current.get(provider) ??
              passwordAction.current
            );
          }}
        >
          {confirmation && (
            <>
              <div className={styles.dialogHeader}>
                <DialogTitle className={styles.dialogTitle}>
                  {t.rich("ui.account.signInMethods.dialogTitle", {
                    action: confirmation.change.action,
                    name: () => (
                      <bdi>
                        {providers.find(
                          ({ id }) => id === confirmation.change.provider,
                        )?.name ?? confirmation.change.provider}
                      </bdi>
                    ),
                  })}
                </DialogTitle>
                <DialogDescription className={styles.dialogDescription}>
                  {t("ui.account.signInMethods.dialogDescription", {
                    lastSignIn,
                    action: confirmation.change.action,
                  })}
                </DialogDescription>
              </div>
              <div className={styles.options}>
                {available.map((method) => {
                  const key = methodKey(method);
                  const verifying =
                    confirmation.verification !== undefined &&
                    methodKey(confirmation.verification.method) === key;
                  return (
                    <Button
                      className={styles.option}
                      size="lg"
                      key={key}
                      disabled={confirmation.verification !== undefined}
                      focusableWhenDisabled={verifying}
                      aria-busy={verifying || undefined}
                      onClick={() => void verify(method)}
                    >
                      <span className={styles.optionLabel}>
                        {verifying && <Spinner />}
                        <ProviderMark method={method} decorative />
                        <span>
                          {method.kind === "password"
                            ? t("ui.account.signInMethods.usePassword")
                            : t.rich("ui.account.signInMethods.continueWith", {
                                name: () => (
                                  <bdi>{signInMethodLabel(method, t)}</bdi>
                                ),
                              })}
                        </span>
                      </span>
                    </Button>
                  );
                })}
              </div>
              {confirmation.error && (
                <p className={styles.error} role="alert">
                  {t("ui.account.signInMethods.verifyError")}
                </p>
              )}
              <DialogFooter>
                <DialogClose render={<Button variant="ghost" />}>
                  {t("ui.account.signInMethods.cancel")}
                </DialogClose>
              </DialogFooter>
            </>
          )}
        </DialogContent>
      </Dialog>
      <ToastRegion toaster={toaster} align="center">
        {() => (
          <Toast>
            <ToastTitle />
          </Toast>
        )}
      </ToastRegion>
    </>
  );
}
