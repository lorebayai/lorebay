import type { ReactNode } from "react";
import type { TaskFileAdding } from "./add-file";
import { FilesTab } from "./files-tab";
import type { FileRecord } from "./files-model";
import type { TaskView } from "./use-task";

export function TaskFilesTab({
  view,
  active,
  files = view.files,
  adding,
  heading,
  onCloseFile = view.closeFilePreview,
  previewBackInHeader,
}: {
  view: TaskView;
  active: boolean;
  files?: readonly FileRecord[];
  adding?: TaskFileAdding;
  heading?: ReactNode;
  onCloseFile?: () => void;
  previewBackInHeader?: boolean;
}) {
  const open = view.previewFile;
  return (
    <FilesTab
      active={active}
      files={files}
      openFileId={open && !view.onResultPage(open) ? open : null}
      hasResultDocument={view.hasResultDocument}
      onOpenFile={view.openFilePreview}
      onOpenResult={view.openResultFile}
      onCloseFile={onCloseFile}
      onNavigate={view.navigate}
      phone={view.phone}
      previewBackInHeader={previewBackInHeader}
      sceneStatus={view.scene.status}
      adding={adding}
      heading={heading}
    />
  );
}
