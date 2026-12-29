import { world } from "@lorebay/ui/story-data";
import { requiredFixture } from "./required-fixture";
import type {
  KnowledgeFlagCode,
  KnowledgeHealth,
  KnowledgeHealthCounts,
  KnowledgeHealthItem,
} from "../api/knowledge";
import type { HealthWaits } from "../views/spaces/knowledge/health/health-model";

const sampleAgent = requiredFixture(world.agents[0], "A sample agent");
const sampleLead = requiredFixture(world.people[0], "A sample person");

export function sampleHealthItems(variant: string): KnowledgeHealthItem[] {
  if (variant === "health-empty" || variant === "health-waits-only") {
    return [];
  }
  const viewer = variant === "health-viewer";
  const now = "2026-12-20T09:00:00.000Z";
  const base: KnowledgeHealthItem[] = [
    {
      id: "01950000-0000-7000-8000-000000000101",
      key: "K-12",
      path: "launch/press-contacts",
      name: "Press contacts",
      short_link: "5zg8tf7n",
      rule: false,
      version: 4,
      changed_at: now,
      review_date: "2026-12-01",
      marked_up_to_date: null,
      can_mark: !viewer,
      agent_reads: { reads: 84, tasks: 12, days: 14 },
      flags: [
        { flag: "change_waiting", count: 1, label: "1 change waiting" },
        { flag: "broken_link", count: 2, label: "2 broken links" },
        {
          flag: "review_date_passed",
          label: "Review date passed · Dec 1",
        },
      ],
    },
    {
      id: "01950000-0000-7000-8000-000000000102",
      key: "K-18",
      path: "support/phone-support-hours",
      name: "Phone support hours",
      short_link: "3fk6rw9c",
      rule: false,
      version: 3,
      changed_at: now,
      review_date: "2026-12-10",
      marked_up_to_date: {
        by: { id: sampleLead.id, name: sampleLead.name },
        at: "2026-11-01T10:00:00.000Z",
      },
      can_mark: !viewer,
      agent_reads: { reads: 52, tasks: 9, days: 14 },
      flags: [
        {
          flag: "review_date_passed",
          label: "Review date passed · Dec 10",
        },
        ...(!viewer
          ? [
              {
                flag: "changed_since_marked_up_to_date",
                label: "Changed since marked up to date",
              },
            ]
          : []),
      ],
    },
    {
      id: "01950000-0000-7000-8000-000000000103",
      key: "K-24",
      path: "support/invoice-fields",
      name: "Invoice fields",
      short_link: "6qt4vm8d",
      rule: true,
      version: 6,
      changed_at: now,
      review_date: "2026-12-05",
      marked_up_to_date: null,
      can_mark: false,
      agent_reads: { reads: 41, tasks: 6, days: 14 },
      flags: [
        { flag: "broken_link", count: 1, label: "1 broken link" },
        {
          flag: "review_date_passed",
          label: "Review date passed · Dec 5",
        },
      ],
    },
  ];
  if (!viewer) {
    base.push(
      {
        id: "01950000-0000-7000-8000-000000000104",
        key: "K-31",
        path: "launch/crew-plan-limits",
        name: "Crew plan limits",
        short_link: "7dg4ct6r",
        rule: false,
        version: 2,
        changed_at: now,
        review_date: null,
        marked_up_to_date: {
          by: { id: sampleLead.id, name: sampleLead.name },
          at: "2026-11-28T10:00:00.000Z",
          relayed_by: { id: sampleAgent.id, name: sampleAgent.name },
        },
        can_mark: true,
        agent_reads: { reads: 27, tasks: 4, days: 14 },
        flags: [
          {
            flag: "changed_since_marked_up_to_date",
            label: "Changed since marked up to date",
          },
          { flag: "orphaned", label: "Orphaned" },
        ],
      },
      {
        id: "01950000-0000-7000-8000-000000000105",
        key: "K-39",
        path: "support/legacy-escalation",
        name: "Legacy escalation tree",
        short_link: null,
        rule: false,
        version: 1,
        changed_at: now,
        review_date: null,
        marked_up_to_date: null,
        can_mark: true,
        agent_reads: { reads: 0, tasks: 0, days: 14 },
        flags: [
          { flag: "orphaned", label: "Orphaned" },
          { flag: "unused", label: "Unused" },
        ],
      },
    );
  }
  return base;
}

export function buildSampleHealth(
  variant: string,
  allItems: KnowledgeHealthItem[],
  flag?: KnowledgeFlagCode,
  folder?: string,
): { health: KnowledgeHealth; waits: HealthWaits } {
  const viewer = variant === "health-viewer";
  const empty = variant === "health-empty" || variant === "health-waits-only";
  const waitsOnly = variant === "health-waits-only";

  const countFlags = (
    items: readonly KnowledgeHealthItem[],
  ): KnowledgeHealthCounts => {
    const count = (code: KnowledgeFlagCode) =>
      items.filter((item) => item.flags.some((f) => f.flag === code)).length;
    return {
      change_waiting: count("change_waiting"),
      broken_link: count("broken_link"),
      review_date_passed: count("review_date_passed"),
      ...(!viewer
        ? {
            changed_since_marked_up_to_date: count(
              "changed_since_marked_up_to_date",
            ),
            orphaned: count("orphaned"),
            unused: count("unused"),
          }
        : {}),
    };
  };

  const folderPaths = [
    ...new Set(allItems.map((item) => item.path.split("/")[0] ?? "")),
  ].filter(Boolean);
  const folders = empty
    ? []
    : folderPaths.map((seg) => {
        const subset = allItems.filter((item) =>
          item.path.toLowerCase().startsWith(`${seg.toLowerCase()}/`),
        );
        return {
          path: seg,
          name: seg.charAt(0).toUpperCase() + seg.slice(1),
          entries: subset.length,
          counts: countFlags(subset),
        };
      });

  const filtered = allItems.filter((item) => {
    if (flag && !item.flags.some((f) => f.flag === flag)) return false;
    if (
      folder &&
      !item.path.toLowerCase().startsWith(`${folder.toLowerCase()}/`)
    )
      return false;
    return true;
  });

  const waits: HealthWaits =
    empty && !waitsOnly
      ? {
          total: 0,
          oldestMinutes: 0,
          counts: { today: 0, oneToThreeDays: 0, fourToSevenDays: 0, older: 0 },
        }
      : {
          total: 3,
          oldestMinutes: 5 * 24 * 60 + 120,
          counts: { today: 1, oneToThreeDays: 1, fourToSevenDays: 1, older: 0 },
        };

  return {
    health: {
      namespace_id: world.org.slug,
      space_id: "crew",
      entries: empty ? 0 : allItems.length + 7,
      flagged: allItems.filter((item) => item.flags.length > 0).length,
      counts: countFlags(allItems),
      folders,
      waits: {
        total: waits.total,
        oldest_at: waits.total > 0 ? "2026-12-15T07:00:00.000Z" : null,
        buckets:
          waits.total > 0
            ? [
                { label: "today", count: 1 },
                { label: "1\u20133 d", count: 1 },
                { label: "4\u20137 d", count: 1 },
              ]
            : [],
        line:
          waits.total > 0
            ? "oldest 5 d · today 1 · 1\u20133 d 1 · 4\u20137 d 1"
            : null,
      },
      items: filtered,
      next_cursor: null,
    },
    waits,
  };
}
