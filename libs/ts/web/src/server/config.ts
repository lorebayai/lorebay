import "server-only";

import { z } from "zod";

import type { Bases } from "../host";

const httpUrl = z
  .url({ protocol: /^https?$/ })
  .refine((value) => /^https?:\/\/[^/?#@\\\s]+(?:\/[^?#\\\s]*)?$/i.test(value))
  .transform((value) => new URL(value));
const loopback = new Set(["localhost", "127.0.0.1", "[::1]"]);
const base = httpUrl
  .refine((url) => url.protocol === "https:" || loopback.has(url.hostname))
  .transform((url) => url.origin + url.pathname.replace(/\/+$/, ""));
const origin = z
  .string()
  .regex(/^https?:\/\/[^/?#@\\\s]+\/?$/i)
  .pipe(httpUrl)
  .transform((url) => url.origin);

const actionsKey = z.string().min(1);
// Bounded by what a browser timer can hold.
const seconds = (fallback: number) =>
  z
    .string()
    .regex(/^\d+$/)
    .transform(Number)
    .pipe(z.int().positive().max(86_400))
    .default(fallback);
const environment = z.object({
  WEB__BASES__WEB: base,
  WEB__BASES__API: base,
  WEB__BASES__MCP: base,
  WEB__BASES__PREVIEWS: base.optional(),
  WEB__API__URL: origin,
  WEB__API__PASSWORD_TIMEOUT_MS: z
    .string()
    .regex(/^\d+$/)
    .transform(Number)
    .pipe(z.int().positive())
    .default(15_000),
  WEB__PROXY__TRUSTED_HOPS: z
    .string()
    .regex(/^\d+$/)
    .transform(Number)
    .pipe(z.int().nonnegative()),
  NEXT_SERVER_ACTIONS_ENCRYPTION_KEY: actionsKey.optional(),
  WEB__CONNECT__CHECK_INTERVAL_SECONDS: seconds(3),
  WEB__CONNECT__CHECK_DURATION_SECONDS: seconds(900),
  WEB__DELETED_NOTICE__LIFETIME_SECONDS: seconds(60),
  // Browsers cap persistent cookies at 400 days.
  WEB__LANGUAGE_COOKIE__LIFETIME_SECONDS: z
    .string()
    .regex(/^\d+$/)
    .transform(Number)
    .pipe(z.int().positive().max(34_560_000))
    .default(31_536_000),
  // Offers the test language `qaa`; only tests set it.
  WEB__LOCALE__FIXTURE: z.stringbool().optional(),
  NODE_ENV: z.string().optional(),
});
const production = environment.extend({
  NEXT_SERVER_ACTIONS_ENCRYPTION_KEY: actionsKey,
});

/** Server configuration shared across requests in this process. */
export interface Config {
  readonly bases: Bases;
  readonly api: {
    readonly url: string;
    readonly passwordTimeoutMs: number;
  };
  readonly proxy: { readonly trustedHops: number };
  /** How often, and for how long, a page looks for a tool to connect. */
  readonly connect: {
    readonly checkIntervalSeconds: number;
    readonly checkDurationSeconds: number;
  };
  /** How long a one-time deletion notice cookie stays valid before it expires. */
  readonly deletedNotice: { readonly lifetimeSeconds: number };
  /** How long the signed-out language cookie stays valid, capped at 400 days. */
  readonly languageCookie: { readonly lifetimeSeconds: number };
  readonly actionsKey: string;
  readonly development: boolean;
  readonly localeFixture: boolean;
}

let config: Config | undefined;

/** Loads configuration on first use and reports invalid variables by name. */
export function getConfig(): Config {
  if (config) return config;

  const env = process.env;
  const schema = env.NODE_ENV === "production" ? production : environment;
  const parsed = schema.safeParse(env);
  if (!parsed.success) {
    const names = new Set(
      parsed.error.issues.map(({ path }) => path.join(".")),
    );
    throw new Error(
      `Invalid web configuration: ${Array.from(names).join(", ")}`,
    );
  }

  const values = parsed.data;
  if (
    values.WEB__CONNECT__CHECK_DURATION_SECONDS <
    values.WEB__CONNECT__CHECK_INTERVAL_SECONDS
  )
    throw new Error(
      "Invalid web configuration: WEB__CONNECT__CHECK_DURATION_SECONDS",
    );
  config = Object.freeze({
    bases: Object.freeze({
      web: values.WEB__BASES__WEB,
      api: values.WEB__BASES__API,
      mcp: values.WEB__BASES__MCP,
      previews: values.WEB__BASES__PREVIEWS,
    }),
    api: Object.freeze({
      url: values.WEB__API__URL,
      passwordTimeoutMs: values.WEB__API__PASSWORD_TIMEOUT_MS,
    }),
    proxy: Object.freeze({ trustedHops: values.WEB__PROXY__TRUSTED_HOPS }),
    connect: Object.freeze({
      checkIntervalSeconds: values.WEB__CONNECT__CHECK_INTERVAL_SECONDS,
      checkDurationSeconds: values.WEB__CONNECT__CHECK_DURATION_SECONDS,
    }),
    deletedNotice: Object.freeze({
      lifetimeSeconds: values.WEB__DELETED_NOTICE__LIFETIME_SECONDS,
    }),
    languageCookie: Object.freeze({
      lifetimeSeconds: values.WEB__LANGUAGE_COOKIE__LIFETIME_SECONDS,
    }),
    actionsKey: values.NEXT_SERVER_ACTIONS_ENCRYPTION_KEY ?? "",
    development: values.NODE_ENV === "development",
    localeFixture: values.WEB__LOCALE__FIXTURE ?? false,
  });
  return config;
}
