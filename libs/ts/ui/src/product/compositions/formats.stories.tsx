import type { Meta, StoryObj } from "@storybook/react-vite";
import { formats, type Formats } from "../../format";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "../../primitives/table";
import { person, world } from "../story-data/world";

const meta = {
  title: "Product/Compositions/Formats",
  parameters: { layout: "padded" },
} satisfies Meta;

export default meta;
type Story = StoryObj<typeof meta>;

const locales = ["en", "zh-CN"] as const;
const zones = [
  ["New York", "America/New_York"],
  ["Kathmandu", "Asia/Kathmandu"],
] as const;
const at = "2026-11-20T00:05:00Z";
const earlier = "2025-12-03T16:05:00Z";
const now = "2026-11-21T10:24:00Z";
const names = ["elena", "dana", "priya"].map((id) => person(id)?.name ?? id);
const mixed = [world.worstCase.nonLatin.name, ...names];

type Row = [string, (format: Formats) => string | number];

const zoned: Row[] = [
  ["timeZone", (f) => f.timeZone],
  ["date", (f) => f.date(at, now)],
  ["date, another year", (f) => f.date(earlier, now)],
  ["monthDay", (f) => f.monthDay(at)],
  ["time", (f) => f.time(at)],
  ["clockTime", (f) => f.clockTime("19:37")],
  [
    "dateTime, weekday",
    (f) =>
      f.dateTime(at, {
        weekday: "short",
        month: "short",
        day: "numeric",
        year: "numeric",
      }),
  ],
  [
    "dateTime, month",
    (f) => f.dateTime(at, { month: "long", year: "numeric" }),
  ],
  ["isoDay", (f) => f.isoDay(at)],
];

const unzoned: Row[] = [
  ["locale", (f) => f.locale],
  ["firstWeekday", (f) => f.firstWeekday],
  ["age", (f) => [5, 180, 2880].map((m) => f.age(m)).join(" · ")],
  ["age, words", (f) => [180, 1440].map((m) => f.age(m, "words")).join(" · ")],
  ["ago", (f) => [0, 5, 180].map((m) => f.ago(m)).join(" · ")],
  ["number", (f) => f.number(1234567.891)],
  ["percent", (f) => f.percent(0.42)],
  ["money", (f) => f.money(1234.5, { minimumFractionDigits: 2 })],
  ["size", (f) => f.size(4_404_019)],
  ["list, and", (f) => f.list(names, "and")],
  ["list, or", (f) => f.list(names, "or")],
  ["list, comma", (f) => f.list(names, "comma")],
  ["compare", (f) => f.list(mixed.toSorted(f.compare), "comma")],
];

const rows = [
  ...zones.flatMap(([city, zone]) =>
    zoned.map(([name, print]) => ({ name: `${name}, ${city}`, print, zone })),
  ),
  ...unzoned.map(([name, print]) => ({ name, print, zone: "UTC" })),
];

export const EveryMember: Story = {
  render: () => (
    <Table aria-label="Formats">
      <TableHeader>
        <TableRow>
          <TableHead>Member</TableHead>
          {locales.map((locale) => (
            <TableHead key={locale}>{locale}</TableHead>
          ))}
        </TableRow>
      </TableHeader>
      <TableBody>
        {rows.map(({ name, print, zone }) => (
          <TableRow key={name}>
            <TableCell>{name}</TableCell>
            {locales.map((locale) => (
              <TableCell key={locale} lang={locale}>
                <bdi>{print(formats(locale, zone))}</bdi>
              </TableCell>
            ))}
          </TableRow>
        ))}
      </TableBody>
    </Table>
  ),
};
