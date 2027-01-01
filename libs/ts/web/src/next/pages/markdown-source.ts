import type { FilePreviewText } from "../../api/previews";

type MarkdownCut = Extract<FilePreviewText, { form: "markdown" }>["cut"];

export class MarkdownSourceError extends Error {
  readonly status: number;

  constructor(status: number) {
    super("Could not read Markdown source");
    this.status = status;
  }
}

export async function readMarkdownSource(
  url: URL,
  cut: MarkdownCut,
  signal: AbortSignal,
): Promise<string> {
  const bytes = cut?.unit === "bytes" ? cut.shown : undefined;
  const lines = cut?.unit === "lines" ? cut.shown : undefined;
  if (bytes === 0 || lines === 0) return "";
  const response = await fetch(url, {
    signal,
    cache: "no-store",
    headers:
      bytes === undefined
        ? undefined
        : { Range: `bytes=0-${String(bytes - 1)}` },
  });
  if (!response.ok || !response.body)
    throw new MarkdownSourceError(response.status);
  const reader = response.body.getReader();
  const decoder = new TextDecoder("utf-8", { fatal: true });
  const parts: string[] = [];
  let read = 0;
  let line = 0;
  try {
    for (;;) {
      const { done, value } = await reader.read();
      if (done) {
        parts.push(decoder.decode());
        break;
      }
      const chunk =
        bytes === undefined ? value : value.subarray(0, bytes - read);
      read += chunk.byteLength;
      const text = decoder.decode(chunk, { stream: true });
      let end = -1;
      if (lines !== undefined) {
        while ((end = text.indexOf("\n", end + 1)) !== -1) {
          if (++line === lines) break;
        }
      }
      parts.push(end === -1 ? text : text.slice(0, end + 1));
      if (end !== -1 || read === bytes) break;
    }
  } finally {
    await reader.cancel().catch(() => undefined);
  }
  return parts.join("");
}
