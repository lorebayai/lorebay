import { FilesTab } from "./files-tab";
import type { FileRecord } from "./files-model";
import type { TaskView } from "./use-task";

export function TaskFilesTab({
  view,
  active,
  files = view.files,
}: {
  view: TaskView;
  active: boolean;
  files?: readonly FileRecord[];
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
      onCloseFile={view.closeFilePreview}
      onNavigate={view.navigate}
      phone={view.phone}
      sceneStatus={view.scene.status}
    />
  );
}
