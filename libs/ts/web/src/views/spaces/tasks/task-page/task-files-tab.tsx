import { FilesTab } from "./files-tab";
import type { TaskView } from "./use-task";

export function TaskFilesTab({
  view,
  active,
}: {
  view: TaskView;
  active: boolean;
}) {
  return (
    <FilesTab
      active={active}
      files={view.files}
      openFileId={view.previewFile}
      hasResultDocument={view.hasResultDocument}
      onOpenFile={view.openFilePreview}
      onOpenResult={view.openResultFile}
      onCloseFile={view.closeFilePreview}
      onNavigate={view.navigate}
      phone={view.phone}
      version={
        view.files.some(({ version }) => version !== undefined)
          ? view.version
          : undefined
      }
      sceneWord={view.scene.word}
    />
  );
}
