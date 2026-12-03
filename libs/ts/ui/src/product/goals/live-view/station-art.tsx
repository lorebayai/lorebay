import { Icon } from "../../../icon";
import {
  CalendarDays,
  CircleMinus,
  CircleX,
  FileText,
  Mail,
  Map,
  PanelTop,
  Printer,
  Signpost,
  Tag,
} from "lucide-react";
import type { Chapter, ResultFile } from "./records";
import css from "./road.module.css";

const glyphs = {
  page: PanelTop,
  document: FileText,
  email: Mail,
  cards: Printer,
  schedule: CalendarDays,
  price: Tag,
  decision: Signpost,
  failed: CircleX,
  deadEnd: CircleMinus,
  plan: Map,
};
export type StationSymbol = keyof typeof glyphs;
const shade = "var(--illustration-object-shade)";
const water = "var(--illustration-water)";
const pole = "var(--color-on-surface)";
const accent = "var(--illustration-prop)";

export function StationGlyph({
  kind,
  size = 16,
}: {
  kind: StationSymbol;
  size?: 16 | 20;
}) {
  return <Icon icon={glyphs[kind]} size={size === 16 ? "sm" : "md"} />;
}

export function fileSymbol(file: ResultFile): StationSymbol {
  return file.kind === "Email"
    ? "email"
    : file.kind === "Spreadsheet"
      ? "plan"
      : "document";
}

export function chapterSymbol(chapter: Chapter): StationSymbol {
  if (
    chapter.things.some(
      (thing) => thing.kind === "checked" && thing.state === "failed",
    )
  )
    return "failed";
  const file = chapter.things.find((thing) => thing.files?.length)?.files?.[0];
  if (file) return fileSymbol(file);
  if (chapter.things.some((thing) => thing.kind === "decided"))
    return "decision";
  return "plan";
}

type PierState = "ahead" | "achieved" | "dropped";

export function Pier({ state }: { state: PierState }) {
  return (
    <svg className={css.pier} viewBox="0 0 96 64" aria-hidden="true">
      <path
        d="M3 48c23-8 64-9 90 0-14 10-31 14-47 14S14 57 3 48Z"
        fill={water}
      />
      <path d="M23 40h5v14h-5zm44 0h5v14h-5z" fill={shade} />
      <path d="M15 37h59l9 6H15z" fill={shade} />
      <path d="M47 9h3v30h-3z" fill={pole} />
      {state !== "dropped" && (
        <path
          data-story-flag=""
          d={state === "achieved" ? "M50 9h14l-3 4 3 4H50z" : "M50 19h10v6H50z"}
          fill={state === "achieved" ? "var(--color-success)" : accent}
        />
      )}
    </svg>
  );
}
