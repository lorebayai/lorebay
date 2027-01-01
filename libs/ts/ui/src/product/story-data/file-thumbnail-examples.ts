import { world } from "./world";

const worldFileSize = (name: string) =>
  world.files.find((file) => file.name === name)?.size ?? "";

export const fileThumbnailStillUri =
  "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='240' height='144' viewBox='0 0 240 144'%3E%3Crect width='240' height='144' fill='%23ffffff'/%3E%3Crect x='24' y='18' width='192' height='108' rx='6' fill='%23f1eee9' stroke='%23d8d3cb'/%3E%3Crect x='40' y='36' width='96' height='10' rx='5' fill='%2310262c'/%3E%3Crect x='40' y='58' width='160' height='6' rx='3' fill='%23898279'/%3E%3Crect x='40' y='72' width='132' height='6' rx='3' fill='%23898279'/%3E%3Crect x='40' y='92' width='72' height='18' rx='4' fill='%231f6f78'/%3E%3C/svg%3E";

export const fileThumbnailInvalidUri = "data:image/png;base64,invalid";

export const fileThumbnailPreviewExamples = {
  still: {
    name: "tidewater-invoice-oct.pdf",
    extension: ".pdf",
    size: worldFileSize("tidewater-invoice-oct.pdf"),
    title: "Still",
    caption: "scaled preview image",
    worst: {
      name: "2026-11-20 Tidewater Print invoice October (final, signed, v3).pdf",
      size: "18.4 MB",
    },
  },
  stillFallback: {
    name: "rowanfield-logo.png",
    extension: ".png",
    size: worldFileSize("rowanfield-logo.png"),
    title: "Still fallback",
    caption: "kind fallback after error",
    worst: {
      name: "northwind-industries-holdings-international-logo-final-2400x2400.png",
      size: "24.8 MB",
    },
  },
  videoPoster: {
    name: "checkout-walkthrough.mp4",
    extension: ".mp4",
    size: "38 MB",
    duration: "2:14",
    title: "Video poster",
    caption: "static frame and duration",
    worst: {
      name: "2026-11-20-checkout-walkthrough-partner-orders-outside-eu-final-v3.mp4",
      size: "1.4 GB",
      duration: "1:12:08",
    },
  },
  sheetCounts: {
    name: "pricing-sheet.csv",
    rows: 1240,
    cols: 9,
    title: "Sheet counts",
    caption: "grid glyph with row and column counts",
    worst: {
      name: "pricing-every-plan-every-region-2019-2026 (export, do not edit).csv",
      rows: 1284000,
      cols: 312,
    },
  },
  audio: {
    name: "customer-call.m4a",
    duration: "14:08",
    title: "Audio",
    caption: "duration glyph and length",
    worst: {
      name: "rowanfield-onboarding-call-full-recording-final.m4a",
      duration: "1:42:55",
    },
  },
  archive: {
    name: "brand-kit.zip",
    entries: 14,
    title: "Archive",
    caption: "kind glyph with entry count",
    worst: {
      name: "partner-kit-final-final-REVIEWED-2026-11-20.zip",
      entries: 1284,
    },
  },
  preparing: {
    name: "Q4-forecast.xlsx",
    title: "Preparing",
    caption: "never a blank tile",
    worst: {
      name: "Q4-forecast-all-regions-all-plans (Dana's copy).xlsx",
    },
  },
  linkCover: {
    name: "partner-briefing-link",
    title: "Link cover",
    monogram: "P",
  },
} as const;
