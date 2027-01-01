import { taskFileMedia } from "@lorebay/ui/story-data";
import type { FileRecord } from "../views/spaces/tasks/task-page/files-model";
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

export const drawingTaskFiles: readonly FileRecord[] = [
  ["interview-notes.md", ""],
  ["Crew FAQ", "Plan table, answers 4 and 9"],
  ["Launch email", "User limit changed to 25"],
  ["Fleet email", "Clarifies that Fleet includes phone support"],
].map(([title, summary]) => ({
  id: title ?? "",
  title: title ?? "",
  filename: title === "interview-notes.md" ? title : `${title ?? ""}.md`,
  summary: summary ?? "",
  group: "support",
  kind: "document",
  taskId: "T-47",
  spaceId: "research",
  download: { text: summary || title || "" },
}));

export const taskUploadLayout: TaskFileAdding = {
  ...taskUploadFailed,
  justAddedIds: new Set(["interview-notes.md"]),
  rows: [
    {
      key: "row-photo",
      name: "team-photo.jpg",
      previewUrl: taskFileMedia.photo,
      size: 16_000_000,
      phase: "sending",
      received: 9_600_000,
    },
    ...taskUploadFailed.rows,
  ],
};

const longNames = [
  "interview-follow-up-team-photo-rowanfield-december-2026.jpg",
  "signed-catering-quote-tidewater-kitchen-launch-dinner-final.pdf",
  "launch-venue-floorplan-with-tables-power-and-exits.jpg",
  "launch-film-full-length-with-interviews-and-subtitles.mov",
];

export const taskUploadLong: TaskFileAdding = {
  ...taskUploadLayout,
  rows: taskUploadLayout.rows.map((row, index) => ({
    ...row,
    name: longNames[index] ?? row.name,
  })),
};

export const taskUploadFull: TaskFileAdding = {
  ...taskUploadLayout,
  onRefresh: noop,
  rows: [
    ...taskUploadLayout.rows.slice(0, 1),
    ...Array.from({ length: 4 }, (_, index) => ({
      key: `waiting-${String(index)}`,
      name: "interview-notes.md",
      size: 200,
      phase: "queued" as const,
      received: 0,
    })),
    ...taskUploadLayout.rows.slice(1),
    ...taskUploadReportUnknown.rows,
    {
      key: "row-missing",
      name: "photo-notes.md",
      size: 200,
      phase: "failed" as const,
      code: "missing_file",
      received: 0,
    },
  ].map((row, index) => ({
    ...row,
    name:
      "CrewLaunchInterviewFollowUpAndDispatchersNotesDecemberReview" +
      String(index) +
      row.name.slice(row.name.lastIndexOf(".")),
  })),
};

export const longTaskFiles = drawingTaskFiles.map((file, index) => ({
  ...file,
  title:
    [
      "interview-notes-dispatchers-and-drivers-week-51.md",
      "Questions people ask before they move their team to Crew",
      "Launch email to everyone who tried Fleet this year",
    ][index] ?? file.title,
}));

export const germanUploadMessages = {
  sending: "Wird gerade an Lorebay gesendet",
  noConnection: "Keine Verbindung zum Internet",
  sendFailed: "Diese Datei konnte nicht gesendet werden",
  tooBig: "Diese Datei ist zu groß zum Senden",
  justAdded: "Wurde gerade eben hinzugefügt",
  sendAgain: "Erneut senden",
  sendAgainFile: "Erneut senden, {name}",
  remove: "Entfernen",
  removeFile: "{name} entfernen",
};
