import { z } from "zod";

import { sendUploadPart } from "../../api/files";
import { isReleased } from "../../capabilities";
import { upload, WebApiError } from "../../server/caller";
import { readReleasedSurfaces } from "../../server/discovery";
import { getViewer } from "../../server/session";
import {
  busyResponse,
  emptyResponse,
  privateHeaders,
  readFailure,
} from "./response";

const uuid = z.uuidv7();
const querySchema = z.strictObject({
  namespace: uuid,
  space: uuid,
  file: uuid,
  store: uuid,
  offset: z.string().regex(/^\d+$/u),
});

function uploadsReleased(released: ReadonlySet<string>): boolean {
  return (
    isReleased("web", released) &&
    isReleased("web_uploads", released) &&
    isReleased("uploads", released) &&
    isReleased("space_pages", released)
  );
}

function problemResponse(
  status: number,
  code: string,
  detail?: string,
  retryAfter?: string,
): Response {
  const headers = new Headers(privateHeaders);
  if (retryAfter) headers.set("Retry-After", retryAfter);
  return Response.json(detail === undefined ? { code } : { code, detail }, {
    status,
    headers,
  });
}

export async function POST(
  request: Request,
  { params }: { params: Promise<{ kind: string }> },
): Promise<Response> {
  try {
    const { kind } = await params;
    if (kind !== "file") return emptyResponse(404);
    if (request.headers.get("x-lorebay-request") !== "1")
      return emptyResponse(403);
    const viewer = await getViewer();
    if (!viewer) return emptyResponse(401);
    if (!uploadsReleased(await readReleasedSurfaces()))
      return problemResponse(501, "server.feature_unsupported");
    const expectedAccount = request.headers.get("x-lorebay-account");
    if (!expectedAccount) return emptyResponse(400);
    if (expectedAccount !== viewer.userId)
      return problemResponse(409, "viewer.changed");
    const idempotencyKey = uuid.safeParse(
      request.headers.get("idempotency-key"),
    );
    if (!idempotencyKey.success) return emptyResponse(400);
    const search = new URL(request.url).searchParams;
    if (
      Object.keys(querySchema.shape).some(
        (name) => search.getAll(name).length > 1,
      )
    )
      return emptyResponse(400);
    const query = querySchema.safeParse(Object.fromEntries(search));
    if (!query.success || !request.body) return emptyResponse(400);
    const offset = Number(query.data.offset);
    if (!Number.isSafeInteger(offset)) return emptyResponse(400);
    const { answer } = await upload(
      sendUploadPart,
      {
        namespace: query.data.namespace,
        space: query.data.space,
        file: query.data.file,
        store: query.data.store,
        offset,
      },
      request.body,
      { signal: request.signal, idempotencyKey: idempotencyKey.data },
    );
    return Response.json(answer, { status: 200, headers: privateHeaders });
  } catch (error) {
    if (error instanceof WebApiError && error.kind === "problem") {
      return problemResponse(
        error.status,
        error.code,
        error.fieldErrors?.[0]?.detail ?? error.detail,
        error.retryAfter,
      );
    }
    return busyResponse(error) ?? readFailure(error);
  }
}
