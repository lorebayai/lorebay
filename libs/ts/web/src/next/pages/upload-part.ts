import {
  isRetryableUploadStatus,
  UPLOAD_PART_BYTES,
  uploadProgressSchema,
} from "../../api/files";

export type StagedStore = {
  namespaceId: string;
  spaceId: string;
  fileId: string;
  storeId: string;
};

export type UploadPartResult =
  | { ok: true; received: number }
  | {
      ok: false;
      /** Unset when no usable answer arrived. */
      status?: number;
      retryable: boolean;
      code: string;
      detail?: string;
    };

async function readPartProblem(
  response: Response,
): Promise<{ code?: string; detail?: string }> {
  try {
    const raw: unknown = await response.json();
    if (typeof raw !== "object" || raw === null) return {};
    const record = raw as Record<string, unknown>;
    return {
      code: typeof record.code === "string" ? record.code : undefined,
      detail: typeof record.detail === "string" ? record.detail : undefined,
    };
  } catch {
    return {};
  }
}

export async function postUploadPart(
  webBase: string,
  accountId: string,
  store: StagedStore,
  file: File,
  offset: number,
): Promise<UploadPartResult> {
  const query = new URLSearchParams({
    namespace: store.namespaceId,
    space: store.spaceId,
    file: store.fileId,
    store: store.storeId,
    offset: String(offset),
  });
  let response: Response;
  try {
    response = await fetch(
      `${webBase.replace(/\/+$/u, "")}/web/uploads/file?${query.toString()}`,
      {
        method: "POST",
        headers: {
          "X-Lorebay-Request": "1",
          "X-Lorebay-Account": accountId,
          "Content-Type": "application/octet-stream",
        },
        body: file.slice(offset, offset + UPLOAD_PART_BYTES),
        cache: "no-store",
      },
    );
  } catch {
    return { ok: false, retryable: true, code: "network" };
  }
  if (!response.ok) {
    const problem = await readPartProblem(response);
    return {
      ok: false,
      status: response.status,
      retryable:
        response.status === 401 ||
        isRetryableUploadStatus(response.status, problem.code),
      code: problem.code ?? `http_${String(response.status)}`,
      detail: problem.detail,
    };
  }
  const invalid = {
    ok: false,
    retryable: true,
    code: "server.invalid_answer",
  } as const;
  let body: unknown;
  try {
    body = await response.json();
  } catch {
    return invalid;
  }
  const parsed = uploadProgressSchema.safeParse(body);
  if (
    !parsed.success ||
    parsed.data.namespace_id !== store.namespaceId ||
    parsed.data.space_id !== store.spaceId ||
    parsed.data.file_id !== store.fileId ||
    parsed.data.store_id !== store.storeId ||
    parsed.data.received <= offset
  ) {
    return invalid;
  }
  return { ok: true, received: parsed.data.received };
}
