import { z } from "zod";

import { vendor } from "./decision-review";
import { endpoint } from "./endpoint";

const scope = z.object({ namespace: z.string(), space: z.string() });

export const fileTrimPlanSchema = z.object({
  plan: z.uuid(),
  space_id: z.uuid(),
  versions: z.number().int().nonnegative(),
  bytes: z.number().int().nonnegative(),
  newest: z.number().int().nonnegative(),
  protected: z.number().int().nonnegative(),
  more: z.boolean(),
  expires_at: z.string(),
});

export type FileTrimPlan = z.output<typeof fileTrimPlanSchema>;

const fileTrimRunSchema = z.object({
  id: z.uuid(),
  space_id: z.uuid(),
  plan: fileTrimPlanSchema,
  state: z.enum(["running", "done", "stopped"]),
  stop_code: z.string().nullable(),
  versions_deleted: z.number().int().nonnegative(),
  bytes_deleted: z.number().int().nonnegative(),
  versions_kept: z.number().int().nonnegative(),
  started_at: z.string(),
  ended_at: z.string().nullable(),
});

export type FileTrimRun = z.output<typeof fileTrimRunSchema>;

export const trimFileVersions = endpoint({
  method: "DELETE",
  path: "/v1/namespaces/{namespace}/spaces/{space}/files/versions",
  query: { superseded: "true" },
  input: scope.extend({
    confirm: z.boolean(),
    reason: z.string(),
    plan: z.uuid().optional(),
  }),
  answer: fileTrimRunSchema.extend({ outcome: z.literal("done") }),
  surface: "trim",
  caller: "web_session",
});

export const getFileTrimStatus = endpoint({
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces/{space}/files/versions/trim",
  input: scope,
  answer: z.object({ space_id: z.uuid(), run: fileTrimRunSchema.nullable() }),
  surface: "trim",
  caller: "web_session",
});

export const fileVersionSelector = z
  .string()
  .refine(
    (value) =>
      /^[1-9][0-9]{0,18}$/u.test(value) &&
      BigInt(value) <= 9223372036854775807n,
  );

export function fileVersionParam(query: Pick<URLSearchParams, "getAll">) {
  const [value, extra] = query.getAll("v");
  return extra !== undefined
    ? null
    : fileVersionSelector.optional().safeParse(value);
}

export const fileCompareSelector = z
  .string()
  .refine(
    (value) =>
      /^[1-9]\d*\.\.[1-9]\d*$/u.test(value) &&
      value.split("..").every((part) => Number.isSafeInteger(Number(part))),
  );

export function fileSelection(query: Pick<URLSearchParams, "getAll">) {
  const [value, extra] = query.getAll("compare");
  const pair = extra === undefined && fileCompareSelector.safeParse(value);
  if (pair && pair.success) {
    const [from, to] = pair.data.split("..");
    return from === to ? { v: from } : { compare: pair.data };
  }
  const version = fileVersionParam(query);
  if (version?.success) return { v: version.data };
}

export const spaceFileKinds = [
  "image",
  "svg",
  "pdf",
  "markdown",
  "plain_text",
  "csv",
  "json",
  "document",
  "slides",
  "spreadsheet",
  "video",
  "audio",
  "page",
  "archive",
  "code",
  "other",
] as const;

const fileTaskSchema = z.object({
  task_id: z.string(),
  key: z.string(),
  title: z.string(),
});

const linkAudienceSchema = z.discriminatedUnion("kind", [
  z.object({ kind: z.enum(["space", "org", "restricted", "unknown"]) }),
  z.object({
    kind: z.literal("people"),
    people: z.array(z.string()).readonly(),
  }),
]);

export const linkReportSchema = z.object({
  person_id: z.string(),
  name: z.string(),
  former: z.boolean().optional(),
  reported_at: z.string(),
});

export const linkReportsSchema = z
  .array(linkReportSchema)
  .readonly()
  .default([]);

const linkRecordSchema = z.object({
  address: z.string(),
  source: z.string().optional(),
  source_kind: z.string().optional(),
  title: z.string().optional(),
  role: z.enum(["evidence", "produced", "used"]).optional(),
  version: z.string().optional(),
  status: z.string().optional(),
  status_at: z.string().optional(),
  audience: linkAudienceSchema.optional(),
  recorded_for_person_id: z.string(),
  recorded_for_name: z.string(),
  recorded_for_former: z.boolean().optional(),
  reports: linkReportsSchema,
});

export const fileStateSchema = z.enum([
  "canceled",
  "declined",
  "draft",
  "final",
  "superseded",
]);
export type FileVersionState = z.output<typeof fileStateSchema>;

const former = z.boolean().optional();
export const fileAdderSchema = z.object({
  id: z.string(),
  name: z.string(),
  former,
});

export const spaceFileSummarySchema = z.object({
  id: z.string(),
  key: z.string(),
  name: z.string(),
  title: z.string(),
  kind: z.enum([...spaceFileKinds, "link"]),
  summary: z.string().optional(),
  role: z.enum(["requested", "supporting"]).optional(),
  text: z.string().optional(),
  agent_id: z.string().optional(),
  agent_name: z.string().optional(),
  added_by: fileAdderSchema.optional(),
  agent_vendor: vendor.optional(),
  agent_sponsor: fileAdderSchema.optional(),
  size: z.number().int().nonnegative().optional(),
  scanned: z.boolean().optional(),
  version: z.number().int().positive().optional(),
  version_id: z.string().optional(),
  restored_from: z.string().optional(),
  restored_from_version: z.number().int().positive().optional(),
  hash: z.string().optional(),
  state: fileStateSchema.optional(),
  link: linkRecordSchema.optional(),
  created_at: z.string(),
  completed_at: z.string(),
});

export type SpaceFileSummary = z.output<typeof spaceFileSummarySchema>;
export type LinkReport = z.output<typeof linkReportSchema>;
export type LinkRecord = z.output<typeof linkRecordSchema>;
export type LinkAudience = z.output<typeof linkAudienceSchema>;
export type FileTaskSummary = z.output<typeof fileTaskSchema>;

const attachedGoalSchema = z.object({
  id: z.string(),
  key: z.string(),
  title: z.string(),
});

const attachedCheckSchema = z.object({ id: z.string(), key: z.string() });

const attachedEntrySchema = z.object({
  id: z.string(),
  key: z.string(),
  path: z.string(),
  name: z.string(),
});

export const fileAttachmentSchema = z.object({
  kind: z.enum(["check", "entry", "proposal"]),
  goal: attachedGoalSchema.optional(),
  check: attachedCheckSchema.optional(),
  entry: attachedEntrySchema.optional(),
  proposal: z
    .object({
      id: z.string(),
      request_id: z.string(),
      request_key: z.string(),
    })
    .optional(),
  attached_by: fileAdderSchema,
  attached_at: z.string(),
});

export type FileAttachment = z.output<typeof fileAttachmentSchema>;

const groupFiles = z.array(spaceFileSummarySchema).readonly();

export const fileGroupSchema = z.union([
  z.object({ task: fileTaskSchema, files: groupFiles }),
  z.object({
    goal: attachedGoalSchema,
    check: attachedCheckSchema,
    files: groupFiles,
  }),
  z.object({ entry: attachedEntrySchema, files: groupFiles }),
]);

export type FileGroup = z.output<typeof fileGroupSchema>;

const spaceIdentitySchema = z.object({
  id: z.string(),
  slug: z.string(),
  name: z.string(),
});

export const erasedVersionSchema = z.object({
  id: z.string().optional(),
  number: z.number().int().positive(),
  tombstone: z.string(),
  tombstone_code: z.string().optional(),
  tombstone_values: z.record(z.string(), z.unknown()).optional(),
});

const fileVersionSchema = z.union([
  erasedVersionSchema,
  z.object({
    id: z.string(),
    number: z.number().int().positive(),
    created_at: z.string(),
    author: z.discriminatedUnion("kind", [
      z.object({
        kind: z.literal("agent"),
        id: z.string(),
        name: z.string(),
        vendor: z
          .object({ code: z.string().optional(), name: z.string() })
          .optional(),
        for: fileAdderSchema,
      }),
      fileAdderSchema.extend({ kind: z.literal("person") }),
    ]),
    size: z.number().int().nonnegative(),
    hash: z.string(),
    scanned: z.boolean(),
    state: fileStateSchema,
    restored_from: z.string().optional(),
    restored_from_version: z.number().int().positive().optional(),
  }),
]);

const liveFileDetailSchema = spaceFileSummarySchema.extend({
  space: spaceIdentitySchema,
  task: fileTaskSchema.nullable(),
  attached_to: fileAttachmentSchema.nullable(),
  versions: z.array(fileVersionSchema).readonly(),
  hidden_runs: z.number().int().nonnegative().optional(),
  text_cut: z.string().optional(),
});

export const fileDetailSchema = z.union([
  liveFileDetailSchema,
  erasedVersionSchema,
]);

export type FileDetail = z.output<typeof liveFileDetailSchema>;
export type FileVersion = z.output<typeof fileVersionSchema>;

export const fileSearchMaxChars = 200;

export const fileSearchQuerySchema = z
  .string()
  .trim()
  .min(1)
  .refine((value) => Array.from(value).length <= fileSearchMaxChars);

export const fileMatchPlaceSchema = z.enum([
  "agent",
  "description",
  "key",
  "link",
  "link_title",
  "name",
  "names",
  "rendition",
  "task",
  "text",
]);

export type FileMatchPlace = z.output<typeof fileMatchPlaceSchema>;

export const fileMatchSchema = z.object({
  place: fileMatchPlaceSchema,
  version: z.number().int().positive().nullable(),
  by: z.string().nullable(),
  snippet: z.string(),
  searched_bytes: z.number().int().positive().nullable(),
  scanned: z.boolean().optional(),
  state: fileStateSchema.optional(),
});

export type FileMatch = z.output<typeof fileMatchSchema>;

export const rankedSpaceFileSchema = spaceFileSummarySchema.extend({
  task: fileTaskSchema,
  to_review: z.boolean(),
});

export type RankedSpaceFile = z.output<typeof rankedSpaceFileSchema>;

export const fileHitSchema = spaceFileSummarySchema.extend({
  match: fileMatchSchema,
});

export type FileHit = z.output<typeof fileHitSchema>;

export const fileHitGroupSchema = z.object({
  task: fileTaskSchema,
  files: z.array(fileHitSchema).readonly(),
});

export type FileHitGroup = z.output<typeof fileHitGroupSchema>;

export const fileMatchCountSchema = z.object({
  task_id: z.string(),
  key: z.string(),
  count: z.number().int().nonnegative(),
});

export type FileMatchCount = z.output<typeof fileMatchCountSchema>;

export const listSpaceFiles = endpoint({
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces/{space}/files",
  input: scope.extend({
    limit: z.number().int().min(1).max(100).optional(),
    cursor: z.string().optional(),
    name: z.string().optional(),
    task: z.string().optional(),
  }),
  answer: z.object({
    items: z.array(fileGroupSchema).readonly(),
    next_cursor: z.string().nullable(),
  }),
  surface: "web_api",
  caller: "web_session",
});

export const fileTaskIdentitySchema = z.object({
  task_id: z.string(),
  key: z.string(),
  short_link: z.string().nullable(),
  title: z.string(),
});

export const listSpaceFileTasks = endpoint({
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces/{space}/files/tasks",
  input: scope.extend({
    limit: z.number().int().min(1).max(100).optional(),
    task: z.string().optional(),
  }),
  answer: z.object({
    items: z.array(fileTaskIdentitySchema).readonly(),
    selected: fileTaskIdentitySchema.optional(),
  }),
  surface: "web_api",
  caller: "web_session",
});

export const listSpaceFilesRanked = endpoint({
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces/{space}/files",
  input: scope.extend({
    group: z.literal("none"),
    limit: z.number().int().min(1).max(100).optional(),
    cursor: z.string().optional(),
    name: z.string().optional(),
    task: z.string().optional(),
  }),
  answer: z.object({
    items: z.array(rankedSpaceFileSchema).readonly(),
    next_cursor: z.string().nullable(),
  }),
  surface: "web_api",
  caller: "web_session",
});

export const searchSpaceFiles = endpoint({
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces/{space}/files",
  input: scope.extend({
    q: fileSearchQuerySchema,
    sort: z.enum(["best", "newest"]).optional(),
    group: z.literal("task").optional(),
    task: z.string().optional(),
    name: z.string().optional(),
    limit: z.number().int().min(1).max(100).optional(),
    cursor: z.string().optional(),
  }),
  answer: z.object({
    items: z.array(fileHitGroupSchema).readonly(),
    matches: z.array(fileMatchCountSchema).readonly(),
    next_cursor: z.string().nullable(),
  }),
  surface: "file_search",
  caller: "web_session",
});

export const fileStorageLimit = z.object({
  kind: z.string(),
  used: z.number().int().nonnegative(),
  included: z.number().int().nonnegative(),
  stop: z.number().int().nonnegative(),
  set_by: z.string(),
  set_by_code: z.string().nullish(),
  set_by_values: z.record(z.string(), z.unknown()).optional(),
});

export const getFileStorage = endpoint({
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces/{space}/files/storage",
  input: scope,
  answer: z.object({
    space_id: z.string(),
    current: z.number().int().nonnegative(),
    older: z.number().int().nonnegative(),
    evidence: z.number().int().nonnegative(),
    total: z.number().int().nonnegative(),
    limits: z.array(fileStorageLimit).readonly().optional(),
  }),
  surface: "web_api",
  caller: "web_session",
});

const fileTarget = scope.extend({ file: z.string() });
const compareSideFields = {
  hidden_runs: z.number().int().nonnegative().optional(),
  download: z.string().optional(),
};
const compareSide = z.union(
  fileVersionSchema.options.map((version) => version.extend(compareSideFields)),
);

export const compareSpaceFile = endpoint({
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces/{space}/files/{file}/compare",
  input: fileTarget.extend({
    from: fileVersionSelector,
    to: fileVersionSelector,
  }),
  answer: z.object({
    id: z.string(),
    namespace_id: z.string(),
    space_id: z.string(),
    key: z.string(),
    name: z.string(),
    from: compareSide,
    to: compareSide,
    difference: z.string().nullable(),
    unavailable: z.enum(["deleted", "too_large", "not_text"]).nullable(),
    largest: z.number().int().nonnegative().nullable(),
  }),
  surface: "web_api",
  caller: "web_session",
});

export type FileComparison = z.output<typeof compareSpaceFile.answer>;

export const restoreFileVersion = endpoint({
  method: "POST",
  path: "/v1/namespaces/{namespace}/spaces/{space}/files/{file}/restore",
  input: fileTarget.extend({ version: z.number().int().positive() }),
  answer: z.object({
    outcome: z.literal("done"),
    id: z.string(),
    key: z.string(),
    namespace_id: z.string(),
    space_id: z.string(),
    short_link: z.string().nullable(),
    version: z.number().int().positive(),
    restored_from: z.string(),
    restored_from_version: z.number().int().positive(),
  }),
  surface: "web_api",
  caller: "web_session",
});

const linkReportAnswer = z.object({
  outcome: z.literal("done"),
  id: z.string(),
  link: linkRecordSchema,
});

export const reportFileLink = endpoint({
  method: "POST",
  path: "/v1/namespaces/{namespace}/spaces/{space}/files/{file}/report",
  input: fileTarget,
  answer: linkReportAnswer,
  surface: "web_api",
  caller: "web_session",
});

export const withdrawLinkReport = endpoint({
  method: "POST",
  path: "/v1/namespaces/{namespace}/spaces/{space}/files/{file}/withdraw-report",
  input: fileTarget,
  answer: linkReportAnswer,
  surface: "web_api",
  caller: "web_session",
});

export const fileVersionDeletePreviewSchema = z.object({
  number: z.number().int().positive(),
  size: z.number().int().nonnegative(),
  created_at: z.string(),
  checks: z
    .array(
      z.object({
        id: z.string(),
        goal: z.string(),
        check: z.string(),
        goal_title: z.string().optional(),
        check_wording: z.string().optional(),
      }),
    )
    .readonly(),
  results: z
    .array(
      z.object({
        task_id: z.string(),
        task: z.string(),
        task_title: z.string().optional(),
        version: z.number().int().positive(),
      }),
    )
    .readonly(),
  pins: z
    .array(
      z.object({
        id: z.string(),
        place: z.number().int().positive(),
        by_id: z.string().optional(),
        by_name: z.string().optional(),
        by_former: z.boolean().optional(),
      }),
    )
    .readonly(),
});

export type FileVersionDeletePreview = z.output<
  typeof fileVersionDeletePreviewSchema
>;

/** Permanently deletes one completed version of a task file. */
export const deleteFileVersion = endpoint({
  method: "DELETE",
  path: "/v1/namespaces/{namespace}/spaces/{space}/files/{file}/versions/{version}",
  input: fileTarget.extend({
    version: fileVersionSelector,
    reason: z.string(),
    confirm: z.boolean().optional(),
    confirmation: z.string().optional(),
  }),
  answer: z.union([
    liveFileDetailSchema.extend({ outcome: z.literal("done") }),
    erasedVersionSchema.extend({
      outcome: z.literal("done"),
      id: z.string().optional(),
    }),
  ]),
  surface: "web_api",
  caller: "web_session",
});

/** Removes a file attached to a check; its finding stays. */
export const removeCheckFile = endpoint({
  method: "DELETE",
  path: "/v1/namespaces/{namespace}/spaces/{space}/files/{file}",
  input: fileTarget.extend({ confirm: z.literal(true) }),
  answer: z.object({ outcome: z.literal("done"), file_id: z.string() }),
  surface: "web_api",
  caller: "web_session",
});

export const getSpaceFile = endpoint({
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces/{space}/files/{file}",
  input: scope.extend({
    file: z.string(),
    v: fileVersionSelector.optional(),
  }),
  answer: fileDetailSchema,
  surface: "web_api",
  caller: "web_session",
});

const latestResultSchema = z.object({
  space: spaceIdentitySchema,
  task: fileTaskSchema,
  version: z.number().int().positive(),
  delivered_at: z.string(),
  review: z.string(),
  to_review: z.boolean(),
  waits_on_you: z.boolean(),
  agent: z.object({
    id: z.string(),
    name: z.string(),
    vendor: vendor.optional(),
    sponsor: fileAdderSchema.optional(),
  }),
  files: z.array(spaceFileSummarySchema).readonly(),
});

export type LatestResultAnswer = z.output<typeof latestResultSchema>;

export const listNamespaceResults = endpoint({
  method: "GET",
  path: "/v1/namespaces/{namespace}/files",
  input: z.object({
    namespace: z.string(),
    view: z.literal("results"),
    space_id: z.string().optional(),
    limit: z.number().int().min(1).max(100).optional(),
    cursor: z.string().optional(),
  }),
  answer: z.object({
    items: z.array(latestResultSchema).readonly(),
    next_cursor: z.string().nullable(),
  }),
  surface: "files_page",
  caller: "web_session",
});

// Server minimum non-final part size; stays under Next's 10 MB proxy limit and nginx's 7 MB limit.
export const UPLOAD_PART_BYTES = 5 * 1024 * 1024;

export function isRetryableUploadStatus(
  status: number,
  code?: string,
): boolean {
  if (status === 501) return false;
  return (
    status === 408 ||
    status === 429 ||
    status >= 500 ||
    (status === 409 && code === "idempotency.in_progress")
  );
}

export const uploadStoreAnswerSchema = z.object({
  outcome: z.literal("done"),
  id: z.string(),
  namespace_id: z.string(),
  space_id: z.string(),
  task_id: z.string(),
  file: z.object({
    id: z.string(),
    key: z.string(),
    short_link: z.string().nullable(),
  }),
  declared_size: z.number().int().nonnegative(),
  received: z.number().int().nonnegative(),
  state: z.literal("open"),
});

export const uploadFileAnswerSchema = z.object({
  outcome: z.literal("done"),
  id: z.string(),
  namespace_id: z.string(),
  space_id: z.string(),
  store_id: z.string(),
  task_id: z.string(),
  key: z.string(),
  name: z.string(),
  size: z.number().int().nonnegative(),
  state: fileStateSchema,
});

export const uploadProgressSchema = z.object({
  outcome: z.literal("done"),
  namespace_id: z.string(),
  space_id: z.string(),
  file_id: z.string(),
  store_id: z.string(),
  received: z.number().int().nonnegative(),
});

export type UploadStoreAnswer = z.output<typeof uploadStoreAnswerSchema>;
export type UploadFileAnswer = z.output<typeof uploadFileAnswerSchema>;
export type UploadProgress = z.output<typeof uploadProgressSchema>;

export const startTaskUpload = endpoint({
  method: "POST",
  path: "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/upload",
  input: scope.extend({
    task: z.string(),
    name: z.string().min(1),
    size: z.number().int().nonnegative().optional(),
    content: z.string().optional(),
    encoding: z.literal("utf-8").optional(),
  }),
  answer: z.union([uploadFileAnswerSchema, uploadStoreAnswerSchema]),
  surface: "web_uploads",
  caller: "web_session",
});

export const sendUploadPart = endpoint({
  method: "POST",
  path: "/v1/namespaces/{namespace}/spaces/{space}/files/{file}/upload",
  queryInput: true,
  input: scope.extend({
    file: z.string(),
    store: z.string(),
    offset: z.number().int().nonnegative(),
  }),
  answer: uploadProgressSchema,
  surface: "web_uploads",
  caller: "web_session",
});

export const reportUpload = endpoint({
  method: "POST",
  path: "/v1/namespaces/{namespace}/spaces/{space}/files/{file}/upload",
  queryInput: true,
  input: scope.extend({
    file: z.string(),
    store: z.string(),
    sent: z.number().int().nonnegative(),
  }),
  answer: uploadFileAnswerSchema,
  surface: "web_uploads",
  caller: "web_session",
});
