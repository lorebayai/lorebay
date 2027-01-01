import { useLocale, useTranslations } from "#translator";
import { FileStatus } from "@lorebay/ui/file-list-row";
import { formats } from "@lorebay/ui/format";
import { FilePreview } from "@lorebay/ui/file-preview";
import { fileDownload } from "./file-download";
import {
  fileKindName,
  fileMarkLabel,
  fileMarkTone,
  fileSummary,
  fileWarning,
  versionText,
  type FileRecord,
} from "./files-model";
import { HostText } from "./host-text";

export function FileWarning({ file }: { file?: FileRecord }) {
  const t = useTranslations();
  if (!file) return null;
  if (file.cantOpenNotice) {
    return <FileStatus warning>{file.cantOpenNotice}</FileStatus>;
  }
  const warning = fileWarning(t, file);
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

/** One file's record: what it is, a notice if it needs one, and its content. */
export function FileCard({
  file,
  phone,
  showBack,
  onClose,
  onPrevious,
  onNext,
}: {
  file: FileRecord;
  phone: boolean;
  showBack?: boolean;
  onClose?: () => void;
  onPrevious?: () => void;
  onNext?: () => void;
}) {
  const t = useTranslations();
  const locale = useLocale();
  return (
    <FilePreview
      presentation="task"
      id={file.id}
      title={file.title}
      metadata={
        <>
          {[
            fileKindName(t, file.kind),
            versionText(t, file),
            file.filename,
            file.size === undefined
              ? undefined
              : formats(locale).size(file.size),
          ]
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
      summary={fileSummary(t, file)}
      notice={
        <>
          {file.mark && (
            <FileStatus tone={fileMarkTone(file.mark)}>
              {fileMarkLabel(t, file.mark)}
            </FileStatus>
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
          ? file.tombstone
          : file.preview === "scanning"
            ? t("web.tasks.taskPage.preparingPreview")
            : file.preview === "none"
              ? t("web.tasks.taskPage.noArchivePreview")
              : undefined
      }
      onDownload={fileDownload(file)}
      onPrevious={onPrevious}
      onNext={onNext}
      phone={phone}
      showBack={showBack}
      onClose={onClose}
    />
  );
}
