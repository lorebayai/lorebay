import type { Meta, StoryObj } from "@storybook/react-vite";
import { FileSpreadsheet, FileText, Image, Presentation } from "lucide-react";
import type { ComponentProps } from "react";
import { Icon } from "../../icon";
import { Avatar, AvatarFallback } from "../avatar";
import { Tile } from "../tile";
import { VisuallyHidden } from "../visually-hidden";
import { ScrollArea, ScrollAreaItem } from "./index";
import { phoneGlobals, RecentFilesShelf } from "./scroll-area-story-layout";
import styles from "./scroll-area-stories.module.css";

const meta = {
  title: "Primitives/ScrollArea",
  component: ScrollArea,
  tags: ["autodocs"],
} satisfies Meta<typeof ScrollArea>;
export default meta;
type Story = StoryObj<typeof meta>;

const files = [
  {
    name: "tidewater-invoice-oct.pdf",
    kind: "PDF",
    by: "Scout",
    age: "2 h",
    tone: "tint-2",
  },
  { name: "Q4-forecast.xlsx", kind: "Sheet", by: "Dana Brooks", age: "1 d" },
  {
    name: "crew-launch-preview.key",
    kind: "Keynote",
    by: "Miles Carter",
    age: "3 d",
  },
  {
    name: "pricing-sheet.csv",
    kind: "CSV",
    by: "Quill",
    age: "3 h",
    tone: "tint-1",
  },
  {
    name: "refund-policy.md",
    kind: "Markdown",
    by: "Harbor",
    age: "2 h",
    tone: "tint-3",
  },
  {
    name: "rowanfield-logo.png",
    kind: "Image",
    by: "Alex Novak",
    age: "Nov 2",
  },
] as const;

const icons = {
  PDF: FileText,
  Sheet: FileSpreadsheet,
  Keynote: Presentation,
  CSV: FileSpreadsheet,
  Markdown: FileText,
  Image,
};

function TileName({ name }: { name: string }) {
  const letters = Array.from(name);
  const split = letters.length > 18;
  return (
    <span dir="auto" className={styles.name} aria-hidden="true">
      <span className={styles.head}>
        {split ? letters.slice(0, -12).join("") : name}
      </span>
      {split && (
        <span className={styles.tail}>{letters.slice(-12).join("")}</span>
      )}
    </span>
  );
}

function Specimen({
  worst = false,
  ...props
}: Omit<ComponentProps<typeof RecentFilesShelf>, "children"> & {
  worst?: boolean;
}) {
  return (
    <RecentFilesShelf {...props}>
      {files.map((file) => {
        const name =
          worst && file.kind === "PDF"
            ? "q4-vendor-payments-reconciliation-final-final-v7-signed.pdf"
            : worst && file.kind === "Keynote"
              ? "crew-launch-kit-americas-emea-apac-2026.key"
              : file.name;
        const by =
          worst && file.by === "Dana Brooks"
            ? "Maximiliana Oyelaran-Featherstonehaugh"
            : file.by;
        return (
          <ScrollAreaItem render={<li />} key={file.name}>
            <button type="button" className={styles.tile} title={name}>
              <span aria-hidden="true" className={styles.thumb}>
                <Icon icon={icons[file.kind]} size="md" />
                <span className={styles.kind}>{file.kind}</span>
              </span>
              <TileName name={name} />
              <VisuallyHidden>
                {name} {file.kind}
              </VisuallyHidden>
              <span className={styles.meta}>
                {"tone" in file ? (
                  <Tile
                    className={styles.mark}
                    size="xs"
                    tone={file.tone}
                    letter={by.charAt(0)}
                    aria-hidden="true"
                  />
                ) : (
                  <Avatar className={styles.mark} size="sm" aria-hidden="true">
                    <AvatarFallback>{by.charAt(0)}</AvatarFallback>
                  </Avatar>
                )}
                <span className={styles.author}>{by}</span>
                <span aria-hidden="true">·</span>
                <bdi>{file.age}</bdi>
              </span>
            </button>
          </ScrollAreaItem>
        );
      })}
    </RecentFilesShelf>
  );
}

export const Peek: Story = { render: () => <Specimen /> };
export const OnPhone: Story = {
  globals: phoneGlobals,
  render: () => <Specimen phone />,
};
export const ShowAll: Story = { render: () => <Specimen initiallyExpanded /> };
export const ArrowsStart: Story = {
  render: () => <Specimen variant="arrows" />,
};
export const ArrowsMiddle: Story = {
  render: () => <Specimen variant="arrows" position="middle" />,
};
export const ArrowsEnd: Story = {
  render: () => <Specimen variant="arrows" position="end" />,
};
export const WorstCase: Story = { render: () => <Specimen worst /> };
export const RightToLeft: Story = {
  globals: { direction: "rtl" },
  render: () => <Specimen variant="arrows" />,
};
