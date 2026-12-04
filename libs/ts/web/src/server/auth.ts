import "server-only";

import type { CookieChanges, SessionCookies } from "./session-cookie";

/** Starts password, email link, or OIDC sign-in with a return path. */
export type SignInForm =
  | {
      method: "password";
      login: string;
      password: string;
      next: string;
      botCheck?: string;
    }
  | { method: "email_link"; email: string; next: string }
  | { method: "oidc"; provider: string; next: string };

/** Carries the provider's callback and the cookies from the browser that started sign-in. */
export interface OidcCallback {
  code: string;
  state: string;
  cookies: SessionCookies;
}

/** Account details and the optional account session a fresh sign-in replaces. */
export interface SignUpForm {
  name: string;
  email: string;
  password: string;
  username: string;
  timeZone: string;
  botCheck?: string;
  replaces?: string;
}

/** Identifies the setup link used to start account creation. */
export interface SetupLinkContext {
  code: string;
}

/** Requests recovery, sets a new password, or confirms an account email link. */
export type RecoveryForm =
  | { step: "request"; email: string; botCheck?: string }
  | { step: "new_password"; password: string }
  | {
      step: "confirm_link";
      code: string;
      kind: "sign_up" | "sign_in" | "recovery" | "email_change";
    };

/** A current authenticator code or a single-use backup code. */
export interface SecondStepCode {
  code: string;
  backup: boolean;
}

/** The first code that verifies a newly set up authenticator. */
export interface SecondStepSetup {
  code: string;
}

/** An account flow's sign-in, next page, or refusal to show on the form. */
export type AuthAnswer =
  | { kind: "signed_in"; changes: CookieChanges; next: string }
  | {
      kind: "next_page";
      page: "second_step" | "username" | "check_email" | "oidc";
      address: string;
      changes?: CookieChanges;
    }
  | { kind: "refused"; code: string; sentence: string; field?: string };

/** The account's second step, its remaining backup codes and unmet namespace rules. */
export interface SecondStepState {
  onSince: Date | null;
  waitingForAuthenticator: boolean;
  backupCodesLeft: number;
  requiredBy: readonly string[];
}

/** Setup details, the new state after a change, or a refusal from the account store. */
export type SecondStepAnswer =
  | { kind: "set_up"; secret: string; uri: string }
  | { kind: "done"; backupCodes?: readonly string[]; state: SecondStepState }
  | { kind: "refused"; code: string; sentence: string };

/** Runs or hands off the browser's account flows as discovery directs. */
export interface WebAuth {
  /** Starts sign-in with the chosen method. */
  signIn(form: SignInForm): Promise<AuthAnswer>;
  /** Exchanges the authorization code in the browser that started OIDC sign-in. */
  exchangeOidcCode(callback: OidcCallback): Promise<AuthAnswer>;
  /** Runs sign-up with the setup link context when present. */
  handOffSignUp(
    form: SignUpForm,
    setupLink?: SetupLinkContext,
  ): Promise<AuthAnswer>;
  /** Handles password recovery and confirmation of account email links. */
  recover(form: RecoveryForm): Promise<AuthAnswer>;
  /** Verifies the second step for the signed-in session. */
  verifySecondStep(code: SecondStepCode): Promise<AuthAnswer>;
  /** Gives the account's current second-step state. */
  readSecondStep(): Promise<SecondStepState>;
  /** Sets up an authenticator and issues backup codes once it is verified. */
  setUpSecondStep(step: SecondStepSetup): Promise<SecondStepAnswer>;
  /** Uses a current code to replace all unused backup codes. */
  newBackupCodes(code: SecondStepCode): Promise<SecondStepAnswer>;
  /** Uses a current code to turn the second step off. */
  turnOffSecondStep(code: SecondStepCode): Promise<SecondStepAnswer>;
  /** Requests session termination and supplies cookie clears even if the request fails. */
  signOut(cookies: SessionCookies): Promise<CookieChanges>;
}
