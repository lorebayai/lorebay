import { Presentation, Sheet } from "lucide-react";
import { agent, person, world } from "../../story-data/world";
import type { ActorIdentity } from "../../shared/actor-mark";
import type { FileTileProps } from "./file-tile";

export type ExampleFile = Pick<
  FileTileProps,
  | "name"
  | "preview"
  | "kind"
  | "age"
  | "version"
  | "author"
  | "draft"
  | "verdict"
  | "unscanned"
  | "pinned"
> & { size: string };

function worldFile(name: string) {
  const file = world.files.find((record) => record.name === name);
  if (!file)
    throw new Error(
      "File tiles need the shared file metadata for each format.",
    );
  return { name: file.name, kind: file.kind, size: file.size, age: file.age };
}

const harbor: ActorIdentity = {
  kind: "agent",
  name: agent("harbor")?.name ?? "Harbor",
  tone: "tint-3",
};

const refundTerms = {
  name: "refund-terms.pdf",
  kind: "PDF",
  preview: {
    kind: "pdf",
    draw: "doc",
    title: "Refund terms",
    sub: "Rowanfield · from Nov 1",
  },
  size: "310 KB",
  version: "v2",
  age: "2 h",
  author: harbor,
} satisfies ExampleFile;

const refundPolicy = {
  ...worldFile("refund-policy.md"),
  version: "v3",
  preview: {
    kind: "md",
    head: "Refund policy",
    lines: [
      "When we refund in full, in part, or not at all.",
      "We refund an order in full when it arrives damaged,",
      "arrives more than five days late, or never arrives.",
    ],
  },
  author: harbor,
} satisfies ExampleFile;

const refundsByWeek = {
  name: "refunds-by-week.svg",
  kind: "SVG",
  size: "12 KB",
  version: "v1",
  age: "1 d",
  preview: {
    kind: "svg",
    title: "Refunds by week",
    bars: [38, 52, 44, 61, 72, 56, 47, 66],
  },
  author: harbor,
  unscanned: true,
} satisfies ExampleFile;

const pricing = {
  ...worldFile("pricing-sheet.csv"),
  version: "v4",
  preview: {
    kind: "sheet",
    rows: "1,240",
    cols: "9",
    cells: [
      ["Plan", "Region", "Monthly", "Yearly", "Student"],
      ["Starter", "US", "$12", "$120", "20%"],
      ["Growth", "US", "$24", "$240", "20%"],
      ["Team", "US", "$40", "$400", "15%"],
    ],
  },
  author: {
    kind: "agent",
    name: agent("quill")?.name ?? "Quill",
    tone: "tint-1",
  },
} satisfies ExampleFile;

const forecast = {
  ...worldFile("Q4-forecast.xlsx"),
  kind: "Spreadsheet",
  preview: { kind: "preparing", icon: Sheet },
  author: { kind: "person", name: person("dana")?.name ?? "Dana Brooks" },
} satisfies ExampleFile;

const keynote = {
  ...worldFile("crew-launch-preview.key"),
  preview: {
    kind: "none",
    icon: Presentation,
    extension: ".key",
    label: "Keynote",
    size: worldFile("crew-launch-preview.key").size,
    reason: "Lorebay can't preview Keynote files",
  },
  unscanned: true,
  author: { kind: "person", name: person("miles")?.name ?? "Miles Carter" },
} satisfies ExampleFile;

const logo = {
  ...worldFile("rowanfield-logo.png"),
  preview: { kind: "image", initial: world.org.initial },
  author: { kind: "person", name: person("alex")?.name ?? "Alex Novak" },
  unscanned: true,
} satisfies ExampleFile;

const video = {
  name: "checkout-walkthrough.mp4",
  size: "38 MB",
  version: "v1",
  age: "1 d",
  preview: { kind: "video", duration: "2:14" },
  unscanned: true,
} satisfies ExampleFile;

const invoice = {
  ...worldFile("tidewater-invoice-oct.pdf"),
  age: "Oct 31",
  preview: {
    kind: "pdf",
    draw: "invoice",
    org: "Tidewater Print",
    to: "Bill to Rowanfield · Oct 31",
    items: [
      ["Brochures × 2,000", "$640"],
      ["Posters, A2 × 50", "$420"],
      ["Delivery", "$180"],
    ],
    total: "$1,240",
  },
} satisfies ExampleFile;

export const taskFiles: readonly ExampleFile[] = [
  refundTerms,
  refundPolicy,
  refundsByWeek,
];

export const folderFiles: readonly ExampleFile[] = [
  refundTerms,
  refundPolicy,
  refundsByWeek,
  pricing,
  forecast,
  keynote,
  logo,
];

export const fileStates: readonly [string, ExampleFile][] = [
  ["Verdict differs", { ...refundTerms, verdict: "to-review" }],
  ["Verdict differs", { ...pricing, verdict: "accepted" }],
  [
    "Verdict differs",
    {
      name: "refund-rules.json",
      size: "1 KB",
      age: "2 h",
      version: "v1",
      verdict: "returned",
      preview: {
        kind: "code",
        lines: [
          "{",
          ["  ", '"cap"', ": 500,"],
          ["  ", '"currency"', ': "USD",'],
          ["  ", '"partner_refunds"', ': "dana",'],
          ["  ", '"eu_vat"', ": true"],
          "}",
        ],
      },
    },
  ],
  ["Verdict, not scanned", { ...video, verdict: "declined" }],
  [
    "Draft",
    {
      name: "week-2-checklist.md",
      size: "2 KB",
      age: "4 min",
      version: "v2",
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
    },
  ],
  ["No preview", keynote],
  [
    "Pinned version",
    {
      ...invoice,
      pinned: { at: "v3", newer: { version: "v4", href: "#version-v4" } },
    },
  ],
  ["Preparing", forecast],
  ["Not scanned", logo],
];

const longEntry =
  "Refunds for partner orders shipped outside the EU before the holiday cutoff";

export const worstFiles: readonly ExampleFile[] = [
  {
    ...invoice,
    name: "2026-11-20 Tidewater Print invoice October (final, signed, v3).pdf",
    size: "9.9 MB",
    version: "v12",
    age: "Nov 2",
    preview: {
      ...invoice.preview,
      org: "Tidewater Print and Packaging International",
      to: "Bill to Northwind Industries Holdings International · Oct 31",
      total: "$9,999.99",
      items: [
        ["Brochures, tri-fold, recycled stock × 12,000", "$4,280"],
        ["Posters, A2, matte, outdoor-rated × 500", "$3,640"],
        ["Express delivery to six warehouses", "$2,079.99"],
      ],
    },
  },
  {
    ...refundPolicy,
    name: "refunds-for-partner-orders-shipped-outside-the-eu-before-the-holiday-cutoff.md",
    version: "v41",
    age: "Nov 2",
    preview: {
      kind: "md",
      head: longEntry,
      lines: [
        "Partner orders shipped outside the EU before the cutoff follow the partner terms.",
        "Refunds_for_partner_orders_outside_the_EU_before_the_holiday_cutoff",
      ],
    },
  },
  {
    name: "退款说明-王小明.pdf",
    size: "310 KB",
    version: "v1",
    age: "Nov 2",
    preview: {
      kind: "pdf",
      draw: "doc",
      title: "退款说明",
      sub: "王小明 · 11月1日",
    },
  },
  {
    name: "partner-kit-final-final-REVIEWED-2026-11-20.numbers",
    size: "1.9 GB",
    version: "v1",
    age: "Nov 2",
    unscanned: true,
    preview: {
      kind: "none",
      icon: Sheet,
      extension: ".numbers",
      label: "Numbers",
      size: "1.9 GB",
      reason: "Lorebay can't preview Numbers files, and previews stop at 40 MB",
    },
  },
  {
    ...video,
    name: "2026-11-20-checkout-walkthrough-partner-orders-outside-eu-final-v3.mp4",
    size: "2.4 GB",
    version: "v3",
    age: "Nov 2",
    preview: { kind: "video", duration: "1:12:08" },
  },
];

function sheet(
  headings: readonly string[],
  rows: string,
): FileTileProps["preview"] {
  return {
    kind: "sheet",
    rows,
    cols: String(headings.length),
    cells: [
      headings,
      ["4801", "Elena", "$85", "Nov 18", "ok"],
      ["4803", "Dana", "$42", "Nov 18", "ok"],
      ["4804", "Miles", "$120", "Nov 19", "ok"],
    ],
  };
}

export const supportingFiles = [
  {
    name: "orders-batch-3.csv",
    size: "18 KB",
    age: "2 h",
    kind: "CSV",
    author: harbor,
    preview: sheet(["Order", "Owner", "Total", "Date", "State"], "24"),
  },
  {
    name: "refund-log.txt",
    size: "4 KB",
    age: "4 min",
    kind: "Text",
    author: harbor,
    preview: {
      kind: "md",
      head: "refund-log",
      lines: [
        "4801 matched, $85, refunded",
        "4803 matched, $42, refunded",
        "4804 matched, $120, refunded",
      ],
    },
  },
  {
    name: "chargeback-notes.md",
    size: "2 KB",
    age: "1 h",
    kind: "Markdown",
    author: harbor,
    preview: {
      kind: "md",
      head: "Chargeback notes",
      lines: [
        "Two orders were charged back before we refunded.",
        "Both are in Escalations.",
      ],
    },
  },
  {
    name: "eu-vat-rates.csv",
    size: "1 KB",
    age: "1 d",
    kind: "CSV",
    author: harbor,
    preview: {
      kind: "sheet",
      rows: "27",
      cols: "3",
      cells: [
        ["Country", "Rate", "Since"],
        ["DE", "19%", "2007"],
        ["FR", "20%", "2014"],
        ["NL", "21%", "2012"],
      ],
    },
  },
  {
    name: "partner-list.csv",
    size: "3 KB",
    age: "1 d",
    kind: "CSV",
    author: harbor,
    preview: sheet(["Partner", "Owner", "Cap", "Since", "Tier"], "38"),
  },
  {
    name: "matching-report.pdf",
    size: "96 KB",
    age: "20 min",
    kind: "PDF",
    author: harbor,
    preview: {
      kind: "pdf",
      draw: "doc",
      title: "Matching report",
      sub: "Batch 3 · 18 of 24",
    },
  },
] as const satisfies readonly ExampleFile[];

export const worstSupportingFiles: readonly ExampleFile[] = [
  {
    name: "退款记录.csv",
    size: "88 KB",
    age: "Nov 2",
    kind: "CSV",
    author: {
      kind: "agent",
      name: "Accounts-Payable-Reconciler-West",
      tone: "tint-3",
    },
    preview: sheet(["订单", "负责人", "金额", "日期", "状态"], "1,284"),
  },
  {
    ...supportingFiles[1],
    name: "refunds-for-partner-orders-shipped-outside-the-eu-before-the-holiday-cutoff-log.txt",
    size: "1.2 GB",
    age: "Nov 2",
    author: { kind: "person", name: "Aleksandra Wiśniewska-Kowalczyk" },
  },
  ...supportingFiles.slice(0, 4),
];

export const worstTask = `T-41 ${longEntry}`;
