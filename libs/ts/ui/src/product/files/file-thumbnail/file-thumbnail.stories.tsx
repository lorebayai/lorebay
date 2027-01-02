"use client";

import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  AudioLines,
  FileArchive,
  FileCode,
  FileText,
  Files,
  Film,
  GitPullRequest,
  Image,
  Presentation,
  Sheet,
  Video,
} from "lucide-react";
import { useState } from "react";
import { Icon } from "../../../icon";
import {
  SegmentedControl,
  SegmentedControlItem,
} from "../../../primitives/segmented-control";
import {
  createToaster,
  Toast,
  ToastClose,
  ToastRegion,
  ToastTitle,
} from "../../../primitives/toast";
import { cx } from "../../../styles/cx";
import {
  enlargedFrame,
  phoneViewport,
} from "../../shared/shared-parts.story-harness";
import {
  fileThumbnailInvalidUri,
  fileThumbnailPreviewExamples,
  fileThumbnailStillUri,
} from "../../story-data/file-thumbnail-examples";
import { PhoneStoryShell } from "../../story-data/phone-story-shell";
import { rightToLeft } from "../../story-data/right-to-left";
import { world } from "../../story-data/world";
import { FileThumbnail, type FileThumbnailPreview } from "./file-thumbnail";
import styles from "./file-thumbnail.stories.module.css";

const meta = {
  title: "Product/Files/FileThumbnail",
  component: FileThumbnail,
  parameters: { layout: "padded" },
} satisfies Meta;
export default meta;
type Story = StoryObj;

type Specimen = {
  name: string;
  title: string;
  caption: string;
  preview: FileThumbnailPreview;
  draft?: boolean;
  worst: { name: string; preview: FileThumbnailPreview };
};

const longEntry =
  "Refunds for partner orders shipped outside the EU before the holiday cutoff";
const longOrganization = "Northwind Industries Holdings International";
const fileSize = (name: string) =>
  world.files.find((file) => file.name === name)?.size ?? "";

const gallery: readonly Specimen[] = [
  {
    name: "tidewater-invoice-oct.pdf",
    title: "PDF",
    caption: "its first page",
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
    worst: {
      name: "2026-11-20 Tidewater Print invoice October (final, signed, v3).pdf",
      preview: {
        kind: "pdf",
        draw: "invoice",
        org: "Tidewater Print and Packaging International",
        to: `Bill to ${longOrganization} · Oct 31`,
        items: [
          ["Brochures, tri-fold, recycled stock × 12,000", "$4,280"],
          ["Posters, A2, matte, outdoor-rated × 500", "$3,640"],
          ["Express delivery to six warehouses", "$2,079.99"],
        ],
        total: "$9,999.99",
      },
    },
  },
  {
    name: "pricing-sheet.csv",
    title: "CSV",
    caption: "a grid and its count",
    preview: {
      kind: "sheet",
      rows: 1240,
      cols: 9,
      cells: [
        ["Plan", "Region", "Monthly", "Yearly", "Student"],
        ["Starter", "US", "$12", "$120", "20%"],
        ["Growth", "US", "$24", "$240", "20%"],
        ["Team", "US", "$40", "$400", "15%"],
      ],
    },
    worst: {
      name: "pricing-every-plan-every-region-2019-2026 (export, do not edit).csv",
      preview: {
        kind: "sheet",
        rows: 1284000,
        cols: 312,
        cells: [
          [
            "Plan, region and payment period",
            "Region",
            "Monthly",
            "Yearly",
            "Student",
          ],
          ["Starter, retired", "EU", "$9,999.99", "$99,999.90", "100%"],
          ["Growth", "Northwind EU", "$0", "$0", "0%"],
          ["Team", "US", "$40", "$400", "15%"],
        ],
      },
    },
  },
  {
    name: "refund-policy.md",
    title: "Markdown",
    caption: "its first lines",
    preview: {
      kind: "md",
      head: "Refund policy",
      lines: [
        "When we refund in full, in part, or not at all.",
        "We refund an order in full when it arrives damaged,",
        "arrives more than five days late, or never arrives.",
      ],
    },
    worst: {
      name: "refunds-for-partner-orders-shipped-outside-the-eu-before-the-holiday-cutoff.md",
      preview: {
        kind: "md",
        head: longEntry,
        lines: [
          "Partner orders shipped outside the EU before the cutoff follow the partner terms.",
          "Refunds_for_partner_orders_outside_the_EU_before_the_holiday_cutoff",
        ],
      },
    },
  },
  {
    name: "rowanfield-logo.png",
    title: "Image",
    caption: "scaled down",
    preview: { kind: "image", initial: "R" },
    worst: {
      name: "northwind-industries-holdings-international-logo-final-2400x2400.png",
      preview: { kind: "image", initial: "N" },
    },
  },
  {
    name: "refunds-by-week.svg",
    title: "SVG",
    caption: "drawn by Lorebay",
    preview: {
      kind: "svg",
      title: "Refunds by week",
      bars: [38, 52, 44, 61, 72, 56, 47, 66],
    },
    worst: {
      name: "refunds-by-week-partner-orders-outside-eu.svg",
      preview: {
        kind: "svg",
        title: "Refunds by week for partner orders shipped outside the EU",
        bars: [0, 2, 100, 4, 0, 1, 3, 96],
      },
    },
  },
  {
    name: "refund-rules.json",
    title: "Code",
    caption: "first lines, monospaced",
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
    worst: {
      name: "refund-rules.json",
      preview: {
        kind: "code",
        lines: [
          "{",
          [
            "  ",
            '"partner_refunds_outside_the_eu_before_the_holiday_cutoff"',
            ": true,",
          ],
          ["  ", '"cap"', ": 9999.99"],
          "}",
        ],
      },
    },
  },
  {
    name: "PR #88",
    title: "Link",
    caption: "source glyph, title and host",
    preview: {
      kind: "link",
      icon: GitPullRequest,
      title: "PR #88",
      host: "github.com",
    },
    worst: {
      name: `${longEntry} (draft)`,
      preview: {
        kind: "link",
        icon: FileText,
        title: `${longEntry} (draft)`,
        host: "northwind-industries-holdings-international.sharepoint.com",
      },
    },
  },
  {
    name: "checkout-walkthrough.mp4",
    title: "Video",
    caption: "a poster and its length",
    preview: { kind: "video", duration: "2:14" },
    worst: {
      name: "2026-11-20-checkout-walkthrough-partner-orders-outside-eu-final-v3.mp4",
      preview: { kind: "video", duration: "1:12:08" },
    },
  },
  {
    name: "Q4-forecast.xlsx",
    title: "Preparing",
    caption: "never a blank tile",
    preview: { kind: "preparing", icon: Sheet },
    worst: {
      name: "Q4-forecast-all-regions-all-plans (Dana's copy).xlsx",
      preview: { kind: "preparing", icon: Sheet },
    },
  },
  {
    name: "crew-launch-preview.key",
    title: "No preview",
    caption: "kind, size, reason, Download",
    preview: {
      kind: "none",
      icon: Presentation,
      extension: ".key",
      label: "Keynote",
      size: fileSize("crew-launch-preview.key"),
      reason: "Lorebay can't preview Keynote files",
    },
    worst: {
      name: "partner-kit-final-final-REVIEWED-2026-11-20.numbers",
      preview: {
        kind: "none",
        icon: Sheet,
        extension: ".numbers",
        label: "Numbers",
        size: "1.9 GB",
        reason:
          "Lorebay can't preview Numbers files, and previews stop at 40 MB",
      },
    },
  },
  {
    name: "week-2-checklist.md",
    title: "Draft",
    caption: "a dashed frame",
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
    worst: {
      name: "week-2-checklist-for-partner-orders-outside-the-eu.md",
      preview: {
        kind: "md",
        head: longEntry,
        lines: ["- Book the first partner calls for every region"],
      },
    },
  },
];

const kindCards = [
  ["tidewater-invoice-oct.pdf", "PDF", FileText],
  ["pricing-sheet.csv", "CSV", Sheet],
  ["refund-policy.md", "Markdown", FileText],
  ["rowanfield-logo.png", "Image", Image],
  ["refunds-by-week.svg", "SVG", Image, "12 KB"],
  ["refund-rules.json", "JSON", FileCode, "1 KB"],
  ["checkout-walkthrough.mp4", "Video", Video, "38 MB"],
  ["crew-launch-preview.key", "Keynote", Presentation],
  ["brand-kit.zip", "Archive", FileArchive, "14 MB"],
] as const;

function Filename({ name, className }: { name: string; className?: string }) {
  const match = /^(.*?)(\.[a-z\d]{1,8}| \(draft\))$/i.exec(name);
  return (
    <span className={cx(styles.filename, className)} title={name}>
      <span>{match?.[1] ?? name}</span>
      {match?.[2]}
    </span>
  );
}

function Gallery({
  initialState = "demo",
  initialWidth = "240",
}: {
  initialState?: string;
  initialWidth?: string;
}) {
  const [state, setState] = useState(initialState);
  const [width, setWidth] = useState(initialWidth);
  const [toaster] = useState(() => createToaster());
  return (
    <div className={styles.stage}>
      <div className={styles.controls}>
        <div className={styles.control}>
          <span>State</span>
          <SegmentedControl
            aria-label="State"
            className={styles.segments}
            value={state}
            onValueChange={(value) => {
              if (value !== null) setState(value);
            }}
          >
            <SegmentedControlItem className={styles.segment} value="demo">
              Demo
            </SegmentedControlItem>
            <SegmentedControlItem className={styles.segment} value="worst">
              Worst case
            </SegmentedControlItem>
          </SegmentedControl>
        </div>
        <div className={styles.control}>
          <span>Width</span>
          <SegmentedControl
            aria-label="Width"
            className={styles.segments}
            value={width}
            onValueChange={(value) => {
              if (value !== null) setWidth(value);
            }}
          >
            <SegmentedControlItem className={styles.segment} value="32">
              32 px
            </SegmentedControlItem>
            <SegmentedControlItem className={styles.segment} value="120">
              120 px
            </SegmentedControlItem>
            <SegmentedControlItem className={styles.segment} value="240">
              240 px
            </SegmentedControlItem>
          </SegmentedControl>
        </div>
      </div>
      <div className={styles.gallery} data-width={width}>
        {gallery.map(({ worst, draft, ...specimen }) => {
          const { name, preview } = state === "worst" ? worst : specimen;
          return (
            <figure className={styles.item} key={specimen.name}>
              <FileThumbnail
                preview={preview}
                draft={draft}
                size={width === "32" ? "xs" : undefined}
                aria-label={`${specimen.title} thumbnail of ${name}`}
                onDownload={
                  preview.kind === "none"
                    ? () => toaster(`Downloading ${name}, ${preview.size}`)
                    : undefined
                }
              />
              <figcaption className={styles.caption}>
                <span>
                  <strong>{specimen.title}</strong>
                  <span className={styles.how}> · {specimen.caption}</span>
                </span>
                <Filename name={name} />
              </figcaption>
            </figure>
          );
        })}
      </div>
      <ToastRegion toaster={toaster}>
        {() => (
          <Toast>
            <ToastTitle />
            <ToastClose />
          </Toast>
        )}
      </ToastRegion>
    </div>
  );
}

const previewStates: readonly Specimen[] = [
  {
    name: fileThumbnailPreviewExamples.still.name,
    title: fileThumbnailPreviewExamples.still.title,
    caption: fileThumbnailPreviewExamples.still.caption,
    preview: {
      kind: "still",
      src: fileThumbnailStillUri,
      fallback: {
        icon: FileText,
        extension: fileThumbnailPreviewExamples.still.extension,
        size: fileThumbnailPreviewExamples.still.size,
      },
    },
    worst: {
      name: fileThumbnailPreviewExamples.still.worst.name,
      preview: {
        kind: "still",
        src: fileThumbnailStillUri,
        fallback: {
          icon: FileText,
          extension: fileThumbnailPreviewExamples.still.extension,
          size: fileThumbnailPreviewExamples.still.worst.size,
        },
      },
    },
  },
  {
    name: fileThumbnailPreviewExamples.stillFallback.name,
    title: fileThumbnailPreviewExamples.stillFallback.title,
    caption: fileThumbnailPreviewExamples.stillFallback.caption,
    preview: {
      kind: "still",
      src: fileThumbnailInvalidUri,
      fallback: {
        icon: Image,
        extension: fileThumbnailPreviewExamples.stillFallback.extension,
        size: fileThumbnailPreviewExamples.stillFallback.size,
      },
      onRenew: () => Promise.resolve("refused"),
    },
    worst: {
      name: fileThumbnailPreviewExamples.stillFallback.worst.name,
      preview: {
        kind: "still",
        src: fileThumbnailInvalidUri,
        fallback: {
          icon: Image,
          extension: fileThumbnailPreviewExamples.stillFallback.extension,
          size: fileThumbnailPreviewExamples.stillFallback.worst.size,
        },
        onRenew: () => Promise.resolve("refused"),
      },
    },
  },
  {
    name: fileThumbnailPreviewExamples.videoPoster.name,
    title: fileThumbnailPreviewExamples.videoPoster.title,
    caption: fileThumbnailPreviewExamples.videoPoster.caption,
    preview: {
      kind: "still",
      src: fileThumbnailStillUri,
      video: true,
      duration: fileThumbnailPreviewExamples.videoPoster.duration,
      fallback: {
        icon: Film,
        extension: fileThumbnailPreviewExamples.videoPoster.extension,
        size: fileThumbnailPreviewExamples.videoPoster.size,
      },
    },
    worst: {
      name: fileThumbnailPreviewExamples.videoPoster.worst.name,
      preview: {
        kind: "still",
        src: fileThumbnailStillUri,
        video: true,
        duration: fileThumbnailPreviewExamples.videoPoster.worst.duration,
        fallback: {
          icon: Film,
          extension: fileThumbnailPreviewExamples.videoPoster.extension,
          size: fileThumbnailPreviewExamples.videoPoster.worst.size,
        },
      },
    },
  },
  {
    name: fileThumbnailPreviewExamples.sheetCounts.name,
    title: fileThumbnailPreviewExamples.sheetCounts.title,
    caption: fileThumbnailPreviewExamples.sheetCounts.caption,
    preview: {
      kind: "sheet",
      rows: fileThumbnailPreviewExamples.sheetCounts.rows,
      cols: fileThumbnailPreviewExamples.sheetCounts.cols,
    },
    worst: {
      name: fileThumbnailPreviewExamples.sheetCounts.worst.name,
      preview: {
        kind: "sheet",
        rows: fileThumbnailPreviewExamples.sheetCounts.worst.rows,
        cols: fileThumbnailPreviewExamples.sheetCounts.worst.cols,
      },
    },
  },
  {
    name: fileThumbnailPreviewExamples.audio.name,
    title: fileThumbnailPreviewExamples.audio.title,
    caption: fileThumbnailPreviewExamples.audio.caption,
    preview: {
      kind: "audio",
      icon: AudioLines,
      duration: fileThumbnailPreviewExamples.audio.duration,
    },
    worst: {
      name: fileThumbnailPreviewExamples.audio.worst.name,
      preview: {
        kind: "audio",
        icon: AudioLines,
        duration: fileThumbnailPreviewExamples.audio.worst.duration,
      },
    },
  },
  {
    name: fileThumbnailPreviewExamples.archive.name,
    title: fileThumbnailPreviewExamples.archive.title,
    caption: fileThumbnailPreviewExamples.archive.caption,
    preview: {
      kind: "archive",
      icon: FileArchive,
      entries: fileThumbnailPreviewExamples.archive.entries,
    },
    worst: {
      name: fileThumbnailPreviewExamples.archive.worst.name,
      preview: {
        kind: "archive",
        icon: FileArchive,
        entries: fileThumbnailPreviewExamples.archive.worst.entries,
      },
    },
  },
  {
    name: fileThumbnailPreviewExamples.preparing.name,
    title: fileThumbnailPreviewExamples.preparing.title,
    caption: fileThumbnailPreviewExamples.preparing.caption,
    preview: { kind: "preparing", icon: Sheet },
    worst: {
      name: fileThumbnailPreviewExamples.preparing.worst.name,
      preview: { kind: "preparing", icon: Sheet },
    },
  },
];

export const PreviewStates: Story = {
  tags: ["rtl"],
  render: () => (
    <div className={styles.stage}>
      <div className={styles.gallery} data-width="240">
        {previewStates.map((specimen) => (
          <figure className={styles.item} key={specimen.title}>
            <FileThumbnail
              preview={specimen.preview}
              aria-label={`${specimen.title} thumbnail of ${specimen.name}`}
            />
            <figcaption className={styles.caption}>
              <span>
                <strong>{specimen.title}</strong>
                <span className={styles.how}> · {specimen.caption}</span>
              </span>
              <Filename name={specimen.name} />
            </figcaption>
          </figure>
        ))}
      </div>
    </div>
  ),
};

export const PreviewStatesCompact: Story = {
  render: () => (
    <div className={styles.stage}>
      <div className={styles.gallery} data-width="32">
        {previewStates.map((specimen) => (
          <figure className={styles.item} key={specimen.title}>
            <FileThumbnail
              preview={specimen.preview}
              size="xs"
              aria-label={`${specimen.title} thumbnail of ${specimen.name}`}
            />
            <figcaption className={styles.caption}>
              <strong>{specimen.title}</strong>
            </figcaption>
          </figure>
        ))}
      </div>
    </div>
  ),
};

const widePreviewStates: readonly {
  title: string;
  name: string;
  preview: FileThumbnailPreview;
}[] = [
  ...previewStates.map(({ title, name, preview }) => ({
    title,
    name,
    preview,
  })),
  {
    title: fileThumbnailPreviewExamples.linkCover.title,
    name: fileThumbnailPreviewExamples.linkCover.name,
    preview: {
      kind: "cover",
      file: {
        kind: "link",
        monogram: fileThumbnailPreviewExamples.linkCover.monogram,
      },
    },
  },
];

const wideSlots = [
  { id: "hit", label: "Search hit (80×48)" },
  { id: "home-phone", label: "Home phone cover (220×68)" },
  { id: "home-desktop", label: "Home desktop cover (220×80)" },
  { id: "overview", label: "Overview preview well (240×94)" },
  { id: "grid", label: "Files desktop grid (222×133)" },
] as const;

export const PreviewStatesWide: Story = {
  tags: ["rtl"],
  render: () => (
    <div className={cx(styles.stage, styles.wideMatrix)}>
      {wideSlots.map((slot) => (
        <section className={styles.wideGroup} key={slot.id}>
          <h3 className={styles.wideHeading}>{slot.label}</h3>
          <div className={styles.wideRow}>
            {widePreviewStates.map((specimen) => (
              <span
                className={styles.wideSlot}
                data-size={slot.id}
                key={specimen.title}
                title={specimen.title}
              >
                <FileThumbnail
                  preview={specimen.preview}
                  fit="wide"
                  aria-label={`${specimen.title} thumbnail of ${specimen.name}`}
                />
              </span>
            ))}
          </div>
        </section>
      ))}
    </div>
  ),
};

export const RenderedMiniatures: Story = { render: () => <Gallery /> };
export const Compact: Story = { render: () => <Gallery initialWidth="120" /> };
export const RowSize: Story = { render: () => <Gallery initialWidth="32" /> };
export const WorstCase: Story = {
  render: () => <Gallery initialState="worst" />,
};

export const KindCards: Story = {
  render: () => (
    <div className={cx(styles.stage, styles.kindCards)}>
      {kindCards.map(([name, kind, icon, fixtureSize]) => {
        const size = fixtureSize ?? fileSize(name);
        return (
          <figure key={name} className={styles.item}>
            <FileThumbnail
              preview={{
                kind: "kind",
                icon,
                extension: name.slice(name.lastIndexOf(".")),
                size,
              }}
              aria-label={`${kind}, ${size}`}
            />
            <figcaption className={styles.caption}>
              <Filename name={name} />
            </figcaption>
          </figure>
        );
      })}
    </div>
  ),
};

const phoneFiles = [
  {
    name: "refund-terms.pdf",
    preview: {
      kind: "pdf",
      draw: "doc",
      title: "Refund terms",
      sub: "Rowanfield · from Nov 1",
    },
  },
  ...[
    "refund-policy.md",
    "checkout-walkthrough.mp4",
    "refunds-by-week.svg",
    "refund-rules.json",
    "PR #88",
  ].flatMap((name) => gallery.filter((specimen) => specimen.name === name)),
] satisfies readonly { name: string; preview: FileThumbnailPreview }[];

export const OnPhone: Story = {
  tags: ["rtl"],
  globals: { viewport: { value: "phone", isRotated: false } },
  parameters: { layout: "fullscreen" },
  render: () => (
    <div className={styles.phone}>
      <PhoneStoryShell space="research" section="Files" tab="Spaces">
        <div className={styles.phoneContent}>
          <h2>
            <Icon icon={Files} /> Latest results
          </h2>
          <div className={styles.phoneGrid}>
            {phoneFiles.map(({ name, preview }) => (
              <div key={name}>
                <FileThumbnail preview={preview} />
                <Filename className={styles.phoneName} name={name} />
              </div>
            ))}
          </div>
        </div>
      </PhoneStoryShell>
    </div>
  ),
};

export const RefundReceipt: Story = {
  render: () => (
    <div className={styles.receipt}>
      <FileThumbnail
        preview={{ kind: "pdf", draw: "receipt", no: 4801, amount: "$85" }}
        aria-label="Refund receipt thumbnail for order #4801"
      />
    </div>
  ),
};

export const CompactCover: Story = {
  render: () => (
    <main className={styles.compactCover}>
      <FileThumbnail
        preview={{ kind: "cover", file: { kind: "document" } }}
        size="xs"
      />
      <span>Crew FAQ</span>
    </main>
  ),
};

export const CompactCoverEnlarged: Story = {
  ...CompactCover,
  globals: phoneViewport,
  decorators: [enlargedFrame],
  render: () => (
    <main className={styles.compactCover}>
      <FileThumbnail
        preview={{ kind: "cover", file: { kind: "document" } }}
        size="xs"
      />
      <span>{world.worstCase.longNonLatinName} · Crew FAQ</span>
    </main>
  ),
};

export const CoversWithExcerpts: Story = {
  tags: ["rtl"],
  render: () => (
    <main className={styles.coverRow}>
      <FileThumbnail
        preview={{
          kind: "cover",
          file: {
            kind: "document",
            excerpt: ["Crew 25 users", "Fleet 26+ users"],
          },
        }}
        aria-label="Crew FAQ cover"
      />
      <FileThumbnail
        preview={{
          kind: "cover",
          file: { kind: "pdf", excerpt: ["Support handover", "EU checklist"] },
        }}
        aria-label="Support handover cover"
      />
      <FileThumbnail
        preview={{
          kind: "cover",
          file: { kind: "email", excerpt: ["Rowanfield", "One board"] },
        }}
        aria-label="Launch email cover"
      />
      <FileThumbnail
        preview={{
          kind: "cover",
          file: {
            kind: "document",
            excerpt: ["Vendor payments reconciliation and handover checklist"],
          },
        }}
        aria-label="Vendor payments cover"
      />
      <FileThumbnail
        preview={{
          kind: "cover",
          file: { kind: "document", excerpt: [rightToLeft.titles.long] },
        }}
        aria-label="Refund policy review cover"
      />
    </main>
  ),
};

export const CoverExcerptEnlarged: Story = {
  tags: ["rtl"],
  globals: phoneViewport,
  decorators: [enlargedFrame],
  render: () => (
    <main className={styles.coverRow}>
      <FileThumbnail
        preview={{
          kind: "cover",
          file: {
            kind: "document",
            excerpt: [world.worstCase.longNonLatinName],
          },
        }}
        aria-label="Launch brief cover"
      />
    </main>
  ),
};

export const DraftAndUnavailableCovers: Story = {
  render: () => (
    <main className={styles.coverRow}>
      <FileThumbnail
        preview={{
          kind: "cover",
          file: { kind: "document", draft: true },
        }}
        aria-label="Draft document cover"
      />
      <FileThumbnail
        preview={{
          kind: "cover",
          file: { kind: "document", preview: "none" },
        }}
        aria-label="Unavailable document cover"
      />
      <FileThumbnail
        preview={{
          kind: "cover",
          file: { kind: "pdf", preview: "scanning" },
        }}
        aria-label="Scanning PDF cover"
      />
    </main>
  ),
};
