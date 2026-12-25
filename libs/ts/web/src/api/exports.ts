import { z } from "zod";

import { endpoint } from "./endpoint";

export const exportScopeKind = z.enum(["namespace", "space"]);
export type ExportScopeKind = z.infer<typeof exportScopeKind>;

export const exportState = z.enum(["failed", "ready", "running", "voided"]);
export type ExportState = z.infer<typeof exportState>;

export const exportProgress = z.object({
  done: z.int().nonnegative(),
  total: z.int().nonnegative(),
});
export type ExportProgress = z.infer<typeof exportProgress>;

export const exportRecord = z.object({
  id: z.string(),
  scope: exportScopeKind,
  namespace: z.string(),
  space: z.string().nullable(),
  name: z.string(),
  state: exportState,
  progress: exportProgress.nullable(),
  started_by: z.string(),
  started_at: z.iso.datetime({ offset: true }),
  ready_at: z.iso.datetime({ offset: true }).nullable(),
  expires_at: z.iso.datetime({ offset: true }).nullable(),
  size: z.int().nonnegative().nullable(),
});
export type ExportRecord = z.infer<typeof exportRecord>;

const scopeInput = z
  .object({
    namespace: z.string(),
    space: z.string().min(1).optional(),
    org: z.literal(true).optional(),
  })
  .refine(({ space, org }) => (space !== undefined) !== (org === true));

export const createExport = endpoint({
  method: "POST",
  path: "/v1/namespaces/{namespace}/exports",
  input: scopeInput,
  answer: exportRecord.extend({
    outcome: z.enum(["done", "partly_done", "waiting"]),
  }),
  surface: "web_api",
  caller: "web_session",
});

export const getExportByScope = endpoint({
  method: "GET",
  path: "/v1/namespaces/{namespace}/exports",
  input: scopeInput,
  answer: exportRecord,
  surface: "web_api",
  caller: "web_session",
});

export const getExport = endpoint({
  method: "GET",
  path: "/v1/namespaces/{namespace}/exports/{export}",
  input: z.object({ namespace: z.string(), export: z.string() }),
  answer: exportRecord,
  surface: "web_api",
  caller: "web_session",
});

export const getExportContent = endpoint({
  method: "GET",
  path: "/v1/namespaces/{namespace}/exports/{export}/content",
  input: z.object({ namespace: z.string(), export: z.string() }),
  answer: z.never(),
  surface: "web_api",
  caller: "web_session",
});
