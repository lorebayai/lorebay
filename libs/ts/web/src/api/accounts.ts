import { z } from "zod";

import { vendor } from "./decision-review";
import type { Endpoint } from "./endpoint";
import { spaceRole } from "./space-members";

const profile = z.object({
  id: z.string(),
  name: z.string(),
  username: z.string(),
  username_confirmed: z.boolean(),
  email: z.string().nullable(),
  email_change: z
    .object({
      new_address: z.string(),
      confirmed: z.array(z.string()),
      links_sent: z.array(z.string()).optional(),
    })
    .nullable(),
  time_zone: z.string(),
  photo: z.string().nullable(),
  updated_at: z.iso.datetime({ offset: true }),
});
const appearanceChanges = z.object({
  theme: z.enum(["light", "dark", "device"]).optional(),
  motion: z.enum(["device", "less"]).optional(),
  text: z.enum(["standard", "larger"]).optional(),
  underline_links: z.boolean().optional(),
  single_key_shortcuts: z.boolean().optional(),
  time_zone_offered: z.string().nullable().optional(),
});
const appearance = appearanceChanges.extend({
  single_key_shortcuts: z.boolean(),
  language: z.string().nullable(),
  revision: z.number().int().nonnegative(),
});
const done = z.literal("done");
const timestamp = z.iso.datetime({ offset: true });
const session = z.object({
  id: z.string(),
  method: z.string(),
  signed_in_at: timestamp,
  new_device: z.boolean(),
});
const localSession = session.extend({
  access_token: z.string(),
  refresh_token: z.string(),
  expires_at: timestamp,
});
const ended = z.object({
  browsers: z.number().int().nonnegative(),
  cli_sign_ins: z.number().int().nonnegative(),
  tokens: z.number().int().nonnegative(),
});
const named = z.object({ id: z.string(), name: z.string() });
const scoped = named.extend({
  slug: z.string(),
  person_name: z.string().optional(),
});
const email = z.object({ email: z.email() });
const unreported = z.union([z.object({}), z.undefined()]);
const authorization = z.object({
  response_type: z.literal("code"),
  client_id: z.string(),
  redirect_uri: z.string(),
  state: z.string(),
  code_challenge: z.string(),
  code_challenge_method: z.literal("S256"),
  resource: z.string().optional(),
  scope: z.string().optional(),
});
const decision = z.enum(["confirm", "decline"]);

export const getProfile = {
  method: "GET",
  path: "/v1/me/profile",
  input: z.object({}),
  answer: profile,
  surface: "profile",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const changeProfile = {
  method: "PATCH",
  path: "/v1/me/profile",
  input: z.union([
    z.strictObject({ email: z.string() }),
    z.strictObject({
      name: z.string().optional(),
      username: z.string().optional(),
      time_zone: z.string().optional(),
    }),
  ]),
  answer: profile.extend({ outcome: done }),
  surface: "profile",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const getAppearance = {
  method: "GET",
  path: "/v1/me/appearance",
  input: z.object({}),
  answer: appearance,
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const changeAppearance = {
  method: "PATCH",
  path: "/v1/me/appearance",
  input: appearanceChanges.extend({
    language: z.string().nullable().optional(),
    language_detected: z.string().optional(),
  }),
  answer: appearance.extend({ outcome: done }),
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

const sessionLanguageFields = {
  language: z.string().optional(),
  language_detected: z.string().optional(),
};

/** Pass a null token for signed-out flows, or the issued bearer for hosted sign-in. */
export const createSession = {
  method: "POST",
  path: "/v1/me/sessions",
  input: z.discriminatedUnion("method", [
    z.object({
      method: z.literal("password"),
      login: z.string(),
      password: z.string(),
      bot_check: z.string().optional(),
      fresh_challenge: z.string().optional(),
      request_link: z.string().optional(),
      ...sessionLanguageFields,
    }),
    z.object({
      method: z.literal("oidc"),
      provider: z.string(),
      code: z.string(),
      state: z.string(),
      code_verifier: z.string(),
      reauthenticate: z.boolean().optional(),
      fresh_challenge: z.string().optional(),
      ...sessionLanguageFields,
    }),
    z.object({
      method: z.literal("email_link"),
      code: z.string(),
      ...sessionLanguageFields,
    }),
    z.object({
      method: z.literal("recovery"),
      code: z.string(),
      ...sessionLanguageFields,
    }),
    z.object({
      method: z.literal("hosted"),
      provider: z.string().min(1).optional(),
      fresh_challenge: z.string().optional(),
      request_link: z.string().optional(),
      recovery_expires_at: timestamp.optional(),
      ...sessionLanguageFields,
    }),
  ]),
  answer: z.object({
    outcome: done,
    session: session,
    access_token: z.string().optional(),
    refresh_token: z.string().optional(),
    expires_at: timestamp.optional(),
    recovery_reference: z.string().optional(),
    recovery_expires_at: timestamp.optional(),
  }),
  surface: "sign_in",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

const linkedIdentity = z.object({
  id: z.string(),
  provider: z.string(),
  address: z.string(),
  linked_at: timestamp,
});

export const listIdentities = {
  method: "GET",
  path: "/v1/me/identities",
  input: z.object({}),
  answer: z.object({
    password: z.object({ set_at: timestamp.nullable() }).nullable(),
    identities: z.array(linkedIdentity),
  }),
  surface: "sign_in_security",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export type WaysToSignIn = z.output<typeof listIdentities.answer>;

const sessionDevice = z.object({
  browser: z.string().nullable(),
  system: z.string().nullable(),
  last_signed_in_at: z.string(),
  current: z.boolean(),
  session: z.string().nullable(),
  second_step_passed_at: z.string().nullable(),
});

export type SessionDevice = z.infer<typeof sessionDevice>;

export const listSessions = {
  method: "GET",
  path: "/v1/me/sessions",
  input: z.object({
    limit: z.number().int().min(1).max(100).optional(),
    cursor: z.string().optional(),
  }),
  answer: z.object({
    items: z.array(sessionDevice),
    next_cursor: z.string().nullable(),
  }),
  surface: "sign_in_security",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const deleteSession = {
  method: "DELETE",
  path: "/v1/me/sessions/{session}",
  input: z.object({ session: z.string() }),
  answer: z.object({ outcome: done, ended }),
  surface: "sign_in",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const createAccount = {
  method: "POST",
  path: "/v1/me/account",
  input: z.object({
    email: z.string(),
    name: z.string(),
    username: z.string(),
    password: z.string(),
    time_zone: z.string(),
    bot_check: z.string().optional(),
    code: z.string().optional(),
    replaces: z.string().optional(),
  }),
  answer: z.object({
    email: z.string(),
    outcome: done,
    email_confirmation: z.enum(["link_sent", "not_needed"]),
    sign_up: z.string(),
    session: session.optional(),
    access_token: z.string().optional(),
    refresh_token: z.string().optional(),
    expires_at: timestamp.optional(),
  }),
  surface: "sign_up",
  caller: "signed_out",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const createConfirmLink = {
  method: "POST",
  path: "/v1/me/setup-links/{link}/confirm-links",
  input: z.object({ link: z.string() }),
  answer: z.object({ outcome: done }),
  surface: "sign_in",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const acceptUsername = {
  method: "POST",
  path: "/v1/me/username/accept",
  input: z.object({ username: z.string() }),
  answer: z.object({
    outcome: done,
    account: profile.extend({ username_confirmed: z.literal(true) }),
  }),
  surface: "sign_in",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

/** Pass a null token when using a setup link while signed out. */
export const changePassword = {
  method: "PATCH",
  path: "/v1/me/password",
  input: z.object({
    password: z.string(),
    code: z.string().optional(),
    recovery_reference: z.string().optional(),
  }),
  answer: z.object({
    outcome: done,
    ended,
    session: localSession.optional(),
  }),
  surface: "recovery",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const setupLinkSpace = z.object({
  id: z.string(),
  name: z.string(),
  slug: z.string().optional(),
  role: spaceRole,
});

export const getSetupLink = {
  method: "GET",
  path: "/v1/me/setup-links/by-code",
  input: z.object({ code: z.string() }),
  answer: z.object({
    id: z.string(),
    revision: z.number().int().nonnegative(),
    expires_at: timestamp,
    names_address: z.boolean(),
    name: z.string().optional(),
    username: z.string().optional(),
    tenant: scoped,
    role: z.enum(["admin", "member"]),
    spaces: z.array(setupLinkSpace).optional(),
    open_spaces: z.array(setupLinkSpace).optional(),
    acceptance: z
      .enum(["without_code", "with_code", "confirm_link_required"])
      .optional(),
  }),
  surface: "sign_in",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export type SetupLink = z.output<typeof getSetupLink.answer>;

export const verifyBotCheck = {
  method: "POST",
  path: "/v1/me/bot-checks",
  input: z.object({ bot_check: z.string().optional() }),
  answer: z.object({ outcome: done }),
  surface: "sign_in",
  caller: "signed_out",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const recordSignInAttempt = {
  method: "POST",
  path: "/v1/me/sign-in-attempts",
  input: z.object({
    login: z.string().min(1),
    outcome: z.literal("failed").optional(),
  }),
  answer: z.object({ outcome: done }),
  surface: "sign_in",
  caller: "signed_out",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const createRecoveryLink = {
  method: "POST",
  path: "/v1/me/recovery-links",
  input: email.extend({ bot_check: z.string().optional() }),
  answer: unreported,
  surface: "recovery",
  caller: "signed_out",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const getRecoveryLinkState = {
  method: "POST",
  path: "/v1/me/recovery-links/state",
  input: z.object({ code: z.string() }),
  answer: z.discriminatedUnion("state", [
    z.object({
      state: z.literal("live"),
      email: z.string(),
      account_id: z.string(),
    }),
    z.object({ state: z.literal("ended") }),
  ]),
  surface: "recovery",
  caller: "signed_out",
  noIdempotencyKey: true,
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const createSignInLink = {
  method: "POST",
  path: "/v1/me/sign-in-links",
  input: email,
  answer: unreported,
  surface: "sign_in",
  caller: "signed_out",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const resendConfirmation = {
  method: "POST",
  path: "/v1/me/account/confirmation-links",
  input: email,
  answer: unreported,
  surface: "sign_up",
  caller: "signed_out",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

/** Pass a null token when starting a sign-in, and use the session for linking. */
export const startOidc = {
  method: "POST",
  path: "/v1/me/oidc-authorizations",
  input: z.object({
    provider: z.string(),
    next: z.string(),
    reauthenticate: z.boolean().optional(),
  }),
  answer: z.object({
    redirect_to: z.string(),
    state: z.string(),
    code_verifier: z.string(),
  }),
  surface: "social_sign_in",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const confirmEmailChange = {
  method: "POST",
  path: "/v1/me/email-changes/confirm",
  input: z.object({ code: z.string() }),
  answer: z.object({ outcome: done }),
  surface: "profile",
  caller: "signed_out",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

const deviceRequest = z.object({
  device_name: z.string(),
  expires_at: timestamp,
});

export const getDeviceRequest = {
  method: "GET",
  path: "/v1/me/device-requests/{user_code}",
  input: z.object({ user_code: z.string() }),
  answer: z.union([
    deviceRequest.extend({ step: z.object({ question: z.string() }) }),
    deviceRequest.extend({ namespaces: z.array(scoped) }),
  ]),
  surface: "cli_sign_in",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const decideDeviceRequest = {
  method: "POST",
  path: "/v1/me/device-requests/{user_code}",
  input: z.object({
    user_code: z.string(),
    decision,
    namespace: z.string().optional(),
  }),
  answer: z.object({ outcome: done, decision }),
  surface: "cli_sign_in",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const getSignInRequest = {
  method: "GET",
  path: "/v1/me/sign-in-requests/{request}",
  input: z.union([
    authorization.extend({ request: z.literal("authorize") }),
    z.object({ request: z.string().refine((value) => value !== "authorize") }),
  ]),
  answer: z.object({
    kind: z.enum(["first_sign_in", "second_sign_in", "second_agent"]),
    tool: z.object({
      name: z.string(),
      reported_name: z.string().optional(),
      document_host: z.string().optional(),
      redirect_uri: z.string().optional(),
      vendor: z.object({
        code: z.string().nullish(),
        name: z.string(),
        strength: z.enum(["verified", "declared", "self_described"]),
      }),
    }),
    person: named,
    tenant: scoped.nullish(),
    namespaces: z.array(scoped.extend({ read_only: z.boolean() })).optional(),
    read_only: z.boolean(),
    posts: z.boolean(),
    posts_set_by: z.enum(["tool", "person"]).nullish(),
    data_terms: z.string().nullish(),
    sign_in: named.extend({ reported_name: z.string().optional() }).optional(),
    agent: named.extend({ vendor: vendor.optional() }).optional(),
    name: z.string().optional(),
  }),
  surface: "oauth",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const deleteAccount = {
  method: "DELETE",
  path: "/v1/me/account",
  input: z.object({
    confirm: z.string().optional(),
  }),
  answer: z.object({
    outcome: done,
    deletion_started_at: timestamp,
  }),
  surface: "account_deletion",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const deletionRefusalOrg = z.object({
  id: z.string().min(1),
  slug: z.string().min(1),
  name: z.string().min(1),
  only_member: z.boolean().optional(),
});

export const namedDepartureWork = z.object({
  id: z.string(),
  space_id: z.string().nullish(),
  space_slug: z.string().nullish(),
  key: z.string().nullish(),
  title: z.string(),
});

export type NamedDepartureWork = z.output<typeof namedDepartureWork>;

export const namedAgentDeparture = {
  vendor: vendor.nullish(),
  canceled_tasks: z.array(namedDepartureWork).optional(),
  returned_tasks: z.array(namedDepartureWork).optional(),
  released_goals: z.array(namedDepartureWork).optional(),
  withdrawn_requests: z.array(namedDepartureWork).optional(),
};

export const accountDeletionPreviewItem = z.union([
  z
    .object({
      kind: z.literal("namespace"),
      spaces: z.number().int().nonnegative(),
      space_names: z
        .array(z.object({ id: z.string(), slug: z.string(), name: z.string() }))
        .optional(),
      goals: z.number().int().nonnegative(),
      files: z.number().int().nonnegative(),
      agents: z.number().int().nonnegative(),
      tokens: z.number().int().nonnegative(),
    })
    .loose(),
  z
    .object({
      kind: z.literal("org"),
      namespace_id: z.string(),
      name: z.string(),
      slug: z.string().optional(),
      sign_ins: z.number().int().nonnegative(),
      cli_sign_ins: z.number().int().nonnegative().optional(),
      tokens: z.number().int().nonnegative(),
      stays_as_former_member: z.boolean().optional(),
      passing_requests: z
        .array(
          z.object({
            space_id: z.string(),
            space_name: z.string(),
            space_slug: z.string().nullish(),
            count: z.number().int().nonnegative(),
            recipient: z
              .object({
                id: z.string(),
                username: z.string(),
                name: z.string(),
              })
              .nullable(),
          }),
        )
        .optional(),
      withdrawn_requests: z
        .array(
          z.object({
            space_id: z.string().nullable(),
            space_name: z.string().nullable(),
            space_slug: z.string().nullish(),
            count: z.number().int().nonnegative(),
            requests: z.array(namedDepartureWork).optional(),
          }),
        )
        .optional(),
      passing_goals: z
        .array(
          z.object({
            space_id: z.string(),
            space_name: z.string(),
            space_slug: z.string().nullish(),
            goal_id: z.string(),
            key: z.string(),
            title: z.string(),
            recipient: z.object({
              id: z.string(),
              username: z.string(),
              name: z.string(),
            }),
          }),
        )
        .optional(),
      space_owners: z
        .array(
          z.object({
            space_id: z.string(),
            space_name: z.string(),
            space_slug: z.string().nullish(),
            private: z.boolean().optional(),
            gains_access: z.boolean().optional(),
            gaining_owner_ids: z.array(z.string()).optional(),
            owners: z.array(
              z.object({
                id: z.string(),
                username: z.string(),
                name: z.string(),
              }),
            ),
          }),
        )
        .optional(),
      agents: z.array(
        z.object({
          id: z.string(),
          name: z.string(),
          harness: z.string(),
          ...namedAgentDeparture,
          tasks_canceled: z.number().int().nonnegative(),
          planned_tasks_returned: z.number().int().nonnegative(),
          goals_released: z.number().int().nonnegative(),
          requests: z.number().int().nonnegative(),
        }),
      ),
      private_work: z
        .object({
          tasks_canceled: z.number().int().nonnegative(),
          planned_tasks_returned: z.number().int().nonnegative(),
          requests_withdrawn: z.number().int().nonnegative(),
          goals_released: z.number().int().nonnegative(),
          spaces: z.number().int().nonnegative(),
        })
        .nullable()
        .optional(),
    })
    .loose(),
  z
    .object({
      kind: z.literal("host_line"),
      line: z.string(),
    })
    .loose(),
  z
    .object({
      kind: z.literal("host_refusal"),
      code: z.string(),
      sentence: z.string(),
      detail: z.string().optional(),
      members: z.record(z.string(), z.unknown()).optional(),
    })
    .loose(),
]);

export const createSignIn = {
  method: "POST",
  path: "/v1/namespaces/{namespace}/sign-ins",
  input: z.object({
    namespace: z.string(),
    request: z.union([authorization, z.string()]),
    decision: z.enum(["connect", "cancel"]),
    agent: z.string().optional(),
    name: z.string().optional(),
    posts: z.boolean().optional(),
  }),
  answer: z.object({
    outcome: done,
    sign_in: z.object({ id: z.string() }).optional(),
    redirect: z.string().optional(),
  }),
  surface: "oauth",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const tokenGrant = z.enum(["read", "read-write"]);
export const tokenExpiry = z.enum(["7d", "30d", "90d", "365d"]);
export const tokenState = z.enum([
  "active",
  "waiting",
  "held",
  "stopped",
  "revoked",
  "expired",
]);

export type TokenGrant = z.output<typeof tokenGrant>;
export type TokenExpiry = z.output<typeof tokenExpiry>;
export type TokenWireState = z.output<typeof tokenState>;

const personalTokenRecord = z.object({
  id: z.string(),
  name: z.string(),
  space: z.string().nullable(),
  can: tokenGrant,
  created_at: timestamp,
  expires_at: timestamp,
  last_used_at: timestamp,
  state: tokenState,
  reason: z.string().nullable(),
});

const cliSignInRecord = z.object({
  id: z.string(),
  device: z.string(),
  created_at: timestamp,
  last_used_at: timestamp,
});

export type PersonalTokenRecord = z.output<typeof personalTokenRecord>;
export type CliSignInRecord = z.output<typeof cliSignInRecord>;

export const listTokens = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/tokens",
  input: z.object({
    namespace: z.string(),
    limit: z.number().int().min(1).max(100).optional(),
    cursor: z.string().optional(),
  }),
  answer: z.object({
    items: z.array(
      z.discriminatedUnion("kind", [
        personalTokenRecord.extend({
          kind: z.literal("token"),
          current: z.boolean(),
        }),
        cliSignInRecord.extend({
          kind: z.literal("cli_sign_in"),
          current: z.boolean(),
        }),
      ]),
    ),
    next_cursor: z.string().nullable(),
  }),
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const createToken = {
  method: "POST",
  path: "/v1/namespaces/{namespace}/tokens",
  input: z.object({
    namespace: z.string(),
    name: z.string(),
    space: z.string().nullable(),
    can: tokenGrant,
    expires: tokenExpiry,
  }),
  answer: personalTokenRecord.extend({
    outcome: z.enum(["done", "waiting"]),
    secret: z.string().optional(),
    server: z.string(),
  }),
  surface: "tokens",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const revokeToken = {
  method: "POST",
  path: "/v1/namespaces/{namespace}/tokens/{token}/revoke",
  input: z.object({
    namespace: z.string(),
    token: z.string(),
  }),
  answer: personalTokenRecord.extend({ outcome: done }),
  surface: "tokens",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const deleteCliSignIn = {
  method: "DELETE",
  path: "/v1/namespaces/{namespace}/cli-sign-ins/{cli_sign_in}",
  input: z.object({
    namespace: z.string(),
    cli_sign_in: z.string(),
  }),
  answer: cliSignInRecord.extend({ outcome: done }),
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;
