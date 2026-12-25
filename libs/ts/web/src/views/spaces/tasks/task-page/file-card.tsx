import { useTranslations } from "#translator";
import { FileStatus } from "@lorebay/ui/file-list-row";
import { FilePreview } from "@lorebay/ui/file-preview";
import { fileDownload } from "./file-download";
import {
  fileKindName,
  fileMarkTone,
  fileWarning,
  versionText,
  type FileRecord,
} from "./files-model";
import { HostText } from "./host-text";

export function FileWarning({ file }: { file?: FileRecord }) {
  if (!file) return null;
  const warning = fileWarning(file);
  if (!warning) return null;
  return file.hiddenRun ? (
    <details>
      <summary>
        <FileStatus warning>{warning}</FileStatus>
      </summary>
      <p>
        <q>{file.hiddenRun.words}</q>
      </p>
    </details>
  ) : (
    <FileStatus warning>{warning}</FileStatus>
  );
}

function deletedText(version: number | undefined) {
  return version === undefined
    ? "File deleted"
    : `File v${String(version)} deleted`;
}

/** One file's record: what it is, a notice if it needs one, and its content. */
export function FileCard({
  file,
  phone,
  onClose,
  onPrevious,
  onNext,
}: {
  file: FileRecord;
  phone: boolean;
  onClose?: () => void;
  onPrevious?: () => void;
  onNext?: () => void;
}) {
  const t = useTranslations();
  return (
    <FilePreview
      presentation="task"
      id={file.id}
      title={file.title}
      metadata={
        <>
          {[fileKindName(t, file.kind), versionText(t, file), file.filename]
            .filter(Boolean)
            .join(" · ")}
          {file.host && (
            <>
              {" · "}
              <HostText host={file.host} />
            </>
          )}
        </>
      }
      summary={file.summary}
      notice={
        <>
          {file.mark && (
            <FileStatus tone={fileMarkTone(file.mark)}>{file.mark}</FileStatus>
          )}
          <FileWarning file={file} />
        </>
      }
      sourceHref={file.url}
      media={
        file.asset && (file.kind === "image" || file.kind === "video")
          ? { kind: file.kind, ...file.asset }
          : undefined
      }
      document={file.document}
      version={file.version}
      unavailable={
        file.tombstone
          ? deletedText(file.version)
          : file.preview === "scanning"
            ? "Preparing preview"
            : file.preview === "none"
              ? "No preview for this archive."
              : undefined
      }
      onDownload={fileDownload(file)}
      onPrevious={onPrevious}
      onNext={onNext}
      phone={phone}
      onClose={onClose}
    />
  );
}
