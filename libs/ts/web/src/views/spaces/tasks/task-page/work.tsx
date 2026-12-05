"use client";

import {
  ResultReader,
  type ResultReaderProps,
} from "@lorebay/ui/result-reader";
import { FileWarning } from "./files-tab";
import { Mark, Named } from "./frame";
import { Headline } from "./tabs";
import type { TaskView } from "./use-task";

export type {
  FileComment,
  ReviewReading,
  ReadingNote,
} from "@lorebay/ui/result-reader";

type WorkProps = Pick<
  ResultReaderProps,
  | "documents"
  | "reading"
  | "compact"
  | "showComments"
  | "onShowComments"
  | "fileComments"
  | "onWhenAppeared"
> & { view: TaskView };

function getBottomBoundary(reader: HTMLElement) {
  return reader
    .closest("[data-task-view], [data-task-panel]")
    ?.querySelector("[data-dock], [data-task-foot]");
}

export function Work({ view, fileComments, ...props }: WorkProps) {
  const request = view.readingFileRequest;
  return (
    <ResultReader
      {...props}
      fileComments={fileComments}
      version={view.version}
      fileId={view.resultFile}
      onFileChange={view.selectReadingFile}
      request={request}
      getBottomBoundary={getBottomBoundary}
      phone={view.phone}
      constrained={view.tight}
      historyBelow={Boolean(view.content.history?.length)}
      reviewActive={view.decisionAsk?.kind === "verdict"}
      footer={<Headline view={view} />}
      warning={(id) => {
        const file = view.files.find(
          (candidate) => candidate.id === id && candidate.hiddenRun,
        );
        return file && <FileWarning file={file} />;
      }}
      renderAuthor={(author) => <Mark name={author} />}
      renderName={(label) => <Named>{label}</Named>}
    />
  );
}
