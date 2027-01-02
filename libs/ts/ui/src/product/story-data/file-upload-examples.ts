export const fileUploadExamples = {
  chosen: {
    name: "launch-venue-floorplan.jpg",
    size: 2_400_000,
    kind: "image" as const,
    phase: "chosen" as const,
    received: 0,
    indeterminate: false,
    progressLabel: "Sending \u2068launch-venue-floorplan.jpg\u2069",
  },
  singlePart: {
    name: "launch-venue-floorplan.jpg",
    size: 2_400_000,
    kind: "image" as const,
    phase: "sending" as const,
    statusLabel: "Sending",
    received: 0,
    indeterminate: true,
    progressLabel: "Sending \u2068launch-venue-floorplan.jpg\u2069",
  },
  multiPart: {
    name: "signed-catering-quote.pdf",
    size: 14_680_064,
    kind: "pdf" as const,
    phase: "sending" as const,
    statusLabel: "Sending",
    received: 10_485_760,
    indeterminate: false,
    progressLabel: "Sending \u2068signed-catering-quote.pdf\u2069",
  },
  queued: {
    name: "launch-venue-floorplan.jpg",
    size: 2_400_000,
    kind: "image" as const,
    phase: "queued" as const,
    statusLabel: "Waiting",
    received: 0,
    indeterminate: true,
    progressLabel: "Sending \u2068launch-venue-floorplan.jpg\u2069",
  },
  refused: {
    name: "Launch film.mov",
    size: 4_820,
    kind: "video" as const,
    phase: "refused" as const,
    received: 0,
    indeterminate: false,
    progressLabel: "Sending \u2068Launch film.mov\u2069",
    message: "Too big",
  },
  failed: {
    name: "signed-catering-quote.pdf",
    size: 14_680_064,
    kind: "pdf" as const,
    phase: "failed" as const,
    received: 5_242_880,
    indeterminate: false,
    progressLabel: "Sending \u2068signed-catering-quote.pdf\u2069",
    message: "No connection",
    retryLabel: "Send again",
  },
  sent: {
    name: "launch-venue-floorplan-2.jpg",
    size: 2_400_000,
    kind: "image" as const,
    phase: "sent" as const,
    received: 2_400_000,
    indeterminate: false,
    progressLabel: "Sending \u2068launch-venue-floorplan-2.jpg\u2069",
    statusLabel: "Just added",
    refreshLabel: "Refresh",
  },
} as const;

export const fileUploadWords = {
  retryLabel: "Send again",
  removeLabel: "Remove",
  refreshLabel: "Refresh",
  moreLabel: "More actions for the file",
};

export const uploadCases = [
  fileUploadExamples.singlePart,
  fileUploadExamples.queued,
  fileUploadExamples.failed,
  {
    ...fileUploadExamples.failed,
    name: "venue-floorplan.jpg",
    message: "Couldn’t be sent",
  },
  fileUploadExamples.refused,
  {
    ...fileUploadExamples.refused,
    name: "guest-list.csv",
    message: "Not allowed",
  },
  {
    ...fileUploadExamples.refused,
    name: "speaker-notes.txt",
    message: "The file contains a secret on line 14.",
  },
  {
    ...fileUploadExamples.refused,
    name: "dinner-menu.pdf",
    message: "Couldn’t be sent",
  },
  {
    ...fileUploadExamples.failed,
    name: "q4-board-update.pptx",
    message: "Not clear yet whether this was added",
  },
  fileUploadExamples.sent,
  {
    ...fileUploadExamples.sent,
    name: "venue-map.jpg",
    statusLabel: "venue-map.jpg was added as venue-map-2.jpg",
  },
] as const;

export const longUploadStem =
  "CrewLaunchInterviewFollowUpAndDispatchersNotesDecemberReview";
