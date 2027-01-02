import { z } from "zod";

import { fileVersionSelector } from "../../api/files";
import { readFileContent } from "../../api/objects";
import { isReleased } from "../../capabilities";
import { liveSlug } from "../../live/scope";
import { stream, WebApiError } from "../../server/caller";
import { readReleasedSurfaces } from "../../server/discovery";
import { getViewer } from "../../server/session";
import { emptyResponse, privateHeaders, readFailure } from "./response";

const querySchema = z.object({
  namespace: z.union([z.uuid(), liveSlug]),
  space: z.union([z.uuid(), liveSlug]),
  file: z.string().min(1),
  v: fileVersionSelector.optional(),
});

const FORWARDED_HEADERS = [
  "Content-Type",
  "Content-Disposition",
  "Content-Length",
  "Accept-Ranges",
  "Content-Range",
] as const;

export function isDeletedVersion(error: unknown): error is WebApiError {
  return (
    error instanceof WebApiError &&
    error.status === 409 &&
    error.code === "file.version_deleted"
  );
}

export function deletedVersionFields(error: WebApiError): {
  tombstone: string | undefined;
  tombstone_code?: string;
  tombstone_values?: Record<string, unknown>;
} {
  const code = error.members?.tombstone_code;
  const values = error.members?.tombstone_values;
  return {
    tombstone: error.detail,
    ...(typeof code === "string" ? { tombstone_code: code } : {}),
    ...(values && typeof values === "object" && !Array.isArray(values)
      ? { tombstone_values: values as Record<string, unknown> }
      : {}),
  };
}

export async function streamFileContent(
  query: z.output<typeof querySchema>,
  request: Request,
): Promise<Response> {
  const range = request.headers.get("range")?.trim() || undefined;
  const upstream = await stream(readFileContent, query, request, { range });
  if (!upstream.body) return emptyResponse(502);
  const headers = new Headers({
    ...privateHeaders,
    "X-Content-Type-Options": "nosniff",
    "Content-Security-Policy": "sandbox",
  });
  for (const name of FORWARDED_HEADERS) {
    const value = upstream.headers.get(name);
    if (value) headers.set(name, value);
  }
  return new Response(upstream.body, { status: upstream.status, headers });
}

export async function GET(request: Request): Promise<Response> {
  try {
    if (!(await getViewer())) return emptyResponse(401);
    const search = new URL(request.url).searchParams;
    if (
      Object.keys(querySchema.shape).some(
        (name) => search.getAll(name).length > 1,
      )
    )
      return emptyResponse(400);
    const query = querySchema.safeParse(Object.fromEntries(search));
    if (!query.success) return emptyResponse(400);
    if (!isReleased("space_pages", await readReleasedSurfaces()))
      return emptyResponse(404);
    return await streamFileContent(query.data, request);
  } catch (error) {
    if (isDeletedVersion(error)) return emptyResponse(409);
    return readFailure(error);
  }
}
