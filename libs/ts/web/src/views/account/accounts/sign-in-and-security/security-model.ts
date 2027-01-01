import type { Translate } from "@lorebay/ui/messages";
import type { SignInMethod } from "@lorebay/ui/provider-mark";
import type { OnceBackupCodes } from "@lorebay/ui/secret-once-field";
import type { AccountProvider } from "../sign-up/account-parts";

export type SecurityMethod = {
  key?: string;
  method: SignInMethod;
  value?: string;
  set?: boolean;
  change?: "set" | "change" | "link" | "unlink";
  blockedReason?: string;
};

export type BrowserSession = {
  id: string;
  name: string;
  lastSignIn: string;
  /** Short day label shown in closed session rows; exact `lastSignIn` opens on request. */
  lastSignInShort?: string;
  current?: boolean;
  mobile?: boolean;
  live?: boolean;
};

export type CodeFeedback = {
  value?: string;
  status?: "verifying" | "wrong" | "locked" | "other";
  message?: string;
  retryAt?: string;
  retryTime?: string;
  attempt?: number | object;
};

export type AuthenticatorSetup = {
  key: string;
  qrPayload?: string;
  codeRule?: string;
  /** Uses the six-cell code input only when the account store enforces six digits. */
  codeFormat?: "six-digits";
  authenticatorHref?: string;
  backupCodesOffered?: boolean;
  initialStep?: "code";
  initialManual?: boolean;
  verification?: CodeFeedback;
};

export type SecurityChange =
  | { kind: "setup" }
  | { kind: "password"; isNew: boolean }
  | { kind: "provider"; change: "link" | "unlink"; provider: AccountProvider }
  | { kind: "remove" | "new" | "sign-out" }
  | { kind: "sign-out-browser"; session: BrowserSession };

export type SecurityDialog =
  | { kind: "setup"; setup: AuthenticatorSetup; busy?: boolean }
  | { kind: "setup-done" }
  | { kind: "backup"; codes: OnceBackupCodes; stage?: "authenticator-setup" }
  | {
      kind: "remove" | "new";
      codeRule?: string;
      verification?: CodeFeedback;
      /** A change went unanswered, so keeping things as they were can't be offered. */
      unconfirmed?: boolean;
    }
  | { kind: "sign-out"; busy?: boolean; error?: string }
  | {
      kind: "sign-out-browser";
      session: BrowserSession;
      busy?: boolean;
      error?: string;
    }
  | {
      kind: "password";
      isNew: boolean;
      initialPassword?: string;
      passwordRule?: string;
      error?: string;
      /** True when the error repeats the built-in minimum rule hint. */
      errorIsRule?: boolean;
      busy?: boolean;
    }
  | {
      kind: "provider";
      change: "link" | "unlink";
      provider: AccountProvider;
      address?: string;
      refused?: boolean;
    }
  | {
      kind: "fresh";
      change: SecurityChange;
      summary: string;
      ended?: boolean;
      step: "method" | "code";
      codeRule?: string;
      methods: readonly { method: SignInMethod; address: string }[];
      verification?: CodeFeedback;
      error?: { method: SignInMethod; message: string };
    };

export type SecuritySubmission =
  | { kind: "setup" | "remove" | "new" | "fresh-code"; code: string }
  | { kind: "setup-done" }
  | { kind: "backup-saved"; id: string }
  | { kind: "sign-out" }
  | { kind: "sign-out-browser"; id: string }
  | { kind: "password"; password: string }
  | { kind: "provider"; change: "link" | "unlink"; provider: string }
  | { kind: "fresh-password"; password: string }
  | { kind: "fresh-provider"; provider: string };

export function securityMethodLabel(
  method: SignInMethod,
  t: Translate,
): string {
  return method.kind === "password"
    ? t("web.account.security.method.emailAndPassword")
    : method.provider.name;
}

export function securityMethodKey(method: SignInMethod): string {
  return method.kind === "password"
    ? "password"
    : `provider:${method.provider.id}`;
}
