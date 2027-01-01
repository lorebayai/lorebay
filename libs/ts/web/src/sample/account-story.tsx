"use client";
import { Button } from "@lorebay/ui/button";
import { Plus } from "lucide-react";
import { SettingsStorySection } from "./settings";

import { useMedia } from "@lorebay/ui/goal-live-road";
import { settingsCompactViewport } from "../shell/settings-frame";
import { useSecondStepLock } from "../views/account/accounts/use-second-step-lock";

import {
  storyAppearance,
  storyCredentials,
  storyOrganizations,
  storySecurity,
  storySecurityMethods,
  storySpaceMemberships,
  type StoryAppearance,
} from "./story-account";
import { languageOptions } from "../language-options";
import { LanguageForm } from "../views/account/accounts/appearance/language-form";
import { LanguageMenu } from "../views/account/accounts/appearance/language-menu";
import { LanguageSlotContext } from "../views/account/accounts/language-slot";
import { scaleStoryRootText } from "./story-appearance";

import {
  AppearanceView,
  type AppearancePreferences,
} from "../views/account/accounts/appearance/appearance-view";
import { DeletedAccountView } from "../views/account/accounts/sign-in/deleted-account-view";
import {
  SaveBackupCodesView,
  SecondStepView,
  type SecondStepViewProps,
} from "../views/account/accounts/sign-in/second-step-view";
import { SecurityView } from "../views/account/accounts/sign-in-and-security/security-view";
import {
  securityMethodKey,
  type BrowserSession,
  type CodeFeedback,
  type SecurityChange,
  type SecurityDialog,
  type SecuritySubmission,
} from "../views/account/accounts/sign-in-and-security/security-model";
import { TokensView } from "../views/account/accounts/tokens/tokens-view";
import {
  tokenDraftPolicy,
  tokenReach,
  type TokenAccess,
  type TokenDialog,
  type TokenDraft,
  type TokenRecord,
  type TokenNamespace,
} from "../views/account/accounts/tokens/token-model";

import { AuthenticatorSetupView } from "../views/account/accounts/sign-in-and-security/security-dialogs";
import { world } from "@lorebay/ui/story-data";
import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import {
  accountLinks,
  accountProviders,
  authenticatorCodeRule,
  accountPageState,
  accountTokens,
  accountTerminals,
  appearanceFor,
  browsersFor,
  expiredSetup,
  initialSecurityDialogs,
  lockedAuthenticator,
  longAccountEmail,
  previewCode,
  previewWrongCode,
  previewBackup,
  previewFirstCodes,
  previewRotatedCodes,
  previewToken,
  securityMethods,
  setupData,
  tokenDraftFor,
  tokenPolicyChanged,
  tokenRefusal,
  tokenNamespaces,
  weeklyReport,
  wrongAuthenticator,
} from "./account";

import {
  useMountedSettingsStoryFrame,
  SettingsStoryDestination,
  useSettingsStoryNavigation,
} from "./settings";
import styles from "./account-story.module.css";

function useAccountStory(state: string) {
  const [ready, setReady] = useState(false);
  const [singleKeyShortcuts, onSingleKeyShortcutsChange] = useState(true);
  const { navigate, destination, onBack, scope, openRecord, recordPage } =
    useSettingsStoryNavigation();
  const restore = useCallback(() => {
    setReady(true);
  }, []);
  const { frame, mountedFrame } = useMountedSettingsStoryFrame(
    undefined,
    {
      onNavigate: navigate,
      singleKeyShortcuts,
      onSingleKeyShortcutsChange,
    },
    scope,
    openRecord,
  );
  return {
    frame,
    mountedFrame,
    scope,
    recordPage,
    openRecord,
    sideState: ready ? undefined : accountPageState(state),
    restore,
    destination,
    clearDestination: onBack,
  };
}

type Args = { state: string };

export function AccountStoryPhone({ children }: { children: ReactNode }) {
  return (
    <div className={styles.phoneCanvas}>
      <div className={styles.phone}>{children}</div>
    </div>
  );
}

export function AccountStoryNumberKeys() {
  const keyboard = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const viewport = window.visualViewport;
    const element = keyboard.current;
    if (!viewport || !element) return;
    const height = Object.getOwnPropertyDescriptor(viewport, "height");
    Object.defineProperty(viewport, "height", {
      configurable: true,
      get: () => window.innerHeight - element.offsetHeight,
    });
    const resize = () => viewport.dispatchEvent(new Event("resize"));
    const frame = requestAnimationFrame(resize);
    return () => {
      cancelAnimationFrame(frame);
      if (height) Object.defineProperty(viewport, "height", height);
      else Reflect.deleteProperty(viewport, "height");
      resize();
    };
  }, []);
  return (
    <div className={styles.numberKeys} ref={keyboard} aria-hidden="true">
      {["1", "2", "3", "4", "5", "6", "7", "8", "9", "", "0", "⌫"].map(
        (key) => (
          <kbd key={key}>{key}</kbd>
        ),
      )}
    </div>
  );
}

const previews = {
  light: new URL(
    "../views/account/accounts/appearance/inbox-light.jpg",
    import.meta.url,
  ).href,
  dark: new URL(
    "../views/account/accounts/appearance/inbox-dark.jpg",
    import.meta.url,
  ).href,
};

export function AppearanceStory({ state }: Args) {
  const {
    frame,
    mountedFrame,
    scope,
    sideState,
    restore,
    destination,
    clearDestination,
    recordPage,
  } = useAccountStory(state);
  const languageOnly = state === "language-only";
  const showLanguage = languageOnly || state === "language";
  const released = languageOnly
    ? new Set(
        [...mountedFrame.released].filter(
          (surface) => surface !== "appearance",
        ),
      )
    : mountedFrame.released;
  const reader = scope?.signedIn;
  const session = scope?.session;
  const shared = Boolean(reader && session);
  const sharedAppearance = scope?.frame.appearance;
  const [localPreferences, setLocalPreferences] = useState<StoryAppearance>(
    () => ({
      ...appearanceFor(state),
      themeSelected: false,
    }),
  );
  const preferences =
    reader && session
      ? storyAppearance(session, reader)
      : sharedAppearance
        ? { ...localPreferences, theme: sharedAppearance.value }
        : localPreferences;
  const [previous, setPrevious] = useState<StoryAppearance>();
  const [pending, setPending] = useState<StoryAppearance>();
  const [refused, setRefused] = useState(state === "refused-save");
  const previewTheme =
    preferences.themeSelected && !shared && !sharedAppearance
      ? preferences.theme
      : undefined;
  useLayoutEffect(() => {
    if (!previewTheme) return;
    const root = document.documentElement;
    const beforeTheme = root.dataset.theme;
    const scheme = matchMedia("(prefers-color-scheme: dark)");
    const apply = () => {
      root.dataset.theme =
        previewTheme === "system"
          ? scheme.matches
            ? "dark"
            : "light"
          : previewTheme;
    };
    apply();
    if (previewTheme === "system") scheme.addEventListener("change", apply);
    return () => {
      scheme.removeEventListener("change", apply);
      if (beforeTheme) root.dataset.theme = beforeTheme;
      else delete root.dataset.theme;
    };
  }, [previewTheme]);
  const { lessMotion } = preferences;
  useLayoutEffect(() => {
    if (shared) return;
    const root = document.documentElement;
    root.toggleAttribute("data-account-less-motion", lessMotion);
    if (lessMotion || root.hasAttribute("data-storybook-reduced-motion"))
      root.dataset.motion = "reduce";
    else delete root.dataset.motion;
    return () => {
      root.removeAttribute("data-account-less-motion");
      if (root.hasAttribute("data-storybook-reduced-motion"))
        root.dataset.motion = "reduce";
      else delete root.dataset.motion;
    };
  }, [lessMotion, shared]);
  useLayoutEffect(() => {
    if (shared || !preferences.largerText) return;
    return scaleStoryRootText();
  }, [preferences.largerText, shared]);
  function setPreferences(next: StoryAppearance) {
    if (reader && session) {
      session.account.updateAppearance(reader, () => next);
      return;
    }
    if (next.theme !== preferences.theme)
      sharedAppearance?.onValueChange(next.theme);
    setLocalPreferences(next);
  }
  function apply(next: StoryAppearance) {
    if (
      next.theme === preferences.theme &&
      next.themeSelected === preferences.themeSelected &&
      next.lessMotion === preferences.lessMotion &&
      next.largerText === preferences.largerText &&
      next.underlineLinks === preferences.underlineLinks
    )
      return;
    setPrevious(preferences);
    setPreferences(next);
  }
  function update(
    choices: AppearancePreferences,
    selectedTheme = choices.theme !== preferences.theme,
  ) {
    const next = {
      ...choices,
      themeSelected: selectedTheme || preferences.themeSelected,
    };
    if (refused) setPending(next);
    else apply(next);
  }
  const record = recordPage(frame);
  if (record) return record;
  if (destination)
    return (
      <SettingsStoryDestination href={destination} onBack={clearDestination} />
    );
  return (
    <div
      className={styles.appearance}
      data-underline={(!shared && preferences.underlineLinks) || undefined}
    >
      <SettingsStorySection
        guarded
        {...{
          ...mountedFrame,
          released,
          multipleLanguages: showLanguage,
          appearance: {
            value: preferences.theme,
            onValueChange: (theme) => {
              update({ ...preferences, theme }, true);
            },
          },
        }}
        state={sideState}
        screen="appearance"
        title="Appearance"
      >
        {(compact, guard) => (
          <AppearanceView
            compact={compact}
            guardChange={guard}
            frame={{
              ...mountedFrame,
              released,
              appearance: {
                value: preferences.theme,
                onValueChange: (theme) => {
                  update({ ...preferences, theme }, true);
                },
              },
            }}
            state={sideState}
            preferences={preferences}
            languageForm={
              showLanguage && (
                <LanguageForm
                  options={languageOptions(["en", "qaa"])}
                  selected=""
                  action={() => {}}
                />
              )
            }
            previews={previews}
            saveState={refused ? "refused" : previous ? "saved" : undefined}
            onRetry={restore}
            onBack={restore}
            onChange={update}
            onRetrySave={() => {
              setRefused(false);
              if (pending) {
                apply(pending);
                setPending(undefined);
              }
            }}
            onUndo={() => {
              if (!previous) return;
              setPreferences(previous);
              setPrevious(undefined);
            }}
          />
        )}
      </SettingsStorySection>
    </div>
  );
}

export function StoryLanguageProvider({
  enabled = true,
  children,
}: {
  enabled?: boolean;
  children: ReactNode;
}) {
  const [language, setLanguage] = useState("en");
  const languageSlot = enabled ? (
    <LanguageMenu
      options={languageOptions(["en", "qaa"])}
      selected={language}
      onSelect={setLanguage}
    />
  ) : null;
  return (
    <LanguageSlotContext.Provider value={languageSlot}>
      {children}
    </LanguageSlotContext.Provider>
  );
}

export function DeletedStory({ state }: Args) {
  const [outcome, setOutcome] = useState(state);
  let view;
  if (outcome === "loading") view = <DeletedAccountView state="loading" />;
  else if (outcome === "offline")
    view = (
      <DeletedAccountView
        state="offline"
        onRetry={() => {
          setOutcome("default");
        }}
      />
    );
  else if (outcome === "not-found" || outcome === "no-access")
    view = (
      <DeletedAccountView
        state={outcome === "not-found" ? "unknown" : "no-access"}
        onBack={() => {
          setOutcome("default");
        }}
      />
    );
  else if (outcome === "other-browser")
    view = (
      <DeletedAccountView
        state="other-browser"
        onContinue={() => {
          setOutcome("continued");
        }}
      />
    );
  else if (outcome === "sign-up")
    view = (
      <SettingsStoryDestination
        href={accountLinks.signUp}
        title="Create a new account"
        onBack={() => {
          setOutcome("default");
        }}
      />
    );
  else {
    const signUp = {
      signUpHref: accountLinks.signUp,
      onSignUp: () => {
        setOutcome("sign-up");
      },
    };
    const organizations =
      outcome === "many-orgs"
        ? [world.org.name, world.worstCase.org.name]
        : outcome === "no-orgs"
          ? []
          : [world.org.name];
    view =
      outcome === "continued" ? (
        <DeletedAccountView state="signed-out" {...signUp} />
      ) : (
        <DeletedAccountView
          state="deleted"
          organizations={organizations}
          {...signUp}
        />
      );
  }
  return (
    <StoryLanguageProvider enabled={outcome !== "no-language"}>
      {view}
    </StoryLanguageProvider>
  );
}

function initialSecondStep(state: string): SecondStepViewProps["verification"] {
  switch (state) {
    case "loading":
    case "offline":
    case "no-access":
      return { kind: state };
    case "not-found":
      return { kind: "unknown" };
    case "wrong-code":
    case "invalid-backup":
      return { kind: "wrong" };
    case "locked-no-time":
      return { kind: "locked" };
    case "locked":
      return { kind: "locked", retryTime: "2:45 PM" };
    case "lost-phone":
      return { kind: "lost-phone" };
    case "verifying":
      return { kind: "checking" };
    case "refused-save":
      return { kind: "refused" };
    default:
      return { kind: "ready" };
  }
}

export function SecondStepStory({ state }: Args) {
  const phone = useMedia(settingsCompactViewport);
  const [verification, setVerification] = useState(() =>
    initialSecondStep(state),
  );
  const [recovery, setRecovery] = useState(state === "setup-unlocked");
  const [receipt, setReceipt] = useState(false);
  const [setup, setSetup] = useState(
    state === "setup-unlocked" ? expiredSetup : setupData,
  );
  const lock =
    setup.verification?.status === "locked" ? setup.verification : undefined;
  useSecondStepLock(lock?.retryAt, lock, (expired) => {
    setSetup((current) =>
      current.verification === expired
        ? { ...current, verification: undefined }
        : current,
    );
  });
  const [destination, setDestination] = useState<string>();
  const attempts = useRef(verification.kind === "wrong" ? 1 : 0);
  const href =
    state === "from-link"
      ? accountLinks.goals
      : state === "fresh-sign-in"
        ? accountLinks.newToken
        : accountLinks.home;
  if (destination)
    return (
      <SettingsStoryDestination
        href={destination}
        onBack={() => {
          setDestination(undefined);
        }}
      />
    );
  if (receipt)
    return (
      <SaveBackupCodesView
        codes={previewFirstCodes}
        nextHref={href}
        onContinue={() => {
          setDestination(href);
        }}
      />
    );
  if (recovery) {
    return (
      <AuthenticatorSetupView
        setup={setup}
        phone={phone}
        recovery
        backHref={accountLinks.signIn}
        onClose={() => {
          setDestination(accountLinks.signIn);
        }}
        onVerify={(code) => {
          if (code === previewCode) setReceipt(true);
          else {
            const attempt = ++attempts.current;
            setSetup((current) => ({
              ...current,
              verification: { status: "wrong", attempt },
            }));
          }
        }}
      />
    );
  }
  return (
    <SecondStepView
      verification={verification}
      entry={{ returnTo: href }}
      initialMethod={
        ["backup-code", "invalid-backup", "last-backup"].includes(state)
          ? "backup"
          : "authenticator"
      }
      initialCode={
        state === "wrong-code"
          ? previewWrongCode
          : state === "invalid-backup"
            ? "demo-oops"
            : state === "verifying"
              ? previewCode
              : undefined
      }
      lastBackupCode={state === "last-backup"}
      onBack={() => {
        if (verification.kind === "locked") setDestination(accountLinks.signIn);
        else setVerification({ kind: "ready" });
      }}
      authenticatorFormat="six-digits"
      codeRules={{
        authenticator: authenticatorCodeRule,
        backup: "Enter one of your saved backup codes.",
      }}
      onRetry={() => {
        setVerification({ kind: "ready" });
      }}
      onEdit={() => {
        if (verification.kind === "wrong" || verification.kind === "refused")
          setVerification({ kind: "ready" });
      }}
      onVerify={(method, code, entry) => {
        if (state === "immediate-refusal" && code !== previewCode) {
          setVerification({ kind: "refused" });
          return;
        }
        setVerification({ kind: "checking" });
        setTimeout(() => {
          if (code === (method === "backup" ? previewBackup : previewCode)) {
            if (method === "backup") setRecovery(true);
            else setDestination(entry?.returnTo ?? accountLinks.home);
          } else {
            attempts.current += 1;
            setVerification(
              attempts.current === 6
                ? { kind: "locked", retryTime: "2:45 PM" }
                : { kind: "wrong" },
            );
          }
        }, 280);
      }}
    />
  );
}

function verificationFeedback(code: string, tries: number): CodeFeedback {
  return tries >= 6
    ? {
        status: "locked",
        retryTime: "9:58 AM",
        message: lockedAuthenticator,
        attempt: tries,
      }
    : {
        value: code,
        status: "wrong",
        message: wrongAuthenticator,
        attempt: tries,
      };
}
const recoveredFeedback = "Authenticator set up.";

export function SecurityStory({
  state,
  confirmedEmail,
}: Args & { confirmedEmail?: string }) {
  const phone = useMedia(settingsCompactViewport);
  const {
    frame,
    mountedFrame,
    scope,
    sideState,
    restore,
    destination,
    clearDestination,
    recordPage,
  } = useAccountStory(state === "sessions-loading" ? "loading" : state);
  const [receiptOffline, setReceiptOffline] = useState(false);
  useEffect(() => {
    if (state !== "backup-continuity") return;
    const disconnect = () => {
      setReceiptOffline(true);
    };
    const reconnect = () => {
      setReceiptOffline(false);
    };
    window.addEventListener("offline", disconnect);
    window.addEventListener("online", reconnect);
    return () => {
      window.removeEventListener("offline", disconnect);
      window.removeEventListener("online", reconnect);
    };
  }, [state]);
  useEffect(() => {
    if (state === "sessions-loading" && sideState === "loading") {
      const timer = setTimeout(restore, 400);
      return () => {
        clearTimeout(timer);
      };
    }
  }, [restore, sideState, state]);
  const email =
    confirmedEmail ??
    (state === "worst-case" ? longAccountEmail : frame.viewer.email);
  const backupIssue = useRef(0);
  const reader = scope?.signedIn;
  const session = scope?.session;
  const security =
    reader && session ? storySecurity(session, reader) : undefined;
  const [localMethods, setMethods] = useState(() =>
    securityMethods(state, email),
  );
  const methods = security
    ? storySecurityMethods(security, email)
    : localMethods;
  const [localBrowsers, setBrowsers] = useState<readonly BrowserSession[]>(() =>
    browsersFor(state),
  );
  const browsers = security?.browsers ?? localBrowsers;
  const [localAuthenticator, setAuthenticator] = useState<
    Parameters<typeof SecurityView>[0]["authenticator"]
  >(() => {
    if (state === "setup-complete")
      return { since: "Jan 1", backupCodesLeft: 10 };
    if (
      state === "recovered" ||
      state === "recovered-last" ||
      state === "backup-codes" ||
      state === "setup-done" ||
      state === "replacement-codes" ||
      state === "backup-continuity"
    )
      return {
        since: "today",
        backupCodesLeft:
          state === "recovered-last" ? 0 : state === "recovered" ? 7 : 10,
      };
    if (
      [
        "on",
        "remove",
        "remove-required",
        "new-codes",
        "fresh-sign-in",
        "fresh-locked",
      ].includes(state)
    )
      return { since: "Nov 19", backupCodesLeft: 8 };
    return undefined;
  });
  const authenticator = security ? security.authenticator : localAuthenticator;
  const [tokenCount, setTokenCount] = useState(() =>
    state === "signed-out" || state === "no-tokens"
      ? 0
      : accountTokens(state).length,
  );
  const [recent, setRecent] = useState(
    state !== "fresh-sign-in" && state !== "session-ended",
  );
  const [feedback, setFeedback] = useState(
    state === "signed-out"
      ? "Signed out everywhere else."
      : state.startsWith("recovered")
        ? recoveredFeedback
        : undefined,
  );
  const [dialog, setDialog] = useState<SecurityDialog | undefined>(() => {
    if (state === "fresh-sign-in")
      return fresh({
        kind: "provider",
        provider: accountProviders.google,
        change: "unlink",
      });
    if (state === "fresh-locked")
      return {
        ...fresh({ kind: "setup" }),
        step: "code",
        verification: verificationFeedback(previewCode, 6),
      };
    if (state === "session-ended") return fresh({ kind: "setup" });
    return initialSecurityDialogs[
      state === "backup-continuity" ? "backup-codes" : state
    ];
  });
  const setupLock =
    dialog?.kind === "setup" && dialog.setup.verification?.status === "locked"
      ? dialog.setup.verification
      : undefined;
  useSecondStepLock(setupLock?.retryAt, setupLock, (expired) => {
    setDialog((current) =>
      current?.kind === "setup" && current.setup.verification === expired
        ? { ...current, setup: { ...current.setup, verification: undefined } }
        : current,
    );
  });
  const [recovery, setRecovery] = useState(
    state === "recover" || state === "recover-last",
  );
  const [recoveryReceipt, setRecoveryReceipt] = useState(false);
  const [setup, setSetup] = useState(setupData);
  const tries = useRef(
    state === "wrong-code" ? 1 : state === "locked-code" ? 6 : 0,
  );

  function fresh(
    change: SecurityChange,
  ): Extract<SecurityDialog, { kind: "fresh" }> {
    let summary: string;
    switch (change.kind) {
      case "setup":
        summary = "Set up two-step sign-in";
        break;
      case "password":
        summary = change.isNew ? "Set a password" : "Change password";
        break;
      case "provider":
        summary =
          change.change === "link"
            ? `Link ${change.provider.name}`
            : `Unlink ${change.provider.name} (${email})`;
        break;
      case "sign-out":
        summary = "Sign out everywhere else";
        break;
      case "sign-out-browser":
        summary = `Sign out ${change.session.name}`;
        break;
      case "remove":
        summary = "Remove two-step sign-in";
        break;
      case "new":
        summary = "Make new backup codes";
        break;
    }
    return {
      kind: "fresh",
      change,
      summary,
      ended: state === "session-ended",
      step: "method",
      methods: methods
        .filter(({ value }) => value)
        .map(({ method, value }) => ({
          method,
          address: method.kind === "password" ? email : (value ?? email),
        })),
    };
  }

  function open(change: SecurityChange, authenticated = recent) {
    tries.current = 0;
    if (!authenticated) {
      setDialog(fresh(change));
      return;
    }
    if (change.kind === "setup") setDialog({ kind: "setup", setup: setupData });
    else if (change.kind === "provider")
      setDialog({
        ...change,
        address: methods.find(
          ({ method }) =>
            securityMethodKey(method) === `provider:${change.provider.id}`,
        )?.value,
      });
    else if (change.kind === "new" || change.kind === "remove")
      setDialog({ kind: change.kind, codeRule: authenticatorCodeRule });
    else if (change.kind === "sign-out") setDialog({ kind: "sign-out" });
    else if (change.kind === "sign-out-browser")
      setDialog({ kind: "sign-out-browser", session: change.session });
    else if ("isNew" in change) setDialog(change);
  }
  function finish(message: string) {
    setFeedback(message);
    setDialog(undefined);
  }
  function currentBrowser(items: readonly BrowserSession[]) {
    return items.filter(({ current }) => current);
  }
  function updateAuthenticator(
    update: (current: typeof authenticator) => typeof authenticator,
    endOtherBrowsers = false,
  ) {
    if (reader && session) {
      session.account.updateSecurity(reader, (current) => ({
        ...current,
        authenticator: update(current.authenticator),
        browsers: endOtherBrowsers
          ? currentBrowser(current.browsers)
          : current.browsers,
      }));
    } else {
      setAuthenticator(update);
      if (endOtherBrowsers) setBrowsers(currentBrowser);
    }
  }
  function submit(action: SecuritySubmission) {
    if (!dialog) return;
    switch (action.kind) {
      case "setup":
      case "remove":
      case "new":
      case "fresh-code": {
        if (action.code !== previewCode) {
          tries.current += 1;
          const verification = verificationFeedback(action.code, tries.current);
          if (dialog.kind === "setup")
            setDialog({ ...dialog, setup: { ...dialog.setup, verification } });
          else if (
            dialog.kind === "remove" ||
            dialog.kind === "new" ||
            dialog.kind === "fresh"
          )
            setDialog({ ...dialog, verification });
          return;
        }
        switch (action.kind) {
          case "setup":
            if (
              dialog.kind === "setup" &&
              dialog.setup.backupCodesOffered === false
            ) {
              updateAuthenticator(
                () => ({
                  since: "today",
                  backupCodesLeft: 0,
                  backupCodesOffered: false,
                }),
                true,
              );
              setDialog({ kind: "setup-done" });
              return;
            }
            updateAuthenticator(
              () => ({ since: "today", backupCodesLeft: 10 }),
              true,
            );
            backupIssue.current += 1;
            setDialog({
              kind: "backup",
              stage: "authenticator-setup",
              codes: {
                id: String(backupIssue.current),
                values: previewFirstCodes,
              },
            });
            return;
          case "remove":
            updateAuthenticator(() => undefined);
            finish("Two-step sign-in is off. A security email is on its way.");
            return;
          case "new":
            updateAuthenticator(
              (current) => current && { ...current, backupCodesLeft: 10 },
            );
            backupIssue.current += 1;
            setDialog({
              kind: "backup",
              codes: {
                id: String(backupIssue.current),
                values: previewRotatedCodes,
              },
            });
            return;
          case "fresh-code":
            if (dialog.kind === "fresh") {
              setRecent(true);
              open(dialog.change, true);
            }
        }
        return;
      }
      case "backup-saved":
        if (dialog.kind === "backup" && dialog.codes.id === action.id) {
          if (dialog.stage === "authenticator-setup")
            setDialog({ kind: "setup-done" });
          else finish("A security email is on its way.");
        }
        return;
      case "setup-done":
        setDialog(undefined);
        return;
      case "sign-out":
        if (reader && session) session.account.signOutOtherSessions(reader);
        else {
          setBrowsers(currentBrowser);
          setTokenCount(0);
        }
        finish("Signed out everywhere else.");
        return;
      case "sign-out-browser":
        setBrowsers((items) => items.filter((item) => item.id !== action.id));
        finish("Browser signed out.");
        return;
      case "password": {
        if (dialog.kind !== "password") return;
        const error =
          action.password.length < 8
            ? "Use at least 8 characters."
            : action.password === "rowanfield-preview"
              ? "Choose a password you don’t use here already."
              : undefined;
        if (error) {
          setDialog({ ...dialog, error });
          return;
        }
        if (reader && session) {
          session.account.updateSecurity(reader, (current) => ({
            ...current,
            password: "today",
            browsers: currentBrowser(current.browsers),
          }));
        } else {
          setMethods((values) =>
            values.map((entry) =>
              entry.method.kind === "password"
                ? { ...entry, value: "today", change: "change" }
                : entry.blockedReason
                  ? { ...entry, blockedReason: undefined, change: "unlink" }
                  : entry,
            ),
          );
          setBrowsers(currentBrowser);
        }
        finish("Password saved. A security email is on its way.");
        return;
      }
      case "provider": {
        if (action.provider !== "google" && action.provider !== "github")
          return;
        const provider = action.provider;
        const linked = action.change === "link";
        if (reader && session) {
          if (
            methods.find(
              ({ method }) =>
                securityMethodKey(method) === `provider:${action.provider}`,
            )?.change !== action.change
          )
            return;
          session.account.updateSecurity(reader, (current) => {
            if (
              !linked &&
              !current.password &&
              !(action.provider === "google" ? current.github : current.google)
            )
              return current;
            return {
              ...current,
              [provider]: linked,
              browsers:
                !linked && action.provider === "google"
                  ? current.browsers.filter(
                      ({ id, current }) => current || id !== "firefox",
                    )
                  : current.browsers,
            };
          });
        } else {
          const next = methods.map((entry) =>
            securityMethodKey(entry.method) === `provider:${action.provider}`
              ? {
                  ...entry,
                  value: linked ? email : undefined,
                  change: linked ? ("unlink" as const) : ("link" as const),
                }
              : entry,
          );
          const available = next.filter(({ value }) => value).length;
          setMethods(
            next.map((entry) => {
              if (entry.method.kind === "password" || !entry.value)
                return entry;
              return available === 1
                ? {
                    ...entry,
                    change: undefined,
                    blockedReason: "You can't unlink your only way to sign in.",
                  }
                : { ...entry, change: "unlink", blockedReason: undefined };
            }),
          );
          if (!linked && action.provider === "google")
            setBrowsers((items) => items.filter(({ id }) => id !== "firefox"));
        }
        finish(
          `${accountProviders[provider].name} ${linked ? "is linked" : "was unlinked"}. A security email is on its way.`,
        );
        return;
      }
      case "fresh-password":
      case "fresh-provider": {
        if (dialog.kind !== "fresh" || dialog.step !== "method") return;
        const key =
          action.kind === "fresh-password"
            ? "password"
            : `provider:${action.provider}`;
        const method = dialog.methods.find(
          ({ method }) => securityMethodKey(method) === key,
        )?.method;
        if (!method) return;
        if (action.kind === "fresh-password" && action.password.length < 8) {
          setDialog({
            ...dialog,
            error: { method, message: "That email and password don’t match." },
          });
          return;
        }
        if (authenticator) {
          setDialog({ ...dialog, step: "code" });
          return;
        }
        setRecent(true);
        open(dialog.change, true);
      }
    }
  }
  const record = recordPage(frame);
  if (record) return record;
  if (destination)
    return (
      <SettingsStoryDestination href={destination} onBack={clearDestination} />
    );
  if (recoveryReceipt)
    return (
      <SaveBackupCodesView
        codes={previewFirstCodes}
        nextHref={accountLinks.home}
        onContinue={() => {
          setRecoveryReceipt(false);
          frame.onNavigate(accountLinks.home);
        }}
      />
    );
  if (recovery) {
    return (
      <AuthenticatorSetupView
        setup={setup}
        phone={phone}
        recovery
        onClose={() => {
          frame.onNavigate(accountLinks.signIn);
        }}
        backHref={accountLinks.signIn}
        onVerify={(code) => {
          if (code === previewCode) {
            setRecovery(false);
            setRecoveryReceipt(true);
            updateAuthenticator(
              () => ({
                since: "today",
                backupCodesLeft: state === "recover-last" ? 0 : 7,
              }),
              true,
            );
            setFeedback(recoveredFeedback);
          } else {
            tries.current += 1;
            setSetup((value) => ({
              ...value,
              verification: verificationFeedback(code, tries.current),
            }));
          }
        }}
      />
    );
  }
  return (
    <SettingsStorySection
      guarded
      {...(confirmedEmail
        ? {
            ...mountedFrame,
            viewer: { ...mountedFrame.viewer, email: confirmedEmail },
          }
        : mountedFrame)}
      state={receiptOffline ? "offline" : sideState}
      screen="sign-in-and-security"
      title="Sign-in & security"
    >
      {(compact, guard) => (
        <SecurityView
          compact={compact}
          guardChange={guard}
          frame={
            confirmedEmail
              ? {
                  ...mountedFrame,
                  viewer: { ...mountedFrame.viewer, email: confirmedEmail },
                }
              : mountedFrame
          }
          state={receiptOffline ? "offline" : sideState}
          section={state.startsWith("sessions") ? "sessions" : undefined}
          onRetry={restore}
          onBack={restore}
          methods={methods}
          browsers={browsers}
          supportsSecondStep
          authenticator={authenticator}
          requiredBy={state === "required" ? world.org.name : undefined}
          affectedOrganizations={
            state === "remove-required"
              ? [world.org.name, "Northstar Studio"]
              : undefined
          }
          tokenCount={
            reader && session
              ? storyCredentials(session, reader).filter(
                  ({ record }) =>
                    record.kind === "token" &&
                    (record.state === "active" || record.state === "expiring"),
                ).length
              : tokenCount
          }
          dialog={dialog}
          feedback={feedback}
          onOpen={open}
          onClose={() => {
            setDialog(undefined);
          }}
          onSubmit={submit}
        />
      )}
    </SettingsStorySection>
  );
}

function accessLabel(scope: TokenAccess) {
  return scope === "read" ? "Read" : "Read and write";
}

function tokenSecret(token: Extract<TokenRecord, { kind: "token" }>) {
  return {
    id: token.id,
    name: token.name,
    organization: tokenReach(token),
    scope: accessLabel(token.scope),
    expires: token.expiry.label,
    value: previewToken,
  };
}

function startingTokenDialog(state: string): TokenDialog | undefined {
  const draft = tokenDraftFor(state);
  if (state.startsWith("fresh-policy-")) {
    return {
      kind: "fresh",
      draft: {
        ...draft,
        space: state === "fresh-policy-space" ? "ops" : draft.space,
        scope: state === "fresh-policy-scope" ? "write" : draft.scope,
      },
    };
  }
  switch (state) {
    case "fresh-sign-in":
    case "fresh-sign-in-no-code":
      return {
        kind: "fresh",
        draft,
        needsSecondStep: state === "fresh-sign-in",
      };
    case "second-step":
      return { kind: "verify", draft, codeRule: authenticatorCodeRule };
    case "new-token":
    case "admin-ok":
    case "org-viewer":
    case "space-viewer":
    case "max-expiry":
    case "refused":
    case "org-rule-changed":
      return {
        kind: "create",
        draft,
        error:
          state === "refused"
            ? tokenRefusal
            : state === "org-rule-changed"
              ? tokenPolicyChanged
              : undefined,
      };
    case "revoke":
    case "sign-out":
      return { kind: "end" };
    case "reference":
      return { kind: "reference" };
    case "shown-once":
      return { kind: "receipt", secret: tokenSecret(weeklyReport) };
    default:
      return undefined;
  }
}

function tokenSelection(state: string) {
  if (["revoke", "detail", "expiring", "org-rule-refuses"].includes(state))
    return "ci-export";
  if (["held", "stopped"].includes(state)) return "ops-digest";
  if (["terminal", "sign-out"].includes(state)) return "work-laptop";
  if (["waiting", "approved", "declined"].includes(state)) return "backfill";
  return undefined;
}

export function TokensStory({ state }: Args) {
  const {
    frame,
    mountedFrame,
    scope,
    sideState,
    restore,
    destination,
    clearDestination,
    recordPage,
  } = useAccountStory(state);
  const signedIn = scope?.signedIn;
  const session = scope?.session;
  const credentials =
    signedIn && session ? storyCredentials(session, signedIn) : undefined;
  const [localTokens, setTokens] = useState(() => accountTokens(state));
  const [localTerminals, setTerminals] = useState(() =>
    accountTerminals.filter(
      ({ id }) =>
        state !== "nothing-yet" &&
        (state !== "signed-out" || id !== "work-laptop"),
    ),
  );
  const tokens = credentials
    ? credentials.flatMap(({ record }) =>
        record.kind === "token" ? [record] : [],
      )
    : localTokens;
  const terminals = credentials
    ? credentials.flatMap(({ record }) =>
        record.kind === "terminal" ? [record] : [],
      )
    : localTerminals;
  const [selectedId, setSelectedId] = useState(() => tokenSelection(state));
  const [dialog, setDialog] = useState(() => startingTokenDialog(state));
  const [query, setQuery] = useState(state === "no-match" ? "yearbook" : "");
  const [feedback, setFeedback] = useState(
    state === "revoked"
      ? "ci-export revoked."
      : state === "signed-out"
        ? "work-laptop signed out."
        : undefined,
  );
  const [fresh, setFresh] = useState(
    state !== "fresh-sign-in" &&
      state !== "fresh-sign-in-no-code" &&
      state !== "second-step" &&
      !state.startsWith("fresh-policy-"),
  );
  const sequence = useRef(0);
  const templates = tokenNamespaces(state);
  const personalTemplate = templates[0];
  const namespaces =
    signedIn && session && personalTemplate
      ? [
          { ...personalTemplate, id: signedIn.personal, spaces: [] },
          ...storyOrganizations(session, signedIn).flatMap(
            (organization): TokenNamespace[] => {
              const template = templates.find(
                ({ id }) => id === organization.id,
              );
              if (!template) return [];
              return [
                {
                  ...template,
                  spaces: storySpaceMemberships(session, signedIn).map(
                    ({ id, name, access }) => ({
                      id,
                      name,
                      readOnlyReason:
                        access.role === "Viewer"
                          ? `You're a Viewer in ${name}, so a token there can only read.`
                          : access.availability !== "ready"
                            ? `${name} is read-only.`
                            : undefined,
                    }),
                  ),
                },
              ];
            },
          ),
        ]
      : templates.flatMap((namespace) => {
          if (namespace.id !== world.org.slug) return [namespace];
          switch (state) {
            case "fresh-policy-namespace":
              return [];
            case "fresh-policy-space":
              return [
                {
                  ...namespace,
                  spaces: namespace.spaces.filter(({ id }) => id !== "ops"),
                },
              ];
            case "fresh-policy-scope":
              return [
                {
                  ...namespace,
                  readOnlyReason: "Tokens can only read in Rowanfield.",
                },
              ];
            case "fresh-policy-expiry":
              return [
                {
                  ...namespace,
                  expiries: namespace.expiries.filter(({ id }) => id !== "30"),
                },
              ];
            default:
              return [namespace];
          }
        });
  const committedSecondStep =
    signedIn &&
    session &&
    (signedIn.authMethod || session.account.security.has(signedIn.access.id))
      ? Boolean(storySecurity(session, signedIn).authenticator)
      : undefined;
  const activeDialog =
    dialog?.kind === "fresh" && committedSecondStep !== undefined
      ? { ...dialog, needsSecondStep: committedSecondStep }
      : dialog?.kind === "verify" && committedSecondStep === false
        ? { kind: "fresh" as const, draft: dialog.draft }
        : dialog;
  function create(draft: TokenDraft) {
    const { namespace, space, expiry, allowed } = tokenDraftPolicy(
      draft,
      namespaces,
    );
    if (!allowed || !namespace || !expiry) {
      setDialog({ kind: "create", draft });
      return;
    }
    const token: Extract<TokenRecord, { kind: "token" }> = {
      ...weeklyReport,
      id: signedIn
        ? `created-${crypto.randomUUID()}`
        : `created-${String(++sequence.current)}`,
      name: draft.name,
      namespace: namespace.name,
      space: space?.name,
      scope: draft.scope,
      expiry: { date: expiry.date, label: expiry.dateLabel },
      state: namespace.requiresApproval ? "waiting" : "active",
      reason: namespace.requiresApproval
        ? `waiting for a ${namespace.name} admin`
        : undefined,
    };
    if (session && signedIn) {
      session.account.updateCredentials(signedIn, (list) => [
        ...list,
        { record: token, namespaceId: namespace.id, spaceId: space?.id },
      ]);
    } else setTokens((list) => [...list, token]);
    setDialog({ kind: "receipt", secret: tokenSecret(token) });
    setFeedback(undefined);
    setQuery("");
  }
  const record = recordPage(frame);
  if (record) return record;
  if (destination)
    return (
      <SettingsStoryDestination href={destination} onBack={clearDestination} />
    );
  return (
    <SettingsStorySection
      guarded
      {...mountedFrame}
      state={sideState}
      screen="tokens"
      title="Tokens"
      count={tokens.length}
      headerAction={
        sideState !== "offline" && tokens.length > 0 ? (
          <Button
            size="page-action"
            variant={activeDialog ? "secondary" : "primary"}
            leadingIcon={Plus}
            onClick={() => {
              setDialog({
                kind: "create",
                draft: {
                  ...tokenDraftFor(state),
                  ...(signedIn && {
                    namespace:
                      namespaces.find(({ id }) => id === frame.namespace.id)
                        ?.id ??
                      namespaces[0]?.id ??
                      signedIn.personal,
                  }),
                  name: "",
                },
                needsFreshSignIn: !fresh,
              });
            }}
          >
            New token
          </Button>
        ) : undefined
      }
    >
      {(compact, guard) => (
        <TokensView
          compact={compact}
          guardChange={guard}
          frame={mountedFrame}
          state={sideState}
          hideToolbarAction
          onRetry={restore}
          onBack={restore}
          tokens={tokens}
          terminals={terminals}
          namespaces={namespaces}
          selectedId={selectedId}
          dialog={activeDialog}
          reference={{
            href: accountLinks.tokenReference,
            actorExample: `${frame.viewer.name} via token weekly-report`,
          }}
          search={
            state === "worst-case" || state === "no-match"
              ? { query, onChange: setQuery }
              : undefined
          }
          feedback={feedback}
          onSelect={setSelectedId}
          onOpen={(kind) => {
            setDialog(
              kind === "create"
                ? {
                    kind,
                    draft: {
                      ...tokenDraftFor(state),
                      ...(signedIn && {
                        namespace:
                          namespaces.find(({ id }) => id === frame.namespace.id)
                            ?.id ??
                          namespaces[0]?.id ??
                          signedIn.personal,
                      }),
                      name: "",
                    },
                    needsFreshSignIn: !fresh,
                  }
                : { kind },
            );
          }}
          onClose={() => {
            setDialog(
              dialog?.kind === "fresh" || dialog?.kind === "verify"
                ? {
                    kind: "create",
                    draft: dialog.draft,
                    needsFreshSignIn: !fresh,
                  }
                : undefined,
            );
          }}
          onSubmit={(draft) => {
            if (fresh) create(draft);
            else
              setDialog({
                kind: "fresh",
                draft,
                needsSecondStep:
                  committedSecondStep ?? state !== "fresh-sign-in-no-code",
              });
          }}
          onFreshSignIn={(draft, code) => {
            if (
              activeDialog?.kind !== "fresh" &&
              activeDialog?.kind !== "verify"
            )
              return;
            if (!tokenDraftPolicy(draft, namespaces).allowed) {
              setDialog({ kind: "create", draft, needsFreshSignIn: !fresh });
              return;
            }
            if (
              activeDialog.kind === "fresh" &&
              "needsSecondStep" in activeDialog &&
              activeDialog.needsSecondStep
            ) {
              setDialog({
                kind: "verify",
                draft,
                codeRule: authenticatorCodeRule,
              });
              return;
            }
            if (activeDialog.kind === "verify" && code !== previewCode) {
              setDialog({ ...activeDialog, error: wrongAuthenticator });
              return;
            }
            setFresh(true);
            create(draft);
          }}
          onEnd={(id, kind) => {
            if (kind === "token") {
              const token = tokens.find((item) => item.id === id);
              if (session && signedIn)
                session.account.updateCredentials(signedIn, (list) =>
                  list.filter(({ record }) => record.id !== id),
                );
              else setTokens((list) => list.filter((item) => item.id !== id));
              setFeedback(`${token?.name ?? id} revoked.`);
            } else {
              const terminal = terminals.find((item) => item.id === id);
              if (session && signedIn)
                session.account.updateCredentials(signedIn, (list) =>
                  list.filter(({ record }) => record.id !== id),
                );
              else
                setTerminals((list) => list.filter((item) => item.id !== id));
              setFeedback(`${terminal?.name ?? id} signed out.`);
            }
            setSelectedId(undefined);
            setDialog(undefined);
          }}
          onDismissSecret={(id) => {
            if (dialog?.kind === "receipt" && dialog.secret.id === id)
              setDialog(undefined);
          }}
        />
      )}
    </SettingsStorySection>
  );
}
