import type { TaskFileAdding } from "../views/spaces/tasks/task-page/add-file";

const noop = () => {};

export const taskUploadAddOnly: TaskFileAdding = {
  onChoose: noop,
  onDrop: noop,
  onDismiss: noop,
  rows: [],
};

export const taskUploadSending: TaskFileAdding = {
  ...taskUploadAddOnly,
  onRetry: noop,
  rows: [
    {
      key: "row-1",
      name: "signed-catering-quote-final-revision-from-vendor.pdf",
      size: 14_680_064,
      phase: "sending",
      received: 10_485_760,
    },
    {
      key: "row-2",
      name: "launch-venue-floorplan.jpg",
      size: 2_400_000,
      phase: "queued",
      received: 0,
    },
  ],
};

export const taskUploadSecretRefusal: TaskFileAdding = {
  ...taskUploadAddOnly,
  rows: [
    {
      key: "row-secret",
      name: "staging-config-notes.txt",
      size: 4_820,
      phase: "refused",
      received: 0,
      code: "file.secret_found",
      detail:
        "staging-config-notes.txt holds a secret on line 14; remove it and store again.",
    },
  ],
};

export const taskUploadRenamed: TaskFileAdding = {
  ...taskUploadAddOnly,
  rows: [
    {
      key: "row-renamed",
      name: "signed-catering-quote-final-revision-from-vendor.pdf",
      assignedName: "signed-catering-quote-final-revision-from-vendor-2.pdf",
      size: 2_400_000,
      phase: "sent",
      received: 2_400_000,
    },
  ],
};

export const taskUploadFailed: TaskFileAdding = {
  ...taskUploadAddOnly,
  onRetry: noop,
  rows: [
    {
      key: "row-failed",
      name: "signed-catering-quote.pdf",
      size: 14_680_064,
      phase: "failed",
      received: 5_242_880,
      code: "network",
    },
    {
      key: "row-unavailable",
      name: "launch-venue-floorplan.jpg",
      size: 2_400_000,
      phase: "failed",
      received: 0,
      status: 503,
      code: "http_503",
    },
    {
      key: "row-too-big",
      name: "launch-film.mov",
      size: 128_000_000,
      phase: "refused",
      received: 0,
      status: 413,
      code: "http_413",
    },
  ],
};

export const taskUploadReportUnknown: TaskFileAdding = {
  ...taskUploadAddOnly,
  onRetry: noop,
  rows: [
    {
      key: "row-unknown",
      name: "q4-board-update.pptx",
      size: 4_200_000,
      phase: "failed",
      received: 4_200_000,
      code: "report.unknown",
    },
  ],
};
