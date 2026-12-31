import { routePath } from "../routes";
import { person, world } from "@lorebay/ui/story-data";
import { useSpaceStorySession } from "./story-session";
import type { StoryAdminGrant } from "./story-account";
import { requiredFixture } from "./required-fixture";
import { accountProviders } from "./account";
import type { SignedInStoryReader } from "./space-story-route";
import { AuthPanelLoading } from "@lorebay/ui/auth-panel";
import { Button } from "@lorebay/ui/button";
import { FocusedPageLoading } from "@lorebay/ui/focused-page";
import { useLayoutEffect, useRef, useState, type ReactNode } from "react";
import {
  CliCodeLapsedView,
  CliCodeView,
  CliNotSignedInView,
  CliSignInView,
  CliSignedInView,
} from "../views/account/accounts/sign-in/cli-sign-in-view";
import { DeletedAccountView } from "../views/account/accounts/sign-in/deleted-account-view";
import {
  ForgotPasswordView,
  RecoveryEmailSentView,
} from "../views/account/accounts/sign-in/forgot-password-view";
import { FreshSignInView } from "../views/account/accounts/sign-in/fresh-sign-in-view";
import {
  NewPasswordView,
  PasswordSavedView,
} from "../views/account/accounts/sign-in/new-password-view";
import {
  SignInView,
  signInNotice,
  type SignInDraft,
  type SignInRefusal,
} from "../views/account/accounts/sign-in/sign-in-view";
import {
  passwordRule,
  type AccountBusy,
} from "../views/account/accounts/sign-up/account-parts";
import {
  ConfirmEmailLinkView,
  EmailChangeConfirmedView,
  SignInConfirmationSentView,
  ExpiredEmailLinkView,
  SignUpEmailSentView,
  type ResendEmail,
} from "../views/account/accounts/sign-up/email-link-view";
import type { AccountEntry } from "../views/account/accounts/sign-up/entry-context";
import {
  SignUpView,
  type SignUpDraft,
} from "../views/account/accounts/sign-up/sign-up-view";
import { SecurityStory, StoryLanguageProvider } from "./account-story";
import {
  WaysInFreshMembers,
  waysInIdentity,
  WaysInPersonalDestination,
  WaysInSpaceDestination,
} from "./ways-in-destination";
import { renderWaysInHandoff } from "./ways-in-handoff";
import {
  waysInAddresses,
  waysInCliCode,
  waysInCliNamespaces,
  waysInEmailError,
  waysInFixture,
  waysInPassword,
  waysInNamespaces,
  type WaysInFixture,
  type WaysInState,
} from "./ways-in";
import styles from "./ways-in-story.module.css";

type WaysInHandoff = {
  kind: "link";
  entry: AccountEntry;
  fixture: WaysInFixture;
  authMethod?: SignedInStoryReader["authMethod"];
  name?: string;
};

type WaysInHandoffActions = {
  signIn: (entry: AccountEntry) => void;
  signUp: (entry: AccountEntry) => void;
  openInbox: () => void;
};

export interface WaysInStoryProps {
  state: WaysInState;

  initialData?: "demo" | "worst";
  initialEntry?: AccountEntry;
  initialName?: string;
  signUpNotice?: ReactNode;
  newAccountNotice?: ReactNode;
  renderHandoff?: (
    handoff: WaysInHandoff,
    actions: WaysInHandoffActions,
  ) => ReactNode;
}

type Destination =
  "inbox" | "personal" | "fresh-target" | "fresh-cancel" | "handoff";
type Screen = WaysInState | Destination;
type Errors = Partial<Record<"name" | "email" | "password" | "code", string>>;
type EmailChangeMail = "email-change-current" | "email-change-new";
type MailKind = "signup" | "sign-in" | "recovery" | EmailChangeMail;
type StoryMail = { kind: MailKind; entry: AccountEntry };
type Outcome = keyof typeof outcomes;

const outcomes = {
  works: "Works",
  slow: "Slow",
  offline: "Offline",
  already: "An existing account",
  allowlist: "Address outside the allowlist",
  provider: "Provider shares no verified email",
  unfinished: "Provider did not finish",
  wrong: "Credentials don't match",
  unconfirmed: "Address still to confirm",
  locked: "Too many tries",
  unknown: "Unknown address",
  expired: "Expired link or code",
  unchanged: "Password unchanged",
} as const;

const accountMethods = { password: true, emailLink: false, passkey: false };

const commonOutcomes = ["works", "slow", "offline"] as const;

const filledStates = new Set<Screen>([
  "sign-up:filled",
  "sign-up:setup",
  "sign-up:allowlist",
  "sign-up:slow",
  "sign-up:offline",
  "sign-up:worst-case",
  "sign-in:wrong",
  "sign-in:uses-google",
  "sign-in:unconfirmed",
  "sign-in:rate",
  "sign-in:slow",
  "sign-in:offline",
  "sign-in:worst-case",
  "sign-in:fresh-slow",
  "sign-in:fresh-offline",
  "forgot-password:slow",
  "forgot-password:offline",
  "forgot-password:worst-case",
  "new-password:slow",
  "new-password:offline",
  "new-password:unchanged",
  "new-password:worst-case",
]);

const recoverySentStates = new Set<Screen>([
  "forgot-password:sent",
  "forgot-password:google-only",
  "forgot-password:unknown",
]);

function initialEntry(state: WaysInState, cast: WaysInFixture): AccountEntry {
  switch (state) {
    case "sign-up:setup":
      return {
        email: cast.email,
        returnTo: routePath("setup_link") + "?code=setup-7k2",
      };
    case "sign-in:link":
      return { returnTo: waysInAddresses.link };
    case "sign-in:cli-auth":
      return { returnTo: waysInAddresses.cli };
    case "sign-up:check-email":
    case "sign-up:already":
    case "sign-up:change":
    case "sign-in:unconfirmed-sent":
    case "forgot-password:sent":
    case "forgot-password:google-only":
    case "forgot-password:unknown":
      return { email: cast.email };
    default:
      return {};
  }
}

function initialErrors(state: WaysInState): Errors {
  switch (state) {
    case "sign-up:errors":
      return {
        name: "Enter your name.",
        email: waysInEmailError("elena@rowanfield"),
        password: passwordRule,
      };
    case "sign-in:errors":
      return { email: waysInEmailError(""), password: "Enter your password." };
    case "forgot-password:errors":
      return { email: waysInEmailError("") };
    case "new-password:weak":
      return { password: passwordRule };
    case "new-password:unchanged":
      return { password: "Choose a password you don't use here already." };
    case "sign-in:cli-code-error":
      return { code: "Enter the code your terminal shows." };
    default:
      return {};
  }
}

function initialRefusal(state: WaysInState): SignInRefusal | undefined {
  switch (state) {
    case "sign-in:wrong":
    case "sign-in:uses-google":
    case "sign-in:fresh-wrong":
      return { kind: "wrong-credentials" };
    case "sign-in:ended":
      return { kind: "ended" };
    case "sign-in:unconfirmed":
      return { kind: "unconfirmed-email" };
    case "sign-in:rate":
      return { kind: "locked", retryTime: "2:45 PM" };
    case "sign-up:provider":
    case "sign-in:provider":
      return { kind: "unverified-email", provider: accountProviders.github };
    case "sign-up:allowlist":
    case "sign-in:allowlist":
      return { kind: "allowlist" };
    case "sign-in:unfinished":
      return { kind: "unfinished" };
    default:
      return undefined;
  }
}

function initialMailbox(
  state: WaysInState,
  cast: WaysInFixture,
  entry: AccountEntry,
): StoryMail[] {
  switch (state) {
    case "sign-up:check-email":
    case "sign-in:unconfirmed-sent":
      return [{ kind: "signup", entry }];
    case "sign-up:already":
      return [{ kind: "sign-in", entry }];
    case "forgot-password:sent":
    case "forgot-password:google-only":
      return [{ kind: "recovery", entry }];
    case "sign-up:email-change":
      return [
        { kind: "email-change-current", entry: { email: cast.email } },
        { kind: "email-change-new", entry: { email: cast.otherEmail } },
      ];
    case "sign-up:email-changed-one":
      return [{ kind: "email-change-new", entry: { email: cast.otherEmail } }];
    default:
      return [];
  }
}

function sameDelivery(left: AccountEntry, right: AccountEntry) {
  return left.email === right.email && left.returnTo === right.returnTo;
}

const formScreens = new Set<Screen>([
  "sign-up:default",
  "sign-up:filled",
  "sign-up:errors",
  "sign-up:provider",
  "sign-up:allowlist",
  "sign-up:change",
  "sign-up:slow",
  "sign-up:offline",
  "sign-up:worst-case",
  "sign-in:default",
  "sign-in:errors",
  "sign-in:wrong",
  "sign-in:ended",
  "sign-in:uses-google",
  "sign-in:unconfirmed",
  "sign-in:rate",
  "sign-in:provider",
  "sign-in:allowlist",
  "sign-in:unfinished",
  "sign-in:link",
  "sign-in:fresh",
  "sign-in:fresh-wrong",
  "sign-in:fresh-offline",
  "sign-in:fresh-slow",
  "sign-in:cli-auth",
  "sign-in:cli-code",
  "sign-in:cli-code-signed-out",
  "sign-in:cli-code-error",
  "sign-in:slow",
  "sign-in:offline",
  "sign-in:worst-case",
  "forgot-password:default",
  "forgot-password:errors",
  "forgot-password:slow",
  "forgot-password:offline",
  "forgot-password:worst-case",
  "new-password:default",
  "new-password:for-account",
  "new-password:switch-account",
  "new-password:weak",
  "new-password:unchanged",
  "new-password:slow",
  "new-password:offline",
  "new-password:worst-case",
]);

const cliConfirmationScreens = new Set<Screen>([
  "sign-in:cli",
  "sign-in:cli-elsewhere",
  "sign-in:cli-offline",
  "sign-in:cli-slow",
  "sign-in:cli-worst-case",
]);

function possibleOutcomes(screen: Screen): readonly Outcome[] {
  if (
    screen === "sign-up:confirm" ||
    screen === "new-password:confirm" ||
    screen === "new-password:confirm-for-account" ||
    screen === "new-password:confirm-switch-account" ||
    screen === "sign-up:email-change" ||
    cliConfirmationScreens.has(screen)
  )
    return [...commonOutcomes, "expired"];
  if (!formScreens.has(screen)) return [];
  if (screen.startsWith("sign-in:cli-code"))
    return [...commonOutcomes, "expired"];
  if (screen.startsWith("sign-in:fresh")) return [...commonOutcomes, "wrong"];
  if (screen.startsWith("sign-in:")) {
    return [
      ...commonOutcomes,
      "wrong",
      "unconfirmed",
      "locked",
      "allowlist",
      "provider",
      "unfinished",
    ];
  }
  if (screen.startsWith("forgot-password:"))
    return [...commonOutcomes, "unknown"];
  if (screen.startsWith("new-password:"))
    return [...commonOutcomes, "expired", "unchanged"];
  return [...commonOutcomes, "already", "allowlist", "provider", "unfinished"];
}

export function WaysInStory({
  state,
  initialData,
  ...props
}: WaysInStoryProps) {
  const [data, setData] = useState<"demo" | "worst">();
  const [reset, setReset] = useState(0);
  const selection =
    data ?? initialData ?? (state.endsWith("worst-case") ? "worst" : "demo");

  return (
    <WaysInScenario
      key={`${state}:${selection}:${String(reset)}`}
      state={state}
      {...props}
      cast={waysInFixture[selection]}
      data={selection}
      onData={setData}
      onReset={() => {
        setReset((value) => value + 1);
      }}
    />
  );
}

function WaysInScenario({
  state,

  initialEntry: entryOverride,
  initialName,
  signUpNotice,
  newAccountNotice,
  renderHandoff,
  cast,
  data,
  onData,
  onReset,
}: WaysInStoryProps & {
  cast: WaysInFixture;
  data: "demo" | "worst";
  onData: (value: "demo" | "worst") => void;
  onReset: () => void;
}) {
  const session = useSpaceStorySession();
  const freshActor = requiredFixture(person("jordan"), "Jordan Ellis");
  const freshTarget = requiredFixture(person("priya"), "Priya Nair");
  const [receipt, setRoleReceipt] = useState<StoryAdminGrant>();
  const start = state;
  const [screen, setScreen] = useState<Screen>(start);
  const [entry, setEntry] = useState(
    () => entryOverride ?? initialEntry(start, cast),
  );
  const [name, setName] = useState(
    initialName ?? (start === "sign-up:change" ? cast.name : undefined),
  );
  const [handoff, setHandoff] = useState<WaysInHandoff["kind"]>("link");
  const [authMethod, setAuthMethod] =
    useState<SignedInStoryReader["authMethod"]>();
  const [requests, setRequests] = useState(0);
  const [busy, setBusy] = useState<AccountBusy | undefined>(
    start.endsWith("slow") ? "submit" : undefined,
  );
  const [waitingPreview, setWaitingPreview] = useState(start.endsWith("slow"));
  const [offline, setOffline] = useState(start.endsWith("offline"));
  const [confirmationEntry, setConfirmationEntry] = useState<AccountEntry>(
    start === "sign-in:unconfirmed" ? { email: cast.email } : {},
  );
  const [errors, setErrors] = useState(() => initialErrors(start));
  const [passwordIsRule, setPasswordIsRule] = useState(
    () => start === "sign-up:errors" || start === "new-password:weak",
  );
  const [refusal, setRefusal] = useState(() => initialRefusal(start));
  const [outcome, setOutcome] = useState<Outcome>("works");
  const [form, setForm] = useState(0);
  const [filled, setFilled] = useState(filledStates.has(start));
  const [mailbox, setMailbox] = useState(() =>
    initialMailbox(start, cast, entry),
  );
  const [resendStatus, setResendStatus] = useState<ResendEmail["status"]>();
  const [namespace, setNamespace] = useState("org");
  const [openedMail, setOpenedMail] = useState<StoryMail | undefined>(
    start === "sign-up:email-change" ? mailbox[0] : undefined,
  );
  const [confirmedEmailChange, setConfirmedEmailChange] = useState<
    EmailChangeMail | undefined
  >(start === "sign-up:email-changed-one" ? "email-change-current" : undefined);
  const [cliCodeFromTerminal, setCliCodeFromTerminal] = useState(
    start === "sign-in:cli-elsewhere" ? waysInCliCode : undefined,
  );
  const [signedInNamespace, setSignedInNamespace] = useState<string>();
  const pending = useRef<number>(undefined);
  const arrival = useRef<HTMLDivElement>(null);
  const previous = useRef<Screen>(start);

  useLayoutEffect(() => {
    if (screen !== previous.current) {
      const heading = arrival.current?.querySelector("h1");
      if (heading) {
        heading.tabIndex = -1;
        heading.focus({ preventScroll: true });
      }
      window.scrollTo({ top: 0 });
      previous.current = screen;
    }
  }, [screen]);

  function go(next: Screen, nextEntry = entry) {
    setScreen(next);
    setEntry(nextEntry);
    setBusy(undefined);
    setWaitingPreview(false);
    setOffline(false);
    setErrors({});
    setPasswordIsRule(false);
    setRefusal(undefined);
    setFilled(false);
    setOutcome("works");
    setResendStatus(undefined);
    setForm((value) => value + 1);
  }

  function run(
    onResult: (result: Outcome) => void,
    action: AccountBusy = "submit",
  ) {
    if (pending.current !== undefined || busy) return;
    setBusy(action);
    setRequests((count) => count + 1);
    setOffline(false);
    setRefusal(undefined);
    const result = outcome;
    pending.current = window.setTimeout(
      () => {
        pending.current = undefined;
        setBusy(undefined);
        setOutcome("works");
        if (result === "offline") {
          setOffline(true);
          return;
        }
        onResult(result === "slow" ? "works" : result);
      },
      result === "slow" ? 3500 : 500,
    );
  }

  function signIn(target: AccountEntry) {
    go("sign-in:default", target);
  }

  function signUp(target: AccountEntry) {
    setName(undefined);
    go("sign-up:default", target);
  }

  function handOff(kind: WaysInHandoff["kind"], target: AccountEntry) {
    setHandoff(kind);
    go("handoff", target);
  }

  function land(target: AccountEntry, otherwise: "inbox" | "personal") {
    if (target.returnTo === waysInAddresses.cli) {
      go(cliCodeFromTerminal ? "sign-in:cli-elsewhere" : "sign-in:cli", target);
      return;
    }
    if (target.returnTo) {
      handOff("link", target);
      return;
    }
    go(otherwise, target);
  }

  function sendMail(kind: MailKind, target: AccountEntry) {
    const item = { kind, entry: { ...target } };
    setMailbox((items) => [
      ...items.filter(
        (mail) => mail.kind !== kind || !sameDelivery(mail.entry, target),
      ),
      item,
    ]);
  }

  function consumeMail(item: StoryMail | undefined) {
    if (item) setMailbox((items) => items.filter((mail) => mail !== item));
    setOpenedMail(undefined);
  }

  function signupReceipt(
    target: AccountEntry,
    submittedName: string,
    known: boolean,
  ) {
    setName(submittedName);
    sendMail(known ? "sign-in" : "signup", target);
    go("sign-up:check-email", target);
  }

  function resumeSignup() {
    setMailbox((items) =>
      items.filter((mail) => {
        const signupMail = mail.kind === "signup" || mail.kind === "sign-in";
        return !signupMail || !sameDelivery(mail.entry, entry);
      }),
    );
    go("sign-up:change");
  }

  function submitSignup(draft: SignUpDraft, target: AccountEntry) {
    if (busy || pending.current !== undefined) return;
    const email = draft.email.trim();
    const submitted: AccountEntry = {
      ...target,
      email,
    };
    const nextErrors = {
      name: draft.name.trim() ? undefined : "Enter your name.",
      email: waysInEmailError(email),
      password: draft.password.length < 8 ? passwordRule : undefined,
    };
    setErrors(nextErrors);
    setPasswordIsRule(draft.password.length < 8);
    if (Object.values(nextErrors).some(Boolean)) return;
    run((result) => {
      if (result === "allowlist") {
        setRefusal({ kind: result });
      } else {
        signupReceipt(submitted, draft.name, result === "already");
      }
    });
  }

  function continueWithProvider(
    providerId: string,
    target: AccountEntry,
    signup = false,
  ) {
    if (providerId !== "google" && providerId !== "github") return;
    const provider = accountProviders[providerId];
    run(
      (result) => {
        switch (result) {
          case "allowlist":
          case "unfinished":
            setRefusal({ kind: result });
            break;
          case "provider":
            setRefusal({ kind: "unverified-email", provider });
            break;
          default:
            setAuthMethod(providerId);
            land(
              { ...target, email: cast.email },
              signup ? "personal" : "inbox",
            );
            break;
        }
      },
      { provider: provider.id },
    );
  }

  function submitSignIn(draft: SignInDraft, target: AccountEntry) {
    if (busy || pending.current !== undefined) return;
    const login = draft.login.trim();
    const nextErrors = {
      email: login
        ? login.includes("@")
          ? waysInEmailError(login)
          : undefined
        : "Enter your email or username.",
      password: draft.password ? undefined : "Enter your password.",
    };
    setErrors(nextErrors);
    if (Object.values(nextErrors).some(Boolean)) return;
    const email = login.includes("@") ? login : person(login)?.email;
    run((result) => {
      switch (result) {
        case "wrong":
          setRefusal({ kind: "wrong-credentials", login });
          break;
        case "unconfirmed":
          setConfirmationEntry({ ...target, email });
          setRefusal({ kind: "unconfirmed-email" });
          break;
        case "locked":
          setRefusal({ kind: "locked", retryTime: "2:45 PM" });
          break;
        default:
          setAuthMethod("password");
          land({ ...target, email }, "inbox");
          break;
      }
    });
  }

  function submitRecovery(target: AccountEntry & { email: string }) {
    if (busy || pending.current !== undefined) return;
    const error = waysInEmailError(target.email);
    setErrors({ email: error });
    if (error) return;
    run((result) => {
      const submitted = { ...target, email: target.email.trim() };
      if (result !== "unknown") sendMail("recovery", submitted);
      go("forgot-password:sent", submitted);
    });
  }

  function submitNewPassword(password: string) {
    if (busy || pending.current !== undefined) return;
    setErrors({ password: password.length < 8 ? passwordRule : undefined });
    setPasswordIsRule(password.length < 8);
    if (password.length < 8) return;
    run((result) => {
      if (result === "unchanged") {
        setErrors({
          password: "Choose a password you don't use here already.",
        });
        setPasswordIsRule(false);
      } else if (result === "expired") {
        expire("new-password:expired");
      } else {
        go("new-password:saved");
      }
    });
  }

  function expire(next: "sign-up:expired" | "new-password:expired") {
    consumeMail(openedMail);
    setName(undefined);
    go(next, { returnTo: entry.returnTo });
  }

  function receiveOffer(kind: "signup" | "recovery" | "email-change") {
    run((result) => {
      if (result === "expired") {
        expire(
          kind === "recovery" ? "new-password:expired" : "sign-up:expired",
        );
        return;
      }
      consumeMail(openedMail);
      if (kind === "recovery") {
        go("new-password:default");
      } else if (kind === "signup") {
        land(entry, "personal");
      } else if (
        openedMail?.kind === "email-change-current" ||
        openedMail?.kind === "email-change-new"
      ) {
        if (confirmedEmailChange && confirmedEmailChange !== openedMail.kind) {
          go("sign-up:email-changed");
        } else {
          setConfirmedEmailChange(openedMail.kind);
          go("sign-up:email-changed-one");
        }
      }
    });
  }

  function openMail(item: StoryMail) {
    setOpenedMail(item);
    switch (item.kind) {
      case "signup":
        go("sign-up:confirm", item.entry);
        break;
      case "sign-in":
        consumeMail(item);
        signIn(item.entry);
        break;
      case "recovery":
        go("new-password:confirm", item.entry);
        break;
      case "email-change-current":
      case "email-change-new":
        go("sign-up:email-change", item.entry);
        break;
    }
  }

  function resend() {
    if (
      pending.current !== undefined ||
      resendStatus === "sending" ||
      resendStatus === "sent"
    )
      return;
    setResendStatus("sending");
    setRequests((count) => count + 1);
    pending.current = window.setTimeout(() => {
      pending.current = undefined;
      setResendStatus("sent");
    }, 700);
  }

  function resendConfirmation() {
    run(() => {
      sendMail("signup", confirmationEntry);
      go("sign-in:unconfirmed-sent", confirmationEntry);
    });
  }

  function freshGrant(): StoryAdminGrant {
    return {
      namespaceId: world.org.slug,
      actorId: freshActor.id,
      targetId: freshTarget.id,
      role: "Admin",
      revision: session.account.roleRevision(world.org.slug, freshTarget.id),
    };
  }

  function completeFreshSignIn(grant: StoryAdminGrant) {
    if (!session.account.grantAdmin(grant)) {
      setErrors({
        password: "This member’s role has changed. Open the member again.",
      });
      return;
    }
    setRoleReceipt(grant);
    go("fresh-target");
  }

  function submitFresh(password: string) {
    setErrors({ password: password ? undefined : "Enter your password." });
    if (password) {
      const grant = freshGrant();
      run((result) => {
        if (result === "wrong") setRefusal({ kind: "wrong-credentials" });
        else completeFreshSignIn(grant);
      });
    }
  }

  function submitCliCode(code: string) {
    const clean = code.replace(/[^a-z0-9]/gi, "").toUpperCase();
    if (clean.length !== 6) {
      setErrors({ code: "Enter the code your terminal shows." });
      return;
    }
    setErrors({});
    run((result) => {
      if (result === "expired" || clean !== waysInCliCode.replace("-", "")) {
        go("sign-in:cli-lapsed");
        return;
      }
      setCliCodeFromTerminal(waysInCliCode);
      if (screen === "sign-in:cli-code-signed-out") {
        signIn({ returnTo: waysInAddresses.cli });
      } else {
        go("sign-in:cli-elsewhere");
      }
    });
  }

  function confirmCli(chosenNamespace: string) {
    run((result) => {
      if (result === "expired") {
        go("sign-in:cli-lapsed");
      } else {
        setSignedInNamespace(chosenNamespace);
        go("sign-in:cli-done");
      }
    });
  }

  const again = { status: resendStatus, onResend: resend };
  const email = entry.email ?? (filled ? cast.email : undefined);
  const password = filled ? waysInPassword : undefined;
  const formKey = String(form);
  const actionOutcomes = possibleOutcomes(screen);
  const terminals = waysInNamespaces(cast);
  const actions: WaysInHandoffActions = {
    signIn,
    signUp,
    openInbox: () => {
      go("inbox");
    },
  };

  function current(): ReactNode {
    if (screen === "handoff") {
      return (
        <HandoffHost
          handoff={{
            kind: handoff,
            entry,
            fixture: cast,
            authMethod,
            name,
          }}
          actions={actions}
          renderHandoff={renderHandoff}
        />
      );
    }
    switch (screen) {
      case "sign-up:email-changed":
        return (
          <SecurityStory state="default" confirmedEmail={cast.otherEmail} />
        );
      case "personal":
        return (
          <WaysInPersonalDestination
            identity={waysInIdentity(cast, entry.email, name, authMethod)}
          />
        );
      case "inbox":
        return (
          <WaysInSpaceDestination
            href={waysInAddresses.inbox}

            identity={
              entry.email || cast === waysInFixture.worst
                ? waysInIdentity(cast, entry.email, name, authMethod)
                : undefined
            }
            onBack={onReset}
          />
        );
      case "fresh-cancel":
      case "fresh-target":
        return (
          <WaysInFreshMembers
            session={session}
            actorId={freshActor.id}
            receipt={screen === "fresh-target" ? receipt : undefined}
          />
        );
      case "sign-up:loading":
        return <AuthPanelLoading label="Loading Sign up…" fields={3} />;
      case "sign-in:loading":
        return <AuthPanelLoading label="Loading Sign in…" />;
      case "forgot-password:loading":
        return (
          <AuthPanelLoading
            label="Loading Forgot password…"
            fields={1}
            providers={false}
          />
        );
      case "new-password:loading":
        return (
          <AuthPanelLoading
            label="Loading New password…"
            fields={1}
            providers={false}
          />
        );
      case "sign-in:cli-loading":
        return (
          <FocusedPageLoading
            label="Loading the CLI sign-in…"
            shape="form"
            formRows={4}
          />
        );
      case "sign-in:fresh-loading":
        return (
          <FocusedPageLoading
            label="Loading Sign in again…"
            shape="form"
            formRows={3}
          />
        );
      case "sign-up:check-email":
      case "sign-up:already":
        return (
          <SignUpEmailSentView
            email={entry.email ?? ""}
            onChangeEmail={resumeSignup}
            resend={again}
          />
        );
      case "sign-in:unconfirmed-sent":
        return (
          <SignInConfirmationSentView
            email={entry.email ?? ""}
            resend={again}
          />
        );
      case "sign-up:expired":
        return (
          <ExpiredEmailLinkView
            onSendNewLink={() => {
              go("sign-up:default");
            }}
          />
        );
      case "new-password:expired":
        return (
          <ExpiredEmailLinkView
            newerEmail
            onSendNewLink={() => {
              go("forgot-password:default");
            }}
          />
        );
      case "sign-up:confirm":
        return (
          <ConfirmEmailLinkView
            kind="sign_up"
            busy={Boolean(busy)}
            offline={offline}
            onConfirm={() => {
              receiveOffer("signup");
            }}
          />
        );
      case "new-password:confirm":
      case "new-password:confirm-for-account":
      case "new-password:confirm-switch-account":
        return (
          <ConfirmEmailLinkView
            kind="recovery"
            accountEmail={
              screen === "new-password:confirm" ? undefined : cast.email
            }
            switchesBrowser={screen === "new-password:confirm-switch-account"}
            busy={Boolean(busy)}
            offline={offline}
            onConfirm={() => {
              receiveOffer("recovery");
            }}
          />
        );
      case "sign-up:email-change":
        return (
          <ConfirmEmailLinkView
            kind="email_change"
            busy={Boolean(busy)}
            offline={offline}
            onConfirm={() => {
              receiveOffer("email-change");
            }}
          />
        );
      case "sign-up:email-changed-one":
        return (
          <EmailChangeConfirmedView
            confirmBoth
            continueHref={routePath("settings_profile")}
            signedIn
          />
        );
      case "new-password:saved":
        return (
          <PasswordSavedView
            action={{
              label: entry.returnTo ? "Open the link" : "Continue",
              onOpen: () => {
                land(entry, "inbox");
              },
            }}
          />
        );
      case "sign-in:deleted":
        return (
          <DeletedAccountView
            onContinue={() => {
              signIn({});
            }}
          />
        );
      case "sign-in:cli-lapsed":
        return <CliCodeLapsedView />;
      case "sign-in:cli-done":
        return (
          <CliSignedInView
            device={cliCodeFromTerminal ? cast.headless : cast.device}
          />
        );
      case "sign-in:cli-step":
        return <WaysInCliStep device={cast.device} email={cast.email} />;
      case "sign-in:cli-code":
      case "sign-in:cli-code-signed-out":
      case "sign-in:cli-code-error":
        return (
          <CliCodeView
            key={formKey}
            initialCode={filled ? waysInCliCode : undefined}
            invalid={Boolean(errors.code)}
            busy={Boolean(busy)}
            offline={offline}
            onSubmit={submitCliCode}
          />
        );
      case "sign-in:cli":
      case "sign-in:cli-elsewhere":
      case "sign-in:cli-offline":
      case "sign-in:cli-slow":
      case "sign-in:cli-worst-case":
        return (
          <CliSignInView
            code={cliCodeFromTerminal ?? waysInCliCode}
            device={
              screen === "sign-in:cli-elsewhere" ? cast.headless : cast.device
            }
            asked="just now"
            email={entry.email ?? cast.email}
            namespace={namespace}
            namespaces={waysInCliNamespaces(cast)}
            busy={Boolean(busy)}
            offline={offline}
            onNamespaceChange={setNamespace}
            onConfirm={confirmCli}
            onCancel={actions.openInbox}
          />
        );
      case "sign-in:fresh":
      case "sign-in:fresh-offline":
      case "sign-in:fresh-slow":
      case "sign-in:fresh-wrong":
        return (
          <FreshSignInView
            key={formKey}
            title={`Sign in again to make ${freshTarget.name} an admin`}
            person={freshActor}
            providers={[accountProviders.google]}
            initialPassword={password}
            error={errors.password}
            notice={refusal && signInNotice(refusal)}
            offline={offline}
            busy={busy}
            onCancel={() => {
              go("fresh-cancel");
            }}
            onSubmit={submitFresh}
            onProvider={(provider) => {
              const grant = freshGrant();
              run(
                (result) => {
                  if (result === "wrong")
                    setRefusal({ kind: "wrong-credentials" });
                  else completeFreshSignIn(grant);
                },
                { provider },
              );
            }}
          />
        );
    }

    if (recoverySentStates.has(screen)) {
      return (
        <RecoveryEmailSentView
          onSignIn={() => {
            signIn(entry);
          }}
          resend={again}
        />
      );
    }
    if (screen.startsWith("sign-up:")) {
      return (
        <SignUpView
          key={formKey}
          signUpNotice={signUpNotice}
          newAccountNotice={newAccountNotice}
          entry={entry}
          providers={Object.values(accountProviders)}
          methods={accountMethods}
          signUp="open"
          setupLink={
            start === "sign-up:setup" ? { addressFor: cast.email } : undefined
          }
          passwordRule={passwordRule}
          passwordHintHidden={passwordIsRule}
          initialDraft={{
            name: filled ? cast.name : name,
            email:
              start === "sign-up:errors" && form === 0
                ? "elena@rowanfield"
                : email,
            password:
              start === "sign-up:errors" && form === 0 ? "ledger" : password,
          }}
          errors={errors}
          refusal={
            refusal?.kind === "allowlist" ||
            refusal?.kind === "unfinished" ||
            refusal?.kind === "unverified-email"
              ? refusal
              : undefined
          }
          busy={busy}
          offline={offline}
          onSignIn={signIn}
          onSubmit={submitSignup}
          onProvider={(provider, target) => {
            continueWithProvider(provider, target, true);
          }}
        />
      );
    }
    if (screen.startsWith("forgot-password:")) {
      return (
        <ForgotPasswordView
          key={formKey}
          entry={{ ...entry, email }}
          error={errors.email}
          busy={Boolean(busy)}
          offline={offline}
          onSignIn={signIn}
          onSubmit={submitRecovery}
        />
      );
    }
    if (screen.startsWith("new-password:")) {
      return (
        <NewPasswordView
          key={formKey}
          accountEmail={
            screen === "new-password:for-account" ||
            screen === "new-password:switch-account" ||
            screen === "new-password:worst-case"
              ? cast.email
              : undefined
          }
          switchesBrowser={
            screen === "new-password:switch-account" ||
            screen === "new-password:worst-case"
          }
          initialPassword={
            screen === "new-password:weak" && !filled ? "ledger" : password
          }
          error={errors.password}
          confirm={{}}
          busy={Boolean(busy)}
          offline={offline}
          onSubmit={submitNewPassword}
        />
      );
    }
    return (
      <SignInView
        key={formKey}
        entry={entry}
        providers={Object.values(accountProviders)}
        newAccountNotice={newAccountNotice}
        methods={accountMethods}
        initialDraft={{ login: email, password }}
        errors={{ login: errors.email, password: errors.password }}
        refusal={refusal}
        busy={busy}
        offline={offline}
        onSubmit={submitSignIn}
        onProvider={continueWithProvider}
        onSignUp={signUp}
        onForgotPassword={(target) => {
          go("forgot-password:default", target);
        }}
        onResendConfirmation={resendConfirmation}
      />
    );
  }

  return (
    <StoryLanguageProvider>
      <div ref={arrival}>{current()}</div>
      <details className={styles.preview}>
        <summary>Preview controls</summary>
        <div className={styles.controls}>
          <label>
            Data
            <select
              value={data}
              onChange={(event) => {
                onData(event.target.value === "worst" ? "worst" : "demo");
              }}
            >
              <option value="demo">Demo data</option>
              <option value="worst">Worst case</option>
            </select>
          </label>
          {actionOutcomes.length > 0 && (
            <label>
              When it&apos;s sent
              <select
                value={outcome}
                onChange={(event) => {
                  const picked = actionOutcomes.find(
                    (option) => option === event.target.value,
                  );
                  if (picked) setOutcome(picked);
                }}
              >
                {actionOutcomes.map((option) => (
                  <option key={option} value={option}>
                    {outcomes[option]}
                  </option>
                ))}
              </select>
            </label>
          )}
          {formScreens.has(screen) && (
            <Button
              size="md"
              onClick={() => {
                setFilled(true);
                setErrors({});
                setForm((value) => value + 1);
              }}
            >
              Fill the form
            </Button>
          )}
          {mailbox
            .filter((item) => item !== openedMail)
            .map((item) => (
              <Button
                key={`${item.kind}:${item.entry.email ?? ""}:${item.entry.returnTo ?? ""}`}
                size="md"
                onClick={() => {
                  openMail(item);
                }}
              >
                {item.kind.startsWith("email-change") && confirmedEmailChange
                  ? "Open the link sent to your other email address"
                  : mailbox.length > 1
                    ? `Open the ${item.kind === "recovery" ? "recovery" : "account"} link for ${item.entry.email ?? ""}`
                    : "Open the link in the email"}
              </Button>
            ))}
          {signedInNamespace && screen === "sign-in:cli-done" && (
            <p>
              Mock terminal: signed in to{" "}
              {
                terminals.find((option) => option.id === signedInNamespace)
                  ?.name
              }
              .
            </p>
          )}
          {waitingPreview && (
            <Button
              size="md"
              onClick={() => {
                setBusy(undefined);
                setWaitingPreview(false);
              }}
            >
              Finish waiting
            </Button>
          )}
          {openedMail?.entry.email && (
            <p>Mock mail to {openedMail.entry.email}</p>
          )}
          {requests > 0 && <p>Mock requests: {requests}</p>}
          <Button size="md" onClick={onReset}>
            Start over
          </Button>
        </div>
      </details>
    </StoryLanguageProvider>
  );
}

function WaysInCliStep({ device, email }: { device: string; email: string }) {
  const [decision, setDecision] = useState<"confirm" | "decline">();
  const step = {
    question: `Confirm starting an export of Quarterly planning from the Lorebay CLI on ${device}? Code ${waysInCliCode}`,
  };
  if (decision === "confirm")
    return <CliSignedInView device={device} freshSignIn />;
  if (decision === "decline") return <CliNotSignedInView step={step} />;
  return (
    <CliSignInView
      code={waysInCliCode}
      device={device}
      email={email}
      step={step}
      namespace=""
      namespaces={[]}
      onNamespaceChange={() => {}}
      onConfirm={() => {
        setDecision("confirm");
      }}
      onCancel={() => {
        setDecision("decline");
      }}
    />
  );
}

function HandoffHost({
  handoff,
  actions,
  renderHandoff,
}: {
  handoff: WaysInHandoff;
  actions: WaysInHandoffActions;
  renderHandoff?: WaysInStoryProps["renderHandoff"];
}) {
  return (
    renderHandoff?.(handoff, actions) ?? renderWaysInHandoff(handoff, actions)
  );
}
