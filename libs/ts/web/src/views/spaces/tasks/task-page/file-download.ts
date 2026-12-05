import type { FileRecord } from "./files-model";

export function fileDownload(file: FileRecord) {
  const { download, filename } = file;
  if (!download || !filename) return undefined;
  return () => {
    const link = document.createElement("a");
    if ("url" in download) {
      link.href = download.url;
    } else {
      const url = URL.createObjectURL(
        new Blob([download.text], {
          type: download.type ?? "text/plain;charset=utf-8",
        }),
      );
      link.href = url;
      setTimeout(() => {
        URL.revokeObjectURL(url);
      }, 1000);
    }
    link.download = filename;
    document.body.append(link);
    link.click();
    link.remove();
  };
}
