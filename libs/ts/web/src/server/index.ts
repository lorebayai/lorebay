/** The capability set the server publishes in discovery, by capability name. */
export type Capabilities = Readonly<Record<string, unknown>>;

export interface WebSession {
  readonly accessToken: string;
  readonly expiresAt: Date;
}

/** Keeps the browser's session cookie. */
export interface SessionAdapter {
  /** Resolves to `undefined` when the request carries no session. */
  read(request: Request): Promise<WebSession | undefined>;
  refresh(session: WebSession): Promise<WebSession>;
  clear(): Promise<void>;
}

/** Runs an account flow on the shared page, or hands it off to the host's identity platform. */
export type AuthFlow =
  | {
      readonly kind: "form";
      readonly action: (form: FormData) => Promise<void>;
    }
  | {
      readonly kind: "hand_off";
      readonly start: (next: string) => Promise<string>;
    };

/** Runs or hands off each account flow, as its Flow mode in discovery sets. */
export interface AuthAdapter {
  readonly signIn: AuthFlow;
  readonly signUp: AuthFlow;
  readonly recover: AuthFlow;
  readonly signOut: AuthFlow;
}
