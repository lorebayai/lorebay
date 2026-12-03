import { person, world } from "../../story-data/world";
import type {
  CantOpenCheckRef,
  CantOpenLink,
  CantOpenPerson,
  CantOpenProps,
} from "./cant-open";

function member(id: string): CantOpenPerson {
  const match = person(id);
  if (!match) throw new Error("The access example requires a named member.");
  return { name: match.name, initials: match.initial };
}

function check(goalKey: string, checkKey: string): CantOpenCheckRef {
  const goal = world.goals.find(({ key }) => key === goalKey);
  const match = goal?.checks.find(({ key }) => key === checkKey);
  if (!goal || !match)
    throw new Error("The access example requires a sample goal check.");
  return {
    goalId: `${goal.space}-${goal.key}`,
    checkId: match.key,
    key: match.key,
  };
}

const opsLinks = [
  {
    id: "crew-launch-preview-folder",
    spaceId: "crew",
    name: "Crew launch preview folder",
    source: "Google Drive",
    access: "reported",
    reporter: member("miles"),
    contact: member("elena"),
    date: "2026-11-18",
    backingCheck: check("G-1", "C-1"),
  },
  {
    id: "support-rota",
    spaceId: "research",
    name: "Support rota sheet",
    source: "Google Sheets",
    access: "reported",
    reporter: member("priya"),
    contact: member("miles"),
    date: "2026-11-16",
  },
  {
    id: "hiring-scorecard",
    spaceId: "research",
    name: "Customer interview notes",
    source: "Notion",
    access: "unknown",
    date: "2026-11-12",
    backingCheck: check("G-3", "C-2"),
  },
  {
    id: "refund-approvals",
    spaceId: "research",
    name: "Refund approvals log",
    source: "Google Sheets",
    access: "reported",
    reporter: member("miles"),
    contact: member("dana"),
    date: "2026-11-10",
  },
  {
    id: "carrier-claims",
    spaceId: "research",
    name: "Carrier claims portal",
    source: "Web",
    access: "unknown",
    date: "2026-11-09",
  },
  {
    id: "supplier-price-list",
    spaceId: "research",
    name: "Supplier price list",
    source: "Google Drive",
    access: "reported",
    reporter: member("priya"),
    contact: member("alex"),
    date: "2026-11-06",
  },
  {
    id: "interview-loop",
    spaceId: "research",
    name: "Interview loop board",
    source: "Notion",
    access: "reported",
    reporter: member("miles"),
    contact: member("elena"),
    date: "2026-11-04",
  },
  {
    id: "returns-survey",
    spaceId: "research",
    name: "Returns survey results",
    source: "Google Drive",
    access: "unknown",
    date: "2026-11-02",
  },
] satisfies readonly CantOpenLink[];

export const storyCantOpenInput = {
  links: opsLinks,
  seeAll: { href: "/files" },
} satisfies Pick<CantOpenProps, "links" | "seeAll">;

export const storyCantOpenInOps = {
  ...storyCantOpenInput,
  spaceId: "research",
  seeAll: { href: "/spaces/research/files" },
} satisfies Pick<CantOpenProps, "links" | "spaceId" | "seeAll">;

export const storyCantOpenWorstCase = [
  {
    id: "vendor-bank-statements",
    spaceId: "research",
    name: "Überweisung an Müller GmbH: Kontoauszüge Oktober bis Dezember 2026, alle Konten und Unterkonten",
    source: "Google Drive",
    access: "reported",
    reporter: { name: "Bartholomew Featherstonehaugh-Smythe", initials: "B" },
    contact: member("dana"),
    date: "2026-11-20",
    backingCheck: {
      goalId: "vendor-reconciliation",
      checkId: "reconcile-statements",
      key: "C-12",
    },
  },
  {
    id: "invoice-review",
    spaceId: "research",
    name: "請求書の確認",
    source: "Notion",
    access: "unknown",
    date: "2026-11-19",
  },
  {
    id: "x",
    spaceId: "research",
    name: "x",
    source: "Web",
    access: "reported",
    reporter: member("priya"),
    contact: member("elena"),
    date: "2026-11-18",
  },
  ...Array.from({ length: 117 }, (_, i) => ({
    id: `vendor-statement-${String(i + 1)}`,
    spaceId: "research",
    name: `Vendor statement ${String(i + 1)}`,
    source: "Google Drive",
    access: "reported" as const,
    reporter: member("miles"),
    contact: member("dana"),
    date: "2026-11-01",
  })),
] satisfies readonly CantOpenLink[];
