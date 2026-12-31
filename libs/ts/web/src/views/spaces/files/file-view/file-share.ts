const types: Readonly<Record<string, string>> = {
  avif: "image/avif",
  csv: "text/csv",
  doc: "application/msword",
  docx: "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
  gif: "image/gif",
  jpeg: "image/jpeg",
  jpg: "image/jpeg",
  json: "application/json",
  md: "text/markdown",
  mp3: "audio/mpeg",
  mp4: "video/mp4",
  pdf: "application/pdf",
  png: "image/png",
  pptx: "application/vnd.openxmlformats-officedocument.presentationml.presentation",
  txt: "text/plain",
  webp: "image/webp",
  xlsx: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
};

export function shareType(filename: string) {
  const extension = /\.([a-z0-9]+)$/iu.exec(filename)?.[1]?.toLowerCase();
  return extension && Object.hasOwn(types, extension)
    ? types[extension]
    : undefined;
}

export function canShareFile(filename: string, type: string) {
  try {
    return (
      typeof navigator.share === "function" &&
      navigator.canShare({ files: [new File([], filename, { type })] })
    );
  } catch {
    return false;
  }
}

export async function shareFile(
  href: string,
  filename: string,
  type: string,
  signal: AbortSignal,
) {
  const response = await fetch(href, {
    cache: "no-store",
    redirect: "error",
    signal,
  });
  if (!response.ok || response.redirected) throw new Error();
  const blob = await response.blob();
  signal.throwIfAborted();
  await navigator.share({ files: [new File([blob], filename, { type })] });
}
