import { agent, world } from "../../story-data/world";
import { taskFiles } from "../file-tile/file-tile.fixtures";
import type { FileTileProps } from "../file-tile";
import type { FileStackCardProps } from "./file-stack-card";

type StackExample = Pick<
  FileStackCardProps,
  | "name"
  | "files"
  | "fileType"
  | "age"
  | "author"
  | "previewLimit"
  | "allFilesHref"
>;

export function refundReceipts(count: number): FileTileProps[] {
  const amounts = [85, 42, 120, 64, 230, 19, 148, 56, 99, 37, 175, 68] as const;
  let order = 4800;
  return Array.from({ length: count }, (_, index) => {
    order += index % 3 === 1 ? 2 : 1;
    if (order === 4821) order += 1;
    return {
      name: `refund-${String(order)}.pdf`,
      preview: {
        kind: "pdf",
        draw: "receipt",
        no: order,
        amount: `$${String((amounts[index % amounts.length] ?? 0) + Math.floor(index / amounts.length) * 7)}`,
      },
      size: `${String(38 + ((index * 5) % 9))} KB`,
      version: "v1",
      age: "2 h",
    };
  });
}

export const harborName = agent("harbor")?.name ?? "Harbor";

const mixed = [
  {
    name: "welcome-banner.png",
    size: "220 KB",
    unscanned: true,
    preview: { kind: "image", initial: world.org.initial },
  },
  {
    name: "welcome-email-1.md",
    size: "3 KB",
    preview: {
      kind: "md",
      head: "Welcome to Rowanfield",
      lines: [
        "Hi {first name}, you're set up as an Rowanfield partner.",
        "Here's what happens in your first week.",
      ],
    },
  },
  {
    name: "partners-onboarded.svg",
    size: "9 KB",
    unscanned: true,
    preview: {
      kind: "svg",
      title: "Partners onboarded",
      bars: [12, 20, 34, 41, 58, 64, 70, 82],
    },
  },
  {
    name: "welcome-email-2.md",
    size: "2 KB",
    preview: {
      kind: "md",
      head: "Your first refund",
      lines: [
        "Partner refunds go to Dana first.",
        "Most are paid in two days.",
      ],
    },
  },
  {
    name: "welcome-walkthrough.mp4",
    size: "14 MB",
    unscanned: true,
    preview: { kind: "video", duration: "0:48" },
  },
] satisfies FileTileProps[];

export const stackExamples = {
  two: {
    name: "Refund receipts",
    files: refundReceipts(2),
    fileType: "PDFs",
    author: harborName,
    age: "2 h",
  },
  receipts: {
    name: "Refund receipts",
    files: refundReceipts(12),
    fileType: "PDFs",
    author: harborName,
    age: "2 h",
  },
  many: {
    name: "Refund receipts",
    files: refundReceipts(48),
    fileType: "PDFs",
    author: harborName,
    age: "2 h",
  },
  mixed: {
    name: "Welcome email assets",
    files: mixed.map((file) => ({ ...file, version: "v1", age: "20 min" })),
    fileType: "files",
    author: harborName,
    age: "20 min",
  },
  worst: {
    name: "Refund receipts for partner orders shipped outside the EU before the holiday cutoff",
    files: refundReceipts(312),
    fileType: "PDFs",
    author: "Accounts-Payable-Reconciler-West",
    age: "Nov 2",
    previewLimit: 48,
    allFilesHref: "#all-files",
  },
} satisfies Record<string, StackExample>;

export type StackExampleKey = keyof typeof stackExamples;

export const refundSiblings = taskFiles;

export const welcomeSibling = {
  name: "week-2-checklist.md",
  version: "v2",
  size: "2 KB",
  age: "4 min",
  draft: true,
  preview: {
    kind: "md",
    head: "Week 2 checklist",
    lines: [
      "- Book the first partner calls",
      "- Send the last five welcome emails",
      "- Share the Crew launch preview",
    ],
  },
} satisfies FileTileProps;
