import "server-only";

import { isIP } from "node:net";
import { headers } from "next/headers.js";
import { z } from "zod";

import type { WebMessageKey } from "../../messages";
import { newIdempotencyKey } from "../shell/action-result";
import { getSetupLink } from "../api/accounts";
import { getDiscovery } from "../api/discovery";
import type { Endpoint } from "../api/endpoint";
import { getConfig } from "./config";
import { deviceId, validDeviceId } from "./device";
import { requestLocale } from "./request-locale";
import { currentRequest } from "./request-scope";

export { newIdempotencyKey };

const fieldError = z.object({
  field: z.string(),
  code: z.string(),
  detail: z.string(),
});
export type WebApiFieldError = z.output<typeof fieldError>;

type ErrorKind = "problem" | "unreachable" | "invalid_answer";

/** A refusal from the Web API, or a failure to obtain an answer. */
export class WebApiError extends Error {
  readonly status: number;
  readonly code: string;
  readonly kind: ErrorKind;
  readonly detail?: string;
  readonly suggestion?: string;
  readonly preview?: unknown[];
  readonly fieldErrors?: WebApiFieldError[];
  readonly retryAfter?: string;
  readonly retryAt?: string;
  readonly members?: Record<string, unknown>;
  readonly #challenge?: string;
  /** The path template of the operation the Web API refused. */
  operation?: string;
  /** Message key for locally worded failures, keeping `detail` as English fallback. */
  messageKey?: WebMessageKey;

  get challenge(): string | undefined {
    return this.#challenge;
  }

  constructor(
    status: number,
    code: string,
    kind: ErrorKind,
    detail?: string,
    suggestion?: string,
    preview?: unknown[],
    fieldErrors?: WebApiFieldError[],
    retryAfter?: string,
    challenge?: string,
    members?: Record<string, unknown>,
    retryAt?: string,
    options?: ErrorOptions,
  ) {
    super("Web API request failed", options);
    this.name = "WebApiError";
    this.status = status;
    this.code = code;
    this.kind = kind;
    this.detail = detail;
    this.suggestion = suggestion;
    this.preview = preview;
    this.fieldErrors = fieldErrors;
    this.retryAfter = retryAfter;
    this.#challenge = challenge;
    this.members = members;
    this.retryAt = retryAt;
  }
}

interface CallOptions {
  idempotencyKey?: string;
  channel?: string;
  timeZone?: string;
  token?: string | null;
  range?: string;
  timeoutMs?: number;
  /** Ends the call early, such as when the browser drops its own request. */
  signal?: AbortSignal;
}

type ReadEndpoint<In extends z.ZodType, Out extends z.ZodType> = Endpoint<
  In,
  Out
> & { readonly method: "GET" };

type WriteEndpoint<In extends z.ZodType, Out extends z.ZodType> = Endpoint<
  In,
  Out
> & { readonly method: "POST" | "PATCH" | "DELETE" };

const problemSchema = z.object({
  code: z.string(),
  detail: z.string().optional(),
  suggestion: z.string().optional(),
  preview: z.array(z.unknown()).optional().catch(undefined),
  retry_at: z.iso.datetime({ offset: true }).optional().catch(undefined),
  errors: z.array(fieldError).optional().catch(undefined),
  challenge: z
    .string()
    .regex(/^[A-Za-z0-9._-]{1,2048}$/u)
    .optional()
    .catch(undefined),
});
const reservedProblemMembers = new Set([
  "type",
  "title",
  "code",
  "status",
  "detail",
  "exit_code",
  "errors",
  "suggestion",
  "challenge",
  "reason",
  "retry_at",
  "proposal",
  "removed",
  "preview",
  "retiring",
]);
const endpointInput = z.record(z.string(), z.unknown());
const idempotencyKey = z.uuidv7();

function invalidInput(): never {
  throw new WebApiError(422, "validation.failed", "problem");
}

function webApiFailure(
  status: number,
  code: string,
  kind: ErrorKind,
  cause?: unknown,
): WebApiError {
  return new WebApiError(
    status,
    code,
    kind,
    undefined,
    undefined,
    undefined,
    undefined,
    undefined,
    undefined,
    undefined,
    undefined,
    cause === undefined ? undefined : { cause },
  );
}

function addressAndBody(
  origin: string,
  endpoint: Endpoint<z.ZodType, z.ZodType>,
  value: unknown,
): { url: URL; body?: string } {
  const parsed = endpointInput.safeParse(value === undefined ? {} : value);
  if (!parsed.success) invalidInput();

  const remaining = new Map(Object.entries(parsed.data));
  const path = endpoint.path.replace(
    /\{([^{}+]+)(\+)?\}/gu,
    (_, name: string, multiple: string | undefined) => {
      const value = parsed.data[name];
      if (typeof value !== "string") invalidInput();

      const parts = multiple ? value.split("/") : [value];
      if (
        parts.some(
          (part) =>
            !part ||
            part === "." ||
            part === ".." ||
            (multiple && /\p{Cc}/u.test(part)),
        )
      )
        invalidInput();
      remaining.delete(name);
      return parts.map(encodeURIComponent).join("/");
    },
  );
  const url = URL.parse(path, origin);
  if (
    !url ||
    !path.startsWith("/") ||
    path.startsWith("//") ||
    /[\\{}?#\p{Cc}]/u.test(path) ||
    url.origin !== origin
  ) {
    invalidInput();
  }

  for (const [name, value] of Object.entries(endpoint.query ?? {}))
    url.searchParams.set(name, value);
  const queried =
    endpoint.method === "GET" ||
    ((endpoint.method === "DELETE" || endpoint.method === "POST") &&
      endpoint.queryInput);
  if (!queried)
    return { url, body: JSON.stringify(Object.fromEntries(remaining)) };

  for (const [name, value] of remaining) {
    if (value === undefined) continue;
    for (const item of Array.isArray(value) ? value : [value]) {
      if (
        typeof item !== "string" &&
        typeof item !== "number" &&
        typeof item !== "boolean"
      ) {
        invalidInput();
      }
      url.searchParams.append(name, String(item));
    }
  }
  return { url };
}

function clientAgent(value: string): string {
  const bytes = Buffer.from(value, "utf8");
  if (bytes.length <= 512) return value;
  let end = 512;
  while (((bytes[end] ?? 0) & 0xc0) === 0x80) end--;
  return bytes.subarray(0, end).toString("utf8");
}

/** Resolves the browser's address from incoming headers using the configured trusted proxy hops. */
export function clientAddress(incoming: Pick<Headers, "get">): string | null {
  const hops = currentRequest()?.trustedHops ?? getConfig().proxy.trustedHops;
  if (hops <= 0) return null;
  const raw = incoming.get("x-forwarded-for");
  if (!raw) return null;
  const address = raw.split(",").at(-hops)?.trim();
  return address && isIP(address) !== 0 ? address : null;
}

type ProxyCall = { headers: Headers; device?: string };
type StreamBody = { body: ReadableStream<Uint8Array>; contentType: string };

async function send(
  endpoint: Endpoint<z.ZodType, z.ZodType>,
  input: unknown,
  options: CallOptions,
  signal: AbortSignal,
  accept: string,
  proxy?: ProxyCall,
  streamBody?: StreamBody,
): Promise<Response> {
  const parsed = endpoint.input.safeParse(input);
  if (!parsed.success) invalidInput();

  const config = getConfig();
  const { url, body } = addressAndBody(config.api.url, endpoint, parsed.data);
  const [incoming, device, token] = await Promise.all([
    proxy?.headers ?? currentRequest()?.headers ?? headers(),
    proxy ? validDeviceId(proxy.device) : deviceId(),
    endpoint.caller === "web_session"
      ? options.token === undefined
        ? import("./session").then(({ getAccessToken }) => getAccessToken())
        : options.token
      : null,
  ]);

  const requestHeaders = new Headers({
    Accept: accept,
    "Lorebay-Channel": options.channel ?? "web",
  });
  const locale = await requestLocale(incoming);
  if (locale) requestHeaders.set("Accept-Language", locale);
  if (token) requestHeaders.set("Authorization", `Bearer ${token}`);
  if (device) requestHeaders.set("Lorebay-Device", device);
  const agent = incoming.get("user-agent");
  if (agent) requestHeaders.set("Lorebay-Client-Agent", clientAgent(agent));
  const address = clientAddress(incoming);
  if (address) requestHeaders.set("Lorebay-Client-Address", address);
  const requestId = incoming.get("x-request-id");
  if (requestId) requestHeaders.set("X-Request-Id", requestId);
  if (options.timeZone)
    requestHeaders.set("Lorebay-Time-Zone", options.timeZone);
  if (options.range) requestHeaders.set("Range", options.range);
  if (streamBody) requestHeaders.set("Content-Type", streamBody.contentType);
  else if (body !== undefined)
    requestHeaders.set("Content-Type", "application/json");
  if (endpoint.method !== "GET" && !endpoint.noIdempotencyKey) {
    const key = idempotencyKey.safeParse(options.idempotencyKey);
    if (!key.success) invalidInput();
    requestHeaders.set("Idempotency-Key", key.data);
  }

  let response: Response;
  try {
    const init: RequestInit = {
      method: endpoint.method,
      body: streamBody ? streamBody.body : body,
      headers: requestHeaders,
      redirect: "error",
      cache: "no-store",
      signal,
    };
    if (streamBody) (init as RequestInit & { duplex: "half" }).duplex = "half";
    response = await fetch(url, init);
  } catch (cause) {
    throw webApiFailure(0, "server.unreachable", "unreachable", cause);
  }

  const mediaType = response.headers
    .get("content-type")
    ?.split(";")[0]
    ?.trim()
    .toLowerCase();
  if (mediaType === "application/problem+json") {
    const raw = await readJson(response, signal);
    const problem = problemSchema.safeParse(raw);
    if (problem.success && typeof raw === "object" && raw !== null) {
      const members = Object.fromEntries(
        Object.entries(raw).filter(
          ([name]) => !reservedProblemMembers.has(name),
        ),
      );
      const refused = new WebApiError(
        response.status,
        problem.data.code,
        "problem",
        problem.data.detail,
        problem.data.suggestion,
        problem.data.preview,
        problem.data.errors,
        response.headers.get("retry-after") ?? undefined,
        problem.data.challenge,
        members,
        problem.data.retry_at,
      );
      refused.operation = endpoint.path;
      throw refused;
    }
    throw new WebApiError(
      response.status,
      "server.invalid_answer",
      "invalid_answer",
    );
  }
  if (!response.ok) {
    void response.body?.cancel().catch(() => undefined);
    throw new WebApiError(
      response.status,
      "server.invalid_answer",
      "invalid_answer",
    );
  }

  return response;
}

async function readJson(
  response: Response,
  signal: AbortSignal,
): Promise<unknown> {
  let body: string;
  try {
    body = await response.text();
  } catch (cause) {
    throw webApiFailure(
      response.status,
      "server.unreachable",
      "unreachable",
      cause,
    );
  }
  if (signal.aborted) {
    throw webApiFailure(
      response.status,
      "server.unreachable",
      "unreachable",
      signal.reason,
    );
  }
  if (body === "") return undefined;

  try {
    return JSON.parse(body);
  } catch (cause) {
    throw webApiFailure(
      response.status,
      "server.invalid_answer",
      "invalid_answer",
      cause,
    );
  }
}

/** Sends a fixed Web API operation and validates its JSON answer. */
export function call<In extends z.ZodType, Out extends z.ZodType>(
  endpoint: ReadEndpoint<In, Out>,
  input: z.input<In>,
  options?: CallOptions,
): Promise<z.output<Out>>;
export function call<In extends z.ZodType, Out extends z.ZodType>(
  endpoint: WriteEndpoint<In, Out> & { readonly noIdempotencyKey: true },
  input: z.input<In>,
  options?: Omit<CallOptions, "idempotencyKey">,
): Promise<z.output<Out>>;
export function call<In extends z.ZodType, Out extends z.ZodType>(
  endpoint: WriteEndpoint<In, Out>,
  input: z.input<In>,
  options: CallOptions & { idempotencyKey: string },
): Promise<z.output<Out>>;
export async function call<In extends z.ZodType, Out extends z.ZodType>(
  endpoint: Endpoint<In, Out>,
  input: z.input<In>,
  options: CallOptions = {},
): Promise<z.output<Out>> {
  return readAnswer(endpoint, input, options);
}

/** Keeps the status when an operation has more than one successful outcome. */
export function callWithStatus<In extends z.ZodType, Out extends z.ZodType>(
  endpoint: WriteEndpoint<In, Out>,
  input: z.input<In>,
  options: CallOptions & { idempotencyKey: string },
): Promise<{ status: number; answer: z.output<Out> }> {
  return readResponse(endpoint, input, options);
}

async function readAnswer<In extends z.ZodType, Out extends z.ZodType>(
  endpoint: Endpoint<In, Out>,
  input: z.input<In>,
  options: CallOptions,
  proxy?: ProxyCall,
): Promise<z.output<Out>> {
  return (await readResponse(endpoint, input, options, proxy)).answer;
}

async function readResponse<In extends z.ZodType, Out extends z.ZodType>(
  endpoint: Endpoint<In, Out>,
  input: z.input<In>,
  options: CallOptions,
  proxy?: ProxyCall,
): Promise<{ status: number; answer: z.output<Out> }> {
  const timeout = AbortSignal.timeout(
    options.timeoutMs ?? getConfig().api.timeoutMs,
  );
  const signal = options.signal
    ? AbortSignal.any([options.signal, timeout])
    : timeout;
  const response = await send(
    endpoint,
    input,
    options,
    signal,
    "application/json",
    proxy,
  );
  const parsed = endpoint.answer.safeParse(await readJson(response, signal));
  if (!parsed.success) {
    throw new WebApiError(
      response.status,
      "server.invalid_answer",
      "invalid_answer",
    );
  }
  return { status: response.status, answer: parsed.data };
}

/** Reads public discovery before proxy request headers are available to the page. */
export function readProxyDiscovery(requestHeaders: Headers) {
  return readAnswer(getDiscovery, {}, {}, { headers: requestHeaders });
}

export function readProxySetupLink(proxy: ProxyCall, code: string) {
  return readAnswer(getSetupLink, { code }, { token: null }, proxy);
}

export function readProxyWithSession<
  In extends z.ZodType,
  Out extends z.ZodType,
>(
  endpoint: ReadEndpoint<In, Out>,
  input: z.input<In>,
  proxy: ProxyCall,
  token: string,
): Promise<z.output<Out>> {
  return readAnswer(endpoint, input, { token }, proxy);
}

/** Sends a write from the proxy or an adapter without reading `next/headers`. */
export function writeProxy<In extends z.ZodType, Out extends z.ZodType>(
  endpoint: WriteEndpoint<In, Out>,
  input: z.input<In>,
  proxy: ProxyCall,
  token: string | null,
): Promise<z.output<Out>> {
  return readAnswer(
    endpoint,
    input,
    { token, idempotencyKey: newIdempotencyKey() },
    proxy,
  );
}

/** Passes through a read's upstream response, tied to the browser's connection. */
export function stream<In extends z.ZodType, Out extends z.ZodType>(
  endpoint: ReadEndpoint<In, Out>,
  input: z.input<In>,
  request: Request,
  options: Pick<CallOptions, "range"> = {},
): Promise<Response> {
  return send(
    endpoint,
    input,
    options,
    request.signal,
    endpoint.accept ??
      (endpoint.surface === "live" ? "text/event-stream" : "*/*"),
  );
}

/** Streams a raw byte body to a write endpoint, tied only to the caller's signal. */
export async function upload<In extends z.ZodType, Out extends z.ZodType>(
  endpoint: WriteEndpoint<In, Out>,
  input: z.input<In>,
  body: ReadableStream<Uint8Array>,
  options: { idempotencyKey: string; signal?: AbortSignal },
): Promise<{ status: number; answer: z.output<Out> }> {
  const signal = options.signal ?? new AbortController().signal;
  const response = await send(
    endpoint,
    input,
    options,
    signal,
    "application/json",
    undefined,
    { body, contentType: "application/octet-stream" },
  );
  const parsed = endpoint.answer.safeParse(await readJson(response, signal));
  if (!parsed.success) {
    throw new WebApiError(
      response.status,
      "server.invalid_answer",
      "invalid_answer",
    );
  }
  return { status: response.status, answer: parsed.data };
}
