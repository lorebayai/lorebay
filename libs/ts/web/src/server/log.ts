import "server-only";

export type LogLevel = "info" | "warn" | "error";

export interface ServerLogFields {
  readonly message: string;
  readonly http_request_id?: string;
  readonly status?: number;
  readonly code?: string;
  readonly cause?: unknown;
}

interface SafeCause {
  readonly name: string;
  readonly code?: string;
}

function errorCode(error: unknown, depth = 0): string | undefined {
  if (depth > 3 || typeof error !== "object" || error === null)
    return undefined;
  if (
    "code" in error &&
    typeof error.code === "string" &&
    error.code.length > 0
  ) {
    return error.code;
  }
  if ("cause" in error) {
    return errorCode(error.cause, depth + 1);
  }
  return undefined;
}

function safeCause(cause: unknown): SafeCause | undefined {
  if (cause === undefined) return undefined;
  if (cause instanceof Error) {
    const code = errorCode(cause);
    return code ? { name: cause.name, code } : { name: cause.name };
  }
  if (
    typeof cause === "object" &&
    cause !== null &&
    "name" in cause &&
    typeof cause.name === "string"
  ) {
    const code = errorCode(cause);
    return code ? { name: cause.name, code } : { name: cause.name };
  }
  return { name: typeof cause };
}

/** Writes one JSON log line to stdout or stderr without error messages or payloads. */
export function logServer(level: LogLevel, fields: ServerLogFields): void {
  const entry: Record<string, unknown> = {
    level,
    message: fields.message,
  };
  if (fields.http_request_id !== undefined) {
    entry.http_request_id = fields.http_request_id;
  }
  if (fields.status !== undefined) {
    entry.status = fields.status;
  }
  if (fields.code !== undefined) {
    entry.code = fields.code;
  }
  const cause = safeCause(fields.cause);
  if (cause !== undefined) {
    entry.cause = cause;
  }
  const line = `${JSON.stringify(entry)}\n`;
  if (level === "error") {
    process.stderr.write(line);
  } else {
    process.stdout.write(line);
  }
}
