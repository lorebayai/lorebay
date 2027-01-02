import "server-only";

import { z, type ZodObject } from "zod";

import type { Bases } from "../host";
import {
  defaultWebSettings,
  MAX_LIST_PAGE,
  type WebSettings,
} from "../web-settings";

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

const wholeNumber = (min: number, max: number, fallback: number) =>
  z
    .string()
    .regex(/^\d+$/)
    .transform(Number)
    .pipe(z.int().min(min).max(max))
    .default(fallback);

const durationUnits = {
  ms: 1,
  s: 1_000,
  m: 60_000,
  h: 3_600_000,
  d: 86_400_000,
} as const;

function parseDurationMs(value: string): number | undefined {
  const match = /^(\d+)(ms|s|m|h|d)$/u.exec(value);
  if (!match) return undefined;
  const amount = Number(match[1]);
  const unit = match[2] as keyof typeof durationUnits;
  const ms = amount * durationUnits[unit];
  return Number.isSafeInteger(ms) ? ms : undefined;
}

const duration = (minMs: number, maxMs: number, fallbackMs: number) =>
  z
    .string()
    .transform((value, ctx) => {
      const ms = parseDurationMs(value);
      if (ms === undefined || ms < minMs || ms > maxMs) {
        ctx.addIssue({ code: "custom" });
        return z.NEVER;
      }
      return ms;
    })
    .default(fallbackMs);

const environment = z.object({
  WEB__BASES__WEB: base,
  WEB__BASES__API: base,
  WEB__BASES__MCP: base,
  WEB__BASES__PREVIEWS: base.optional(),
  WEB__API__URL: origin,
  // Wait for JSON API calls that pass no timeout; streams follow the request signal.
  WEB__API__TIMEOUT: duration(1_000, 300_000, 10_000),
  // Wait for password saves alone; independent of WEB__API__TIMEOUT.
  WEB__API__PASSWORD_TIMEOUT_MS: z
    .string()
    .regex(/^\d+$/)
    .transform(Number)
    .pipe(z.int().positive())
    .default(15_000),
  // Outlasts the server's 25s report wait and ends before its default 30s request timeout.
  WEB__API__UPLOAD_REPORT_TIMEOUT: duration(25_001, 29_999, 27_000),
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
  WEB__LISTS__ROWS: wholeNumber(
    1,
    MAX_LIST_PAGE,
    defaultWebSettings.lists.rows,
  ),
  WEB__LISTS__CARDS: wholeNumber(
    1,
    MAX_LIST_PAGE,
    defaultWebSettings.lists.cards,
  ),
  WEB__LISTS__KNOWLEDGE_ROWS: wholeNumber(
    1,
    MAX_LIST_PAGE,
    defaultWebSettings.lists.knowledgeRows,
  ),
  WEB__LISTS__LARGE_ROWS: wholeNumber(
    1,
    MAX_LIST_PAGE,
    defaultWebSettings.lists.largeRows,
  ),
  WEB__LISTS__AUDIT_ROWS: wholeNumber(
    1,
    MAX_LIST_PAGE,
    defaultWebSettings.lists.auditRows,
  ),
  WEB__LISTS__SPACES_AT_ONCE: wholeNumber(
    1,
    MAX_LIST_PAGE,
    defaultWebSettings.lists.spacesAtOnce,
  ),
  WEB__LISTS__PREVIEW_READS_AT_ONCE: wholeNumber(
    1,
    MAX_LIST_PAGE,
    defaultWebSettings.lists.previewReadsAtOnce,
  ),
  WEB__LISTS__SEARCH_AFTER: wholeNumber(
    1,
    MAX_LIST_PAGE,
    defaultWebSettings.lists.searchAfter,
  ),
  WEB__LISTS__RECENT_VISITS: wholeNumber(
    1,
    MAX_LIST_PAGE,
    defaultWebSettings.lists.recentVisits,
  ),
  WEB__LIVE__RECONNECT_FIRST: duration(
    100,
    3_600_000,
    defaultWebSettings.live.reconnectFirstMs,
  ),
  WEB__LIVE__RECONNECT_LONGEST: duration(
    100,
    3_600_000,
    defaultWebSettings.live.reconnectLongestMs,
  ),
  // At least 1s so no hint kind refreshes more than once a second; time-sensitive hints cap at 1s.
  WEB__LIVE__HINT_GAP: duration(
    1_000,
    60_000,
    defaultWebSettings.live.hintGapMs,
  ),
  WEB__LIVE__RECHECK: duration(
    1_000,
    300_000,
    defaultWebSettings.live.recheckMs,
  ),
  WEB__LIVE__SESSION_CHECK: duration(
    1_000,
    300_000,
    defaultWebSettings.live.sessionCheckMs,
  ),
  WEB__LIVE__PREVIEW_RENEW: duration(
    1_000,
    300_000,
    defaultWebSettings.live.previewRenewMs,
  ),
  WEB__LIVE__TRIM_POLL: duration(
    1_000,
    300_000,
    defaultWebSettings.live.trimPollMs,
  ),
  WEB__LIVE__CLOCK: duration(1_000, 3_600_000, defaultWebSettings.live.clockMs),
  WEB__FORMS__SEARCH_DELAY: duration(
    1,
    10_000,
    defaultWebSettings.forms.searchDelayMs,
  ),
  WEB__FORMS__TOAST: duration(1_000, 600_000, defaultWebSettings.forms.toastMs),
  WEB__FORMS__BOT_CHECK_WAIT: duration(
    1_000,
    300_000,
    defaultWebSettings.forms.botCheckWaitMs,
  ),
  WEB__FORMS__SEEN_DELAY: duration(
    1,
    10_000,
    defaultWebSettings.forms.seenDelayMs,
  ),
  WEB__FORMS__DECISION_PRESS_DELAY: duration(
    0,
    5_000,
    defaultWebSettings.forms.decisionPressDelayMs,
  ),
  WEB__FORMS__UPLOAD_REPORT_RETRY: duration(
    1_000,
    600_000,
    defaultWebSettings.forms.uploadReportRetryMs,
  ),
  WEB__FORMS__DIFF_CELLS: wholeNumber(
    1,
    10_000_000,
    defaultWebSettings.forms.diffCells,
  ),
  // Offers the test language `qaa`; only tests set it.
  WEB__LOCALE__FIXTURE: z.stringbool().optional(),
  NODE_ENV: z.string().optional(),
});
const production = environment.extend({
  NEXT_SERVER_ACTIONS_ENCRYPTION_KEY: actionsKey,
});

/** Server configuration shared across requests in this process. */
export interface Config extends WebSettings {
  readonly bases: Bases;
  readonly api: {
    readonly url: string;
    readonly timeoutMs: number;
    readonly passwordTimeoutMs: number;
    readonly uploadReportTimeoutMs: number;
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

const knownKeys = new Set(Object.keys(environment.shape));

let config: Config | undefined;
let hostConfig: Readonly<Record<string, unknown>> | undefined;

function parseField<T extends z.ZodType>(
  schema: T,
  value: unknown,
): { ok: true; value: z.output<T> } | { ok: false } {
  const parsed = schema.safeParse(value);
  return parsed.success ? { ok: true, value: parsed.data } : { ok: false };
}

function formatSchemaProblems(
  issues: readonly z.core.$ZodIssue[],
  fallbackNames: readonly string[],
): string[] {
  const wrong = new Set<string>();
  let hasRootIssue = false;
  for (const issue of issues) {
    const name = issue.path.join(".");
    if (name) wrong.add(name);
    else hasRootIssue = true;
  }
  if (hasRootIssue) {
    for (const name of fallbackNames) wrong.add(name);
  }
  if (wrong.size === 0) return ["wrong value for host environment"];
  return [...wrong].sort().map((name) => `wrong value for ${name}`);
}

function collectShared(env: NodeJS.ProcessEnv): {
  values?: z.output<typeof environment>;
  problems: string[];
} {
  const schema = env.NODE_ENV === "production" ? production : environment;
  const parsed = schema.safeParse(env);
  const wrong = new Set<string>();
  if (!parsed.success) {
    for (const issue of parsed.error.issues) {
      const name = issue.path.join(".");
      if (name) wrong.add(name);
    }
  }

  const checkInterval = parseField(
    environment.shape.WEB__CONNECT__CHECK_INTERVAL_SECONDS,
    env.WEB__CONNECT__CHECK_INTERVAL_SECONDS,
  );
  const checkDuration = parseField(
    environment.shape.WEB__CONNECT__CHECK_DURATION_SECONDS,
    env.WEB__CONNECT__CHECK_DURATION_SECONDS,
  );
  if (
    checkInterval.ok &&
    checkDuration.ok &&
    checkDuration.value < checkInterval.value
  ) {
    wrong.add("WEB__CONNECT__CHECK_DURATION_SECONDS");
  }

  const reconnectFirst = parseField(
    environment.shape.WEB__LIVE__RECONNECT_FIRST,
    env.WEB__LIVE__RECONNECT_FIRST,
  );
  const reconnectLongest = parseField(
    environment.shape.WEB__LIVE__RECONNECT_LONGEST,
    env.WEB__LIVE__RECONNECT_LONGEST,
  );
  if (
    reconnectFirst.ok &&
    reconnectLongest.ok &&
    reconnectLongest.value < reconnectFirst.value
  ) {
    wrong.add("WEB__LIVE__RECONNECT_LONGEST");
  }

  const problems = [...wrong].sort().map((name) => `wrong value for ${name}`);
  return {
    values: problems.length === 0 && parsed.success ? parsed.data : undefined,
    problems,
  };
}

function buildConfig(values: z.output<typeof environment>): Config {
  return Object.freeze({
    bases: Object.freeze({
      web: values.WEB__BASES__WEB,
      api: values.WEB__BASES__API,
      mcp: values.WEB__BASES__MCP,
      previews: values.WEB__BASES__PREVIEWS,
    }),
    api: Object.freeze({
      url: values.WEB__API__URL,
      timeoutMs: values.WEB__API__TIMEOUT,
      passwordTimeoutMs: values.WEB__API__PASSWORD_TIMEOUT_MS,
      uploadReportTimeoutMs: values.WEB__API__UPLOAD_REPORT_TIMEOUT,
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
    lists: Object.freeze({
      rows: values.WEB__LISTS__ROWS,
      cards: values.WEB__LISTS__CARDS,
      knowledgeRows: values.WEB__LISTS__KNOWLEDGE_ROWS,
      largeRows: values.WEB__LISTS__LARGE_ROWS,
      auditRows: values.WEB__LISTS__AUDIT_ROWS,
      spacesAtOnce: values.WEB__LISTS__SPACES_AT_ONCE,
      previewReadsAtOnce: values.WEB__LISTS__PREVIEW_READS_AT_ONCE,
      searchAfter: values.WEB__LISTS__SEARCH_AFTER,
      recentVisits: values.WEB__LISTS__RECENT_VISITS,
    }),
    live: Object.freeze({
      reconnectFirstMs: values.WEB__LIVE__RECONNECT_FIRST,
      reconnectLongestMs: values.WEB__LIVE__RECONNECT_LONGEST,
      hintGapMs: values.WEB__LIVE__HINT_GAP,
      recheckMs: values.WEB__LIVE__RECHECK,
      sessionCheckMs: values.WEB__LIVE__SESSION_CHECK,
      previewRenewMs: values.WEB__LIVE__PREVIEW_RENEW,
      trimPollMs: values.WEB__LIVE__TRIM_POLL,
      clockMs: values.WEB__LIVE__CLOCK,
    }),
    forms: Object.freeze({
      searchDelayMs: values.WEB__FORMS__SEARCH_DELAY,
      toastMs: values.WEB__FORMS__TOAST,
      botCheckWaitMs: values.WEB__FORMS__BOT_CHECK_WAIT,
      seenDelayMs: values.WEB__FORMS__SEEN_DELAY,
      decisionPressDelayMs: values.WEB__FORMS__DECISION_PRESS_DELAY,
      uploadReportRetryMs: values.WEB__FORMS__UPLOAD_REPORT_RETRY,
      diffCells: values.WEB__FORMS__DIFF_CELLS,
    }),
    actionsKey: values.NEXT_SERVER_ACTIONS_ENCRYPTION_KEY ?? "",
    development: values.NODE_ENV === "development",
    localeFixture: values.WEB__LOCALE__FIXTURE ?? false,
  });
}

/** Checks shared settings, any host schema, relations and unknown `WEB__` keys at once. */
export function checkConfig(hostSchema?: ZodObject): Config {
  const env = process.env;
  const shared = collectShared(env);
  const problems = [...shared.problems];

  const hostKeys = hostSchema ? Object.keys(hostSchema.shape) : [];
  const allowed = new Set([...knownKeys, ...hostKeys]);
  let parsedHost: Readonly<Record<string, unknown>> | undefined;
  let hostFailed = false;
  if (hostSchema) {
    const result = hostSchema.safeParse(env);
    if (!result.success) {
      hostFailed = true;
      problems.push(...formatSchemaProblems(result.error.issues, hostKeys));
    } else {
      parsedHost = Object.freeze(result.data);
    }
  }

  const unknown = Object.keys(env)
    .filter((key) => key.startsWith("WEB__") && !allowed.has(key))
    .sort();
  for (const name of unknown) {
    problems.push(`unknown key ${name}`);
  }

  if (problems.length > 0 || hostFailed || !shared.values) {
    throw new Error(problems.join("\n"));
  }
  config = buildConfig(shared.values);
  if (parsedHost) hostConfig = parsedHost;
  return config;
}

/** Prints startup validation problems without values and stops the Node process. */
export function failStartup(error: unknown): never {
  console.error(error instanceof Error ? error.message : String(error));
  process.exit(1);
}

/** Loads configuration on first use and reports invalid variables by name. */
export function getConfig(): Config {
  if (config) return config;

  const shared = collectShared(process.env);
  if (shared.problems.length > 0 || !shared.values) {
    throw new Error(shared.problems.join("\n"));
  }
  config = buildConfig(shared.values);
  return config;
}

/** Returns the frozen host configuration cached by `checkConfig`, or parses `schema` on first use. */
export function getHostConfig<T extends ZodObject>(
  schema: T,
): Readonly<z.output<T>> {
  if (hostConfig) return hostConfig as Readonly<z.output<T>>;
  const parsed = schema.safeParse(process.env);
  if (!parsed.success) {
    throw new Error(
      formatSchemaProblems(parsed.error.issues, Object.keys(schema.shape)).join(
        "\n",
      ),
    );
  }
  hostConfig = Object.freeze(parsed.data);
  return hostConfig as Readonly<z.output<T>>;
}
