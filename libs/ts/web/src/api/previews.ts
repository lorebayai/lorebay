import { z } from "zod";

import { liveSlug } from "../live/scope";
import { MAX_LIST_PAGE } from "../web-settings";
import { endpoint } from "./endpoint";

const previewState = z.enum(["preparing", "ready", "failed"]);
const previewFacts = z.object({
  width: z.number().nullable(),
  height: z.number().nullable(),
  pages: z.number().nullable(),
  slide_hashes: z.array(z.string()).nullable(),
  duration_ms: z.number().nullable(),
  rows: z.number().nullable(),
  columns: z.number().nullable(),
  sheets: z.number().nullable(),
  entries: z.number().nullable(),
  frame_interval_ms: z.number().nullable(),
  plays_from_source: z.boolean().nullable(),
});
const preview = z.object({
  version_id: z.string(),
  state: previewState,
  reason: z.string().nullable(),
  detail: z.string().nullable(),
  renditions: z.array(
    z.object({
      kind: z.string(),
      state: z.string(),
      reason: z.string().nullable(),
      parts: z.number(),
    }),
  ),
  facts: previewFacts,
  changed_slides: z.array(z.number()).nullable(),
});

const span = z.object({
  text: z.string(),
  marks: z.array(z.string()),
  token: z.string().optional(),
  href: z.string().optional(),
});
const block = z.object({
  type: z.string(),
  get children() {
    return z.array(block);
  },
  spans: z.array(span),
  level: z.number().optional(),
  start: z.number().optional(),
  src: z.string().optional(),
  rows: z.array(z.array(z.array(span))).optional(),
});
const cut = z
  .object({
    shown: z.number(),
    total: z.number(),
    unit: z.enum(["bytes", "lines", "rows"]),
  })
  .nullable();
const text = z.discriminatedUnion("form", [
  z.object({
    form: z.literal("lines"),
    language: z.string().nullable(),
    lines: z.array(z.object({ number: z.number(), spans: z.array(span) })),
    cut,
    hidden_runs: z.number(),
  }),
  z.object({
    form: z.literal("markdown"),
    blocks: z.array(block),
    cut,
    hidden_runs: z.number(),
  }),
  z.object({
    form: z.literal("table"),
    sheets: z.array(
      z.object({
        name: z.string().nullable(),
        rows_total: z.number(),
        columns_total: z.number(),
        rows: z.array(z.array(z.string())),
      }),
    ),
    cut,
    hidden_runs: z.number(),
  }),
]);
const listing = z.object({
  entries_total: z.number(),
  entries: z.array(
    z.object({
      path: z.string(),
      size: z.number(),
      kind: z.enum(["file", "folder"]),
    }),
  ),
  cut,
});
const grant = z.object({
  token: z.string(),
  address: z.string(),
  expires_at: z.string(),
  preview,
  scripts: z.enum(["on", "off"]).optional(),
  tab_key: z.string().optional(),
});
const refused = z.object({
  refusal: z.object({ code: z.string(), detail: z.string() }),
});

export type FilePreview = z.output<typeof preview>;
export type PreviewGrant = z.output<typeof grant>;
export type FilePreviewText = z.output<typeof text>;
export type FilePreviewListing = z.output<typeof listing>;

export type PlainFilePreview = {
  kind: string;
  grant?: PreviewGrant;
  preview?: FilePreview;
  overLimit?: { size: number; limit: number };
  text?: FilePreviewText;
  listing?: FilePreviewListing;
  fault: boolean;
};

export function plainViewerRendition(data?: PlainFilePreview) {
  if (!data?.grant) return;
  const ready = (kind: string) =>
    data.preview?.renditions.some(
      (part) => part.kind === kind && part.state === "ready",
    );
  if ((data.kind === "image" || data.kind === "svg") && ready("display"))
    return "display";
  if (ready("pages") && data.preview?.facts.pages) return "pages";
  if ((data.kind === "video" || data.kind === "page") && ready("still"))
    return "still";
}

export type TilePreviewEntry =
  | { kind: "grant"; grant: PreviewGrant }
  | { kind: "purpose_not_offered"; preview: FilePreview }
  | { kind: "missing" }
  | { kind: "fault" };

export type TilePreviewMap = {
  previewsReleased: boolean;
  ok: boolean;
  entries: Record<string, TilePreviewEntry>;
};

const namespace = z.union([z.uuid(), liveSlug]);
const grantPath = "/v1/namespaces/{namespace}/preview-grants";

export const issuePreviewGrants = endpoint({
  method: "POST",
  path: grantPath,
  input: z.object({
    namespace,
    items: z
      .array(
        z.object({
          version_id: z.string(),
          purpose: z.enum(["rendition", "media", "frame", "tab"]),
        }),
      )
      .min(1)
      .max(MAX_LIST_PAGE),
    client_hints: z
      .object({
        ua: z.string().optional(),
        ua_platform: z.string().optional(),
      })
      .optional(),
  }),
  answer: z.object({ items: z.array(z.union([z.object({ grant }), refused])) }),
  caller: "web_session",
  surface: "previews",
  noIdempotencyKey: true,
});

export const previewRenewalInput = z.strictObject({
  namespace,
  tokens: z.array(z.string().min(1)).min(1).max(MAX_LIST_PAGE),
});

export const renewPreviewGrants = endpoint({
  method: "POST",
  path: `${grantPath}/renewals`,
  input: previewRenewalInput,
  answer: z.object({
    items: z.array(z.union([z.object({ expires_at: z.string() }), refused])),
  }),
  caller: "web_session",
  surface: "previews",
  noIdempotencyKey: true,
});

const previewRead = {
  method: "GET",
  input: z.object({
    namespace,
    space: z.string(),
    file: z.string(),
    version: z.string(),
  }),
  caller: "web_session",
  surface: "previews",
} as const;
const previewPath =
  "/v1/namespaces/{namespace}/spaces/{space}/files/{file}/versions/{version}/preview";

export const getFilePreview = endpoint({
  ...previewRead,
  path: previewPath,
  answer: preview,
});
export const getFilePreviewText = endpoint({
  ...previewRead,
  path: `${previewPath}/text`,
  answer: text,
});
export const getFilePreviewListing = endpoint({
  ...previewRead,
  path: `${previewPath}/listing`,
  answer: listing,
});

// These widths are the rendition parts served by the preview route.
const stillWidths = [240, 480, 960] as const;

export function chooseStillWidth(renderedPx: number, dpr = 1): 240 | 480 | 960 {
  const pixels = renderedPx * (dpr || 1);
  return stillWidths.find((width) => width >= pixels) ?? stillWidths[2];
}

export function previewPartUrl(grantAddress: string, part: string): string {
  return new URL(part, grantAddress).href;
}
