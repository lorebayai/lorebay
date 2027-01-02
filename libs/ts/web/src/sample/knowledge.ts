import { relaySponsor, sampleProposalDecision } from "./proposal-decisions";
import { sampleBases } from "./ways-in";
import { routePath } from "../routes";
import { basedRouteHref } from "../shell/route-navigation";
import { agent, person, world } from "@lorebay/ui/story-data";
import {
  markdownLinks,
  resolveMarkdownEntryLink,
} from "@lorebay/ui/markdown-view";
import {
  entryAddress,
  entriesIn,
  levelsAt,
  knowledgeHref,
  knowledgeLinks,
  syntheticRulesFolderId,
  type Entry,
  type Folder,
  type Location,
} from "../views/spaces/knowledge/library/model";
import {
  changeRevision,
  decisionFor,
  type Decision,
  type Decisions,
  type ReviewChange,
  type ReviewProposal,
} from "../views/spaces/knowledge/review/review-model";
import type { CommentScenario } from "./comments";
import { sampleFileAddress } from "./file-address";
import { requiredFixture } from "./required-fixture";

export type LinkedKnowledgeLibrary = {
  root?: Folder;
  space?: { id: string; name: string; href: string };
  location?: Location;
  onChange: (root: Folder) => void;
};

const knownKnowledgeAliases = [
  { token: "2fw9rj5a", space: "ops", entryId: "refund-policy" },
  { token: "7dg4ct6r", space: "crew", entryId: "crew-plan-limits" },
  { token: "9wx5hs3b", space: "crew", entryId: "annual-billing" },
  { token: "6qt4vm8d", space: "crew", entryId: "invoice-fields" },
  { token: "5zg8tf7n", space: "crew", entryId: "press-contacts" },
  { token: "3fk6rw9c", space: "crew", entryId: "phone-support-hours" },
];

type KnowledgeAlias = {
  token: string;
  space: string;
  entryId: string;
  owner?: object;
};

const aliasesByToken = new Map(
  knownKnowledgeAliases.map((alias): [string, KnowledgeAlias] => [
    alias.token,
    alias,
  ]),
);
const stockAliases = new Map(
  knownKnowledgeAliases.map((alias): [string, KnowledgeAlias] => [
    aliasKey(alias.space, alias.entryId),
    alias,
  ]),
);
const libraryAliases = new WeakMap<object, Map<string, KnowledgeAlias>>();
const aliasLetters = "abcdefghjkmnpqrstuvwxyz23456789";
let nextAlias = 0;

function aliasKey(space: string, entryId: string) {
  return `${world.org.slug}/${encodeURIComponent(space)}/${encodeURIComponent(entryId)}`;
}

function nextAliasToken() {
  let index = ++nextAlias;
  let token = "";
  for (let digit = 0; digit < 8; digit += 1) {
    token = aliasLetters.charAt(index % aliasLetters.length) + token;
    index = Math.floor(index / aliasLetters.length);
  }
  return token;
}

function allocateAlias(space: string, entryId: string, owner?: object) {
  const key = aliasKey(space, entryId);
  let scoped = owner ? libraryAliases.get(owner) : stockAliases;
  if (!scoped && owner) {
    scoped = new Map();
    libraryAliases.set(owner, scoped);
  }
  const known = stockAliases.get(key) ?? scoped?.get(key);
  if (known) return known;
  let token = nextAliasToken();
  while (aliasesByToken.has(token)) token = nextAliasToken();
  const alias = { token, space, entryId, owner };
  scoped?.set(key, alias);
  aliasesByToken.set(token, alias);
  return alias;
}

export function sampleKnowledgeAliasExists(
  space: string,
  entryId: string,
  owner: object,
) {
  const key = aliasKey(space, entryId);
  return stockAliases.has(key) || libraryAliases.get(owner)?.has(key) === true;
}

export function sampleKnowledgeCopy(
  base: string,
  space: string,
  root: Folder,
  location: Location,
  owner?: object,
) {
  const entry = levelsAt(root, location.path)
    .at(-1)
    ?.entries.find(
      ({ id, removed, proposed }) =>
        id === location.entryId && !removed && !proposed,
    );
  if (!entry) return;
  const { token } = allocateAlias(space, entry.id, owner);
  const href = basedRouteHref(base, "knowledge_link", { token });
  return href && new URL(href, sampleBases.web).href;
}

export function sampleKnowledgeAlias(
  token: string | undefined,
  library: (space: string) => Folder | undefined,
  owner?: object,
) {
  const alias = token && aliasesByToken.get(token);
  if (!alias || (alias.owner && alias.owner !== owner)) return;
  const root = library(alias.space);
  const address = root && entryAddress(root, alias.entryId);
  if (!root || !address) return;
  const levels = levelsAt(root, address.path);
  const entry = levels
    .at(-1)
    ?.entries.find(
      ({ id, removed, proposed }) =>
        id === alias.entryId && !removed && !proposed,
    );
  if (entry)
    return knowledgeHref(
      routePath("knowledge", { namespace: world.org.slug, space: alias.space }),
      levels,
      entry,
    );
}

export function spaceKnowledgeRoot(space: string): Folder {
  if (space === "crew") return knowledgeSample("default").root;
  const root: Folder = {
    id: "knowledge",
    name: "Knowledge",
    hue: "rules",
    folders: [],
    entries: [],
  };
  function add(folder: Folder, path: string[], entry: Entry): Folder {
    const [slug, ...tail] = path;
    if (!slug) return { ...folder, entries: [...folder.entries, entry] };
    const child = folder.folders.find(({ id }) => id === slug);
    const next = add(
      child ?? {
        ...root,
        id: slug,
        name: slug.charAt(0).toUpperCase() + slug.slice(1),
      },
      tail,
      entry,
    );
    return {
      ...folder,
      folders: [...folder.folders.filter(({ id }) => id !== slug), next],
    };
  }
  return world.knowledge
    .filter((entry) => entry.space === space)
    .reduce((tree, { id, path, title, by, updated }) => {
      const attachment = world.files.find(
        (file) =>
          file.space === space && file.directory === `knowledge/${path}/files`,
      );
      return add(tree, path.split("/").slice(0, -1), {
        id,
        name: title,
        summary: "",
        body: "",
        dailyReads: [],
        writtenBy: { name: by, date: updated },
        attachments: attachment && [
          {
            href: sampleFileAddress(attachment),
            name: attachment.name,
            by: attachment.by,
            date: attachment.age,
          },
        ],
      });
    }, root);
}

export function spaceKnowledgeLocation(
  root: Folder,
  path: readonly string[],
  fallbackEntryId?: string,
): Location | undefined {
  if (fallbackEntryId) {
    const fallback = entryAddress(root, fallbackEntryId);
    if (fallback) return fallback;
  }
  let folder = root;
  const ids: string[] = [];
  for (const [index, segment] of path.entries()) {
    const child = folder.folders.find(
      ({ id, slug }) => encodeURIComponent(slug ?? id) === segment,
    );
    if (!child) {
      if (index !== path.length - 1) return;
      const entry = folder.entries.find(
        ({ id, slug }) => encodeURIComponent(slug ?? id) === segment,
      );
      return entry && { path: ids, entryId: entry.id };
    }
    ids.push(child.id);
    folder = child;
  }
  return { path: ids };
}

export function readableSpaceKnowledgeEntry(root: Folder, path: string) {
  const location = spaceKnowledgeLocation(root, path.split("/"));
  if (!location?.entryId) return;
  return levelsAt(root, location.path)
    .at(-1)
    ?.entries.find(
      (entry) =>
        entry.id === location.entryId && !entry.removed && !entry.proposed,
    );
}

export function knowledgeLinkSample() {
  const root = spaceKnowledgeRoot("ops");
  const policy = requiredFixture(
    entriesIn(root).find(({ id }) => id === "refund-policy"),
    "refund policy",
  );
  const vendorList = requiredFixture(root.entries[0], "vendor list");
  const target = {
    ...policy,
    slug: policy.id,
    id: "72aaf13d-3c8d-4731-a867-d1d4069cc814",
    key: "K-12",
  };
  const slug = "refund-checklist";
  const checklist = { ...policy, slug, name: "Refund checklist" };
  const clientNotes = "Client notes (current)";
  const folder = (
    name: string,
    id: string,
    entries: readonly Entry[] = [],
  ): Folder => ({
    ...root,
    id: name,
    name,
    folders: [],
    entries: [...entries, { ...checklist, id }],
  });
  const links = {
    "Read the refund policy": `${clientNotes}/${target.slug}`.toUpperCase(),
    "See the policy in Client notes": `Client%20notes%20%28current%29/${target.slug}`,
    "Check the approved policy": target.key,
    "Open the current policy": target.id,
    "See the refund policy": target.slug,
  };
  const ambiguousLabel = "Find the refund checklist";
  const body = Object.entries({ ...links, [ambiguousLabel]: slug })
    .map(([label, reference]) => `- [${label}](entry:${reference})`)
    .join("\n");
  const space = requiredFixture(
    world.spaces.find(({ id }) => id === "ops"),
    "Operations space",
  );
  const href = routePath("space", {
    namespace: world.org.slug,
    space: space.id,
  });
  return {
    root: {
      ...root,
      entries: [{ ...vendorList, body }],
      folders: [
        folder(clientNotes, "d11c8080-5d5f-401a-84e0-4530e6fa306d", [target]),
        folder("Archive", "b5474a36-3265-40bc-bee0-17de8aa2aab7"),
      ],
    },
    space: { id: space.id, name: space.name, href },
    entryId: vendorList.id,
    targetHref: `${href}/knowledge/${encodeURIComponent(clientNotes)}/${target.slug}`,
    labels: Object.keys(links),
    ambiguousLabel,
  };
}

export function hasSpaceKnowledgeFile(
  root: Folder,
  file: (typeof world.files)[number],
) {
  const owner = /^knowledge\/(.+)\/files$/u.exec(file.directory)?.[1];
  return Boolean(
    owner &&
    readableSpaceKnowledgeEntry(root, owner)?.attachments?.some(
      ({ href }) => href === sampleFileAddress(file),
    ),
  );
}

type CatalogEntry = Pick<
  Entry,
  "id" | "name" | "summary" | "body" | "flag" | "rule" | "waitingChanges"
> & {
  folder: string;
  approver: "elena" | "miles" | "dana";
  date: string;
  reads: number;
};

type Hue = Folder["hue"];
interface CatalogFolder {
  id: string;
  name: string;
  hue: Hue;
  folders: readonly CatalogFolder[];
  entries: readonly CatalogEntry[];
  hidden?: number;
}

function approvalPerson(name: string) {
  const record = person(name);
  if (!record) throw new Error(`Missing Knowledge story person ${name}.`);
  return { name: record.name, initials: record.initial };
}

const quill = agent("Quill");
if (!quill) throw new Error("Missing Knowledge story agent Quill.");
const quillName = quill.name;

function isoDate(date: string) {
  return `2026-11-${date.slice(4).padStart(2, "0")}`;
}

export const knowledgeDate = "2026-11-25";

const crewLines = [
  "Crew includes up to 20 users.",
  "Phone support is included with Crew and Fleet.",
  "The Squad plan is billed monthly.",
] as const;

const crewSections = [
  "Users per crew",
  "Phone support",
  "Tier name in the FAQ",
] as const;
const crewBody = [
  "Use this entry when updating the plan comparison, the launch FAQ and replies to customers.",
  ...crewSections.map(
    (section, index) => `## ${section}\n\n${crewLines[index] ?? ""}`,
  ),
  "For related policies, see [Annual billing](entry:annual-billing), [Phone support hours](entry:phone-support-hours) and [Tier names](entry:tier-names).",
].join("\n\n");

const ruleText = "Crew: up to 25 users; phone support is Fleet-only";
const demoProposals = [
  {
    id: "R-34",
    title: "Crew plan limits",
    folder: "pricing",
    age: "3 h",
    hours: 3,
    agent: "Quill",
    harness: "Codex",
    sponsor: "Priya Nair",
    group: "you",
    rationale:
      "The FAQ still uses the old user limit, lists phone support on Crew, and calls Crew the Squad plan.",
    changes: [
      {
        id: "r34-users",
        title: crewSections[0],
        summary: "20 → 25 users",
        entryId: "crew-plan-limits",
        kind: "edit",
        before: crewLines[0],
        after: "Crew includes up to 25 users.",
        context: crewBody.split("\n\n")[0],
        placement: "Pricing › Crew plan limits › Users per crew",
        effects: ["The pricing FAQ will show 25 users."],
        breaks: [{ entry: "Press contacts", links: 1 }],
      },
      {
        id: "r34-phone",
        title: crewSections[1],
        summary: "Crew and Fleet → Fleet",
        entryId: "crew-plan-limits",
        kind: "edit",
        before: crewLines[1],
        after: "Phone support is included with Fleet.",
        placement: "Pricing › Crew plan limits › Phone support",
        effects: [],
      },
      {
        id: "r34-name",
        title: crewSections[2],
        summary: "Team → Crew",
        entryId: "crew-plan-limits",
        kind: "edit",
        before: crewLines[2],
        after: "The Crew plan is billed monthly.",
        placement: "Pricing › Crew plan limits › Tier name in the FAQ",
        effects: [],
      },
    ],
  },
  {
    id: "R-15",
    title: "Crew plan claims",
    folder: "pricing",
    age: "20 h",
    hours: 20,
    agent: "Quill",
    harness: "Codex",
    sponsor: "Priya Nair",
    group: "you",
    rationale:
      "Agents writing about Crew need the approved seat and support limits before they draft customer copy.",
    changes: [
      {
        id: "r15-rule",
        title: "Add the Crew plan Rule",
        entryId: "crew-plan-claims",
        revision: "1",
        kind: "rule",
        before: "",
        after: ruleText,
        placement: "Joins Pricing between Annual billing and Crew plan limits",
        effects: [],
        similar: ["Crew plan limits", "Discounts"],
      },
    ],
  },
  {
    id: "R-38",
    title: "Handoff to support",
    folder: "support",
    age: "1 d",
    hours: 24,
    agent: "Harbor",
    harness: "Claude",
    sponsor: "Miles Carter",
    group: "agents",
    rationale:
      "Support asked for the approved Crew FAQ to be linked from the handoff.",
    changes: [
      {
        id: "r38-handoff",
        title: "Link to the approved FAQ",
        entryId: "handoff-to-support",
        kind: "edit",
        before:
          "Share the pricing FAQ, updated replies and the owner of each open question.",
        after:
          "Share the [Crew plan limits](../pricing/crew-plan-limits) FAQ, updated replies and the owner of each open question.",
        placement: "Support › Handoff to support",
        effects: ["Support can open the approved FAQ from the handoff."],
      },
    ],
  },
] as const satisfies readonly ReviewProposal[];

const slug = (name: string) => name.toLowerCase().replace(/[^a-z0-9]+/g, "-");

type Extra = Partial<
  Pick<
    CatalogEntry,
    "flag" | "rule" | "waitingChanges" | "body" | "approver" | "date"
  >
>;
type Line = readonly [
  name: string,
  summary: string,
  reads: number,
  extra?: Extra,
];

function entry(
  folder: string,
  [name, summary, reads, extra]: Line,
): CatalogEntry {
  return {
    id: slug(name),
    folder,
    name,
    summary,
    reads,
    body: `## What to do\n\nUse this page when the question comes up. Keep the wording as it is here, and ask the person who approved it when the case is new.\n\n## Where it comes from\n\nThe Crew launch team wrote it from the shipped plan sheet and the customer calls in October.`,
    approver: "elena",
    date: "Nov 20",
    flag: undefined,
    waitingChanges: undefined,
    rule: undefined,
    ...extra,
  };
}

function folder(
  hue: Hue,
  name: string,
  lines: readonly Line[],
  folders: readonly CatalogFolder[] = [],
  hidden = 0,
  idOverride?: string,
): CatalogFolder {
  const id = idOverride ?? slug(name);
  return {
    id,
    name,
    hue,
    hidden,
    folders: [...folders].sort((a, b) => a.name.localeCompare(b.name)),
    entries: lines
      .map((line) => entry(id, line))
      .sort((a, b) => a.name.localeCompare(b.name)),
  };
}

const rules = folder(
  "rules",
  "Rules",
  [
    [
      "How we write",
      "Write plainly and use the same plan names customers see.",
      58,
      { rule: true },
    ],
    [
      "Never promise a date",
      "Share a launch date after the team approves it.",
      47,
      { rule: true },
    ],
  ],
  [],
  0,
  syntheticRulesFolderId,
);

const crewLimits = `Crew includes up to 20 users. Phone support is on Crew and Fleet.

## Users

Crew has up to 20 users. Fleet starts at 21.

## Phone support

Phone support is included with Crew and Fleet, in [Phone support hours](entry:phone-support-hours).

## In the FAQ

Write plan names as in [Tier names](entry:tier-names).`;

const small: readonly CatalogFolder[] = [
  folder("brand", "Brand", [
    ["Color in print", "Which teal to use on paper, and the one exception.", 5],
    [
      "Logo clear space",
      "How much room the mark needs on a truck or a tee.",
      7,
    ],
    ["Photography", "Crews at work, in daylight, never posed.", 3],
    [
      "Voice examples",
      "Five sentences that sound like us, and five that don’t.",
      26,
    ],
  ]),
  folder(
    "customers",
    "Customers",
    [
      ["Buyer questions", "What owners ask before they pick a plan.", 31],
      ["Case stories", "Three crews who moved from Starter, with numbers.", 12],
      ["Crew size bands", "How we group customers by the crews they run.", 18],
    ],
    [
      folder("customers", "Interviews", [
        [
          "Dispatch leads",
          "What nine dispatch leads said about the morning rush.",
          9,
        ],
        ["Owner operators", "What six owners want to see on one page.", 14],
      ]),
    ],
  ),
  folder(
    "launch",
    "Launch",
    [
      [
        "Announcement checklist",
        "What to verify before the Crew announcement goes out.",
        33,
      ],
      [
        "Launch email schedule",
        "The order of the launch emails and who signs off on each.",
        24,
      ],
      [
        "Press contacts",
        "Who handles launch questions from reporters and partners.",
        10,
        { flag: "broken-links" },
      ],
    ],
    [
      folder(
        "launch",
        "Email",
        [
          [
            "Crew announcement",
            "The email every Starter customer gets on launch day.",
            28,
          ],
          ["Unsubscribe wording", "The line at the foot of every email.", 5],
          ["Upgrade nudge", "When a Starter crew is close to its users.", 13],
          ["Welcome series", "Four emails in the first two weeks.", 19],
        ],
        [
          folder("launch", "Subject lines", [
            [
              "Short and plain",
              "Under 45 characters, with the plan name first.",
              12,
            ],
            ["Words we avoid", "Free, guaranteed, act now.", 16],
          ]),
        ],
      ),
      folder("launch", "Events", [
        ["Booth kit", "What ships to a trade show, and by when.", 4],
        [
          "Webinar run sheet",
          "Who speaks when, and who watches the questions.",
          8,
        ],
      ]),
    ],
  ),
  folder(
    "pricing",
    "Pricing",
    [
      [
        "Discounts",
        "Use approved offers and get a lead’s sign-off on any exception.",
        52,
        { rule: true },
      ],
      [
        "Annual billing",
        "Invoice timing, renewals and where customers see their next charge.",
        29,
      ],
      [
        "Crew plan limits",
        "User limits, phone support and the wording for the Crew FAQ.",
        64,
        { waitingChanges: 3, body: crewLimits, date: "Nov 22" },
      ],
      [
        "Tier names",
        "The names Starter, Crew and Fleet, and when to use each.",
        41,
      ],
    ],
    [
      folder("pricing", "Offers", [
        ["Nonprofit offer", "Who gets 20% off, and the proof we ask for.", 10],
        ["Partner margin", "What resellers keep on each plan.", 7],
        [
          "Switch offer",
          "Three free months for crews leaving a competitor.",
          15,
        ],
      ]),
      folder(
        "pricing",
        "Regions",
        [
          ["Currency rounding", "How a price rounds in each currency.", 14],
          ["Price list rules", "When a region gets its own price list.", 11],
        ],
        [
          folder("pricing", "Asia Pacific", [
            [
              "GST wording",
              "How tax shows on Australian and Indian invoices.",
              6,
            ],
            ["Yen price points", "Prices that end in 00, and why.", 4],
          ]),
          folder(
            "pricing",
            "Europe",
            [
              [
                "Euro price points",
                "The euro price of each plan, set once a year.",
                17,
              ],
              [
                "VAT on invoices",
                "When VAT is on the invoice and when the buyer pays it.",
                22,
              ],
            ],
            [
              folder("pricing", "Germany", [
                [
                  "Invoice fields",
                  "The nine fields a German invoice must carry.",
                  9,
                ],
                ["Small print", "The renewal line German law asks for.", 5],
              ]),
              folder("pricing", "Nordics", [
                ["Krona and krone", "Three currencies, one price list.", 6],
              ]),
            ],
          ),
        ],
      ),
    ],
  ),
  folder(
    "support",
    "Support",
    [
      [
        "Handoff to support",
        "Give the support team the approved FAQ and open questions.",
        34,
      ],
      [
        "Phone support hours",
        "Where Fleet customers find their hours and contact number.",
        20,
        { flag: "review-due" },
      ],
    ],
    [
      folder("support", "Escalations", [
        [
          "Severity words",
          "What urgent, high and normal mean to a customer.",
          17,
        ],
        ["Who is on call", "The person to wake, by hour and by region.", 13],
      ]),
      folder("support", "Replies", [
        ["Invoice copy", "How to resend an invoice.", 9],
        ["Outage reply", "What to say in the first ten minutes.", 6],
        [
          "Refund reply",
          "When a refund is automatic, and the words for it.",
          25,
        ],
        ["User limit reply", "What to say when a crew hits its users.", 30],
      ]),
    ],
  ),
];

const more: readonly CatalogFolder[] = [
  folder(
    "contracts",
    "Contracts",
    [
      ["Data processing", "The annex we attach, and who may edit it.", 21],
      ["Renewal terms", "Who signs off when a term changes at renewal.", 36],
      ["Reseller terms", "Margins and the territories they cover.", 11],
    ],
    [
      folder(
        "contracts",
        "Annexes",
        [["Security annex", "What we promise about data.", 12]],
        [],
        14,
      ),
      folder(
        "contracts",
        "Templates",
        [["Order form", "The two-page form.", 19]],
        [],
        21,
      ),
    ],
    18,
  ),
  folder(
    "dispatch",
    "Dispatch",
    [
      ["Job photos", "What a crew photographs before leaving a site.", 23],
      ["Route windows", "The hours a crew can be promised to a customer.", 44],
      ["Storm days", "What we tell customers when a region closes.", 15],
    ],
    [
      folder(
        "dispatch",
        "Regions served",
        [["Gulf coast", "Roads that close first.", 8]],
        [],
        26,
      ),
      folder(
        "dispatch",
        "Safety",
        [["Ladder rules", "When two people hold.", 13]],
        [],
        19,
      ),
    ],
    18,
  ),
  folder(
    "sales",
    "Sales",
    [
      ["Call openers", "Three first lines that get a second sentence.", 18],
      ["Objections", "What buyers push back on, and what we say.", 39],
      ["Who to call", "The order of a week of calls.", 9],
    ],
    [
      folder(
        "sales",
        "Competitors",
        [["Where we lose", "Five reasons, from 40 lost deals.", 27]],
        [],
        12,
      ),
    ],
    22,
  ),
];

const root = (
  folders: readonly CatalogFolder[],
  hidden = 0,
): CatalogFolder => ({
  id: "",
  name: "Knowledge",
  hue: "rules",
  folders: [...folders].sort((a, b) => a.name.localeCompare(b.name)),
  entries: [],
  hidden,
});

const smallTree = root(small);
const largeTree = root([
  ...more,
  ...small.map((item, index) => ({
    ...item,
    hidden: [38, 21, 24, 13, 6][index],
  })),
]);

const approvers = {
  elena: approvalPerson("Elena Ortiz"),
  miles: approvalPerson("Miles Carter"),
  dana: approvalPerson("Dana Brooks"),
};
const fresh = new Set([
  "words-we-avoid",
  "euro-price-points",
  "refund-reply",
  "voice-examples",
]);
function linkedEntryIds(root: Folder, entries: readonly Entry[]) {
  const { markdown, addresses } = knowledgeLinks(root, "/knowledge", entries);
  const byHref = new Map(addresses.map(({ href, entry }) => [href, entry.id]));
  return (reference: string) => {
    const link = resolveMarkdownEntryLink(markdown, reference);
    return link && byHref.get(link.href);
  };
}

function linksIn(
  body: string,
  entryIdFor: (reference: string) => string | undefined,
) {
  const links = new Map<string, NonNullable<Entry["linksTo"]>[number]>();
  for (const { name, target } of markdownLinks(body)) {
    const reference = target.startsWith("entry:")
      ? target.slice("entry:".length)
      : /^\.\.?\//u.test(target) && target.split("/").at(-1);
    if (!reference) continue;
    const entryId = entryIdFor(reference);
    const key = entryId
      ? `entry:${entryId}`
      : `broken:${name.toLocaleLowerCase()}`;
    links.set(key, { name, entryId });
  }
  return [...links.values()];
}

export function incomingEntryLinks(entries: readonly Entry[], id: string) {
  return entries.filter(
    (entry) =>
      entry.id !== id &&
      !entry.removed &&
      !entry.proposed &&
      entry.linksTo?.some(({ entryId }) => entryId === id),
  );
}

function days(id: string, reads: number) {
  let seed = Array.from(id).reduce(
    (sum, letter) => (sum * 31 + letter.charCodeAt(0)) >>> 0,
    7,
  );
  const weights = Array.from({ length: 14 }, (_, day) => {
    seed = (seed * 1103515245 + 12345) >>> 0;
    return (
      (day % 7 === 2 || day % 7 === 3 ? 0.15 : 0.5) + ((seed >>> 8) % 100) / 100
    );
  });
  const total = weights.reduce((sum, weight) => sum + weight, 0);
  const result = weights.map((weight) => Math.floor((weight / total) * reads));
  let rest = reads - result.reduce((sum, each) => sum + each, 0);
  for (let day = 13; rest > 0; day = (day + 11) % 14, rest -= 1)
    result[day] = (result[day] ?? 0) + 1;
  return result;
}

function convert(entry: CatalogEntry): Entry {
  return {
    ...entry,
    ...(entry.id === "crew-plan-limits" && {
      body: crewBody.replace(/\]\(\.\/([\w-]+)\)/g, "](entry:$1)"),
    }),
    ...(entry.id === "handoff-to-support" && {
      body: `## What to do\n\n${demoProposals[2].changes[0].before}\n\n## Where it comes from\n\nThe Crew launch team wrote it from the approved FAQ.`,
    }),
    ...(entry.id === "phone-support-hours" && {
      body: `${entry.body}\n\n[Who is on call](entry:who-is-on-call) gives the escalation contact.`,
    }),
    ...(entry.id === "invoice-fields" && {
      body: `${entry.body}\n\nSee [Small print](entry:small-print) for the renewal line.`,
    }),
    ...(entry.id === "press-contacts" && {
      body: "Ask the launch lead before sharing contact details.\n\n## Press materials\n\nUse [Case stories](entry:case-stories) for approved customer examples. The [Old press kit](entry:old-press-kit) and [Fall event page](entry:fall-event-page) hold the background.",
    }),
    approver: {
      ...approvers[entry.approver],
      date: entry.date,
      isoDate: isoDate(entry.date),
      note: "On the web",
    },
    writtenBy: {
      name: quillName,
      harness: "Codex",
      date: "2026-11-19",
      forWhom: approvalPerson("Priya Nair"),
    },
    readsInTasks: Math.ceil(entry.reads / 4),
    ...(entry.flag === "review-due" && { reviewBy: "2026-11-01" }),
    ...(entry.id === "annual-billing" && {
      markedUpToDateBy: { ...approvers.miles, date: "2026-11-24" },
    }),
    dailyReads: days(entry.id, entry.reads),
    fresh: fresh.has(entry.id),
  };
}

const proposed: Entry = {
  id: "crew-plan-claims",
  name: "Crew plan claims",
  summary: demoProposals[1].changes[0].after,
  body: demoProposals[1].changes[0].after,
  rule: true,
  proposed: true,
  waitingChanges: 1,
  dailyReads: days("crew-plan-claims", 0),
  writtenBy: {
    name: quillName,
    harness: "Codex",
    date: "2026-11-24",
    forWhom: approvalPerson("Priya Nair"),
  },
};

function generated(folder: string, count: number, rule = false): Entry[] {
  const names = [
    "Access",
    "Billing",
    "Customer",
    "Dispatch",
    "Escalation",
    "Fleet",
    "Guarantee",
    "Handoff",
    "Invoice",
    "Job",
    "Kit",
    "Launch",
    "Member",
    "Notice",
    "Order",
    "Pricing",
    "Queue",
    "Renewal",
    "Schedule",
    "Transfer",
    "Upgrade",
    "Vehicle",
    "Warranty",
  ];
  return Array.from({ length: count }, (_, index) => {
    const number = String(index + 1).padStart(3, "0");
    const id = `${folder}-${number}`;
    const topic = names[index % names.length] ?? "Access";
    return {
      id,
      rule,
      name: `${topic} ${rule ? "rule" : "reference"} ${number}`,
      summary: `When to use the ${topic.toLowerCase()} guidance for the Crew plan.`,
      body: `## ${topic}\n\nUse the figures in the approved plan sheet. Ask the space lead before making an exception.`,
      approver: { ...approvers.miles, date: "Nov 20", isoDate: "2026-11-20" },
      dailyReads: days(id, index % 3),
    };
  });
}

function convertFolder(source: CatalogFolder, prefix = ""): Folder {
  const scope = prefix ? `${prefix}-${source.id}` : source.id;
  return {
    id: source.id,
    hue: source.hue,
    name: source.name,
    entries: [
      ...source.entries.map(convert),
      ...generated(scope, source.hidden ?? 0),
    ],
    folders: source.folders.map((folder) => convertFolder(folder, scope)),
  };
}

const guide: Entry = {
  id: "working-in-this-space",
  approver: { ...approvers.elena, date: "Nov 20", isoDate: "2026-11-20" },
  dailyReads: days("working-in-this-space", 5),
  readsInTasks: 2,
  name: "Working in this space",
  summary: "Where to find the Crew plan and who to ask about it.",
  body: "Use the approved Crew plan sheet. Ask Elena Ortiz when a customer’s case is new.",
};
const general: Folder = {
  id: "general",
  name: "General",
  hue: "support",
  entries: [guide],
  folders: [],
};
const unreadFolder: Folder = {
  ...general,
  entries: [{ ...guide, dailyReads: [], readsInTasks: 0 }],
};
const emptyFolder: Folder = {
  id: "archives",
  name: "Archives",
  hue: "dispatch",
  entries: [],
  folders: [],
};
const longName = "Internationalisierungskonfigurationsdokumentationsrichtlinie";
const longTitles = [
  "what to say when a customer moves a crew between two dispatch regions in the middle of a month",
  "the words we use for dispatchers, crews, depots and subcontractors in every market we sell in",
  longName,
];
const longTitled = generated("brand", 150).map((entry, index) =>
  index % 4
    ? entry
    : {
        ...entry,
        name: `${entry.name}: ${longTitles[(index / 4) % longTitles.length] ?? longName}`,
        fresh: index % 8 === 0,
      },
);
const multilingualSummary =
  "Οδηγίες χρήσης. Einführung in internationale Richtlinien und die مراجعة المستندات. ";
const words = [
  "ελληνικά",
  "العربية",
  "Überprüfung",
  "Verantwortung",
  "vereinbarte",
  "Supportzeiten",
  "für",
  "Verträge",
];
const longBody = Array.from(
  { length: 20 },
  (_, index) =>
    `## Abschnitt ${String(index + 1)}\n\n${Array.from({ length: 198 }, (_, i) => words[i % words.length]).join(" ")}`,
).join("\n\n");
const stressEntry: Entry = {
  ...guide,
  id: "long-entry",
  name: longName,
  summary: Array.from(multilingualSummary.repeat(2))
    .slice(0, 120)
    .join("")
    .trimEnd(),
  body: longBody,
  approver: {
    name: "Aleksandrs Konstantīns von Überlingen-Fernández",
    initials: "AK",
    date: "Nov 25",
    isoDate: "2026-11-25",
  },
};
const stressNames = [
  "Ländervereinbarungen",
  "Veröffentlichungsbedingungen",
  "Συμβάσεις υποστήριξης",
  "Internationalisierung",
  "RechtlicheGrundlagen",
  "Fuhrparkbedingungen",
  "مراجعة المستندات",
  "Handelsbestimmungen",
  "Eskalationsvereinbarungen",
  "Inbetriebnahmehinweise",
  "ZusätzlicheVertragsvereinbarungen",
  longName,
];
const stressPath = stressNames.map((_, index) => `level-${String(index + 1)}`);
const deepStress = stressNames.reduceRight<Folder[]>(
  (folders, name, index) => [
    {
      id: `level-${String(index + 1)}`,
      name,
      hue: "contracts",
      folders,
      entries: index === 11 ? [stressEntry] : [],
    },
  ],
  [],
);

const locations: Record<string, Location> = {
  topic: { path: ["pricing"] },
  "search-folder": { path: ["pricing"] },
  "search-folder-empty": { path: ["pricing"] },
  deep: {
    path: ["pricing", "regions", "europe", "germany"],
    entryId: "invoice-fields",
  },
  "empty-folder": { path: ["archives"] },
  "unread-folder": { path: ["general"] },
  "activity-hidden": { path: ["general"] },
  paging: { path: ["brand"] },
  "paging-long": { path: ["brand"], entryId: "brand-081" },
  rules: { path: [syntheticRulesFolderId] },
  "rules-limit": { path: [syntheticRulesFolderId] },
  "rules-over-limit": { path: [syntheticRulesFolderId] },
  general: { path: ["general"] },
  reference: { path: ["pricing"], entryId: "annual-billing" },
  entry: { path: ["pricing"], entryId: "crew-plan-limits" },
  rule: { path: [], trail: [syntheticRulesFolderId], entryId: "how-we-write" },
  proposed: {
    path: ["pricing"],
    trail: [syntheticRulesFolderId],
    entryId: "crew-plan-claims",
  },
  broken: { path: ["launch"], entryId: "press-contacts" },
  overdue: { path: ["support"], entryId: "phone-support-hours" },
  "viewer-entry": { path: ["pricing"], entryId: "crew-plan-limits" },
  removed: { path: ["pricing"], entryId: "tier-names" },
  worst: { path: stressPath, entryId: stressEntry.id },
};

export function knowledgeSample(state: string) {
  const viewer = [
    "viewer",
    "viewer-entry",
    "proposal-comments-viewer",
    "proposal-comments-decided-viewer",
  ].includes(state);
  const contributor = state === "contributor" || state.startsWith("sent");
  const readOnly = state === "readonly" || state === "offline";
  const empty = ["empty", "empty-connect", "empty-proposed"].includes(state);
  const waiting =
    !empty &&
    ![
      "quiet",
      "empty",
      "viewer",
      "readonly",
      "offline",
      "health-empty",
      "review-empty",
    ].includes(state);
  const isWorst = state === "worst";
  const canReview = !viewer && !readOnly;
  const rulesFolder = convertFolder(rules);
  const materialize = (folder: Folder): Folder => ({
    ...folder,
    folders: folder.folders.map(materialize),
    entries: folder.entries.map((entry) => ({
      ...entry,
      waitingChanges: waiting && !viewer ? entry.waitingChanges : undefined,
      changeWaiting: Boolean(entry.waitingChanges && (waiting || viewer)),
      ...(state === "health-empty" && {
        flag: undefined,
        reviewBy: undefined,
        ...(entry.id === "press-contacts" && {
          body: "Ask the launch lead before sharing contact details. Use [Case stories](entry:case-stories) for approved customer examples.",
        }),
      }),
      ...(state === "removed" &&
        entry.id === "tier-names" && {
          removed: { name: approvers.dana.name, date: "Nov 25" },
        }),
    })),
  });
  const tree = materialize(
    convertFolder(isWorst || state === "large" ? largeTree : smallTree),
  );
  const extraRules = ["rules-limit", "rules-over-limit"].includes(state)
    ? generated("rule", 21, true)
    : [];
  const proposedRule = waiting && canReview && !contributor ? [proposed] : [];
  const pricing = tree.folders.find(({ id }) => id === "pricing");
  const rootRules = [...rulesFolder.entries, ...extraRules];
  const projectedRules = [
    ...rootRules.map((entry) => ({ ...entry, canonicalPath: [] })),
    ...[
      ...(pricing?.entries.filter(({ rule }) => rule) ?? []),
      ...proposedRule,
    ].map((entry) => ({ ...entry, canonicalPath: ["pricing"] })),
  ];
  const folders = [
    { ...rulesFolder, entries: projectedRules },
    ...tree.folders.map((folder) =>
      state.startsWith("paging") && folder.id === "brand"
        ? {
            ...folder,
            entries: [
              ...folder.entries,
              ...(state === "paging" ? generated("brand", 75) : longTitled),
            ],
          }
        : folder.id === "pricing" && proposedRule.length
          ? { ...folder, entries: [...folder.entries, ...proposedRule] }
          : folder,
    ),
    ...(state === "general" ? [general] : []),
    ...(state === "unread-folder" || state === "activity-hidden"
      ? [unreadFolder]
      : []),
    ...(state === "empty-folder" ? [emptyFolder] : []),
    ...(isWorst ? deepStress : []),
  ];
  return {
    root: {
      ...tree,
      entries: empty ? [] : [...tree.entries, ...rootRules],
      folders: empty ? [] : folders,
    },
    initial: locations[state] ?? {
      path: [],
    },
    initialQuery:
      state === "search" || state === "search-folder"
        ? "invoice"
        : state === "search-empty" || state === "search-folder-empty"
          ? "payroll"
          : state === "search-cut"
            ? "invoice timing renewals customer charge VAT discounts crew plan limits partner margin nonprofit offer switch offer currency rounding price list rules GST wording yen price points euro price points small print"
            : "",
    canReview,
    canEdit: !viewer && !readOnly,
    canFix: !viewer && !readOnly,
    isEmpty: empty,
    ruleUse:
      state === "rules-limit" ? 82 : state === "rules-over-limit" ? 100 : 41,
  };
}

const crew = demoProposals[0];
const rule: ReviewProposal = {
  ...demoProposals[1],
  folder: syntheticRulesFolderId,
};
const handoff: ReviewProposal = {
  ...demoProposals[2],
  agent: "Lark",
  harness: "ChatGPT",
  sponsor: "Elena Ortiz",
};
const proposals: readonly ReviewProposal[] = [crew, rule, handoff];
const otherChanges = [
  { entryId: "launch-email-schedule", hours: 28 },
  { entryId: "refund-reply", hours: 60 },
] as const;

const move: ReviewProposal = {
  ...demoProposals[2],
  id: "R-47",
  title: "Press contacts",
  folder: "launch",
  rationale:
    "Support uses these contacts when a crew asks about launch coverage.",
  group: "you",
  changes: [
    {
      id: "r47-move",
      kind: "move",
      destinationFolder: "Support",
      destinationPath: ["support"],
      title: "Move to Support",
      entryId: "press-contacts",
      before: "Launch / Press contacts",
      after: "Support / Press contacts",
      textUnchanged: true,
      placement: "Moves from Launch to Support, after Phone support hours.",
      effects: ["Links to the old location redirect."],
    },
  ],
};

const newEntry: ReviewProposal = {
  ...demoProposals[2],
  id: "R-48",
  title: "Partner pricing",
  folder: "pricing",
  rationale: "Partners asked twice this week how Crew discounts are approved.",
  group: "you",
  changes: [
    {
      id: "r48-new",
      kind: "new",
      title: "Add Partner pricing",
      entryId: "partner-pricing",
      name: "Partner pricing",
      summary: "Who approves Crew discounts for partners.",
      destinationFolder: "Pricing",
      path: "pricing/partner-pricing",
      before: "",
      after:
        "Send discounts for Crew partners to the pricing lead before quoting a rate.",
      placement: "Joins Pricing after Discounts.",
      similar: ["Discounts", "Annual billing"],
      effects: [],
    },
  ],
};

const removal: ReviewProposal = {
  ...demoProposals[2],
  id: "R-49",
  title: "Tier names",
  folder: "pricing",
  rationale: "The shipped plan sheet now carries these names.",
  group: "you",
  changes: [
    {
      id: "r49-remove",
      kind: "remove",
      title: "Remove the old tier names",
      entryId: "tier-names",
      before:
        "Use **Starter**, **Crew** and **Fleet** in plan names. Match the casing on the pricing page and in the product.",
      after: "",
      placement: "Leaves Pricing.",
      effects: ["History stays available at the entry’s address."],
    },
  ],
};

const rename: ReviewProposal = {
  ...move,
  id: "R-50",
  title: "Discounts",
  folder: "pricing",
  rationale: "Partners look for this Rule alongside the pricing guidance.",
  changes: [
    {
      id: "r50-rename",
      kind: "rename",
      title: "Rename Discounts",
      entryId: "discounts",
      name: "Crew discounts",
      nameBefore: "Discounts",
      before: "Discounts",
      after: "Crew discounts",
      textUnchanged: true,
      placement: "Stays in Pricing.",
      effects: ["Links to the old location redirect."],
    },
  ],
};

const linkedProposal: ReviewProposal = {
  ...crew,
  id: "R-51",
  changes: [
    {
      ...crew.changes[0],
      id: "r51-users",
      after:
        "Crew includes up to 25 users. See [Partner pricing](entry:partner-pricing) and [Tier names](entry:tier-names).",
    },
    ...newEntry.changes,
    ...removal.changes,
    ...rule.changes.map((change) => ({
      ...change,
      id: "r51-rule",
      after: `${change.after}. See [Partner pricing](entry:partner-pricing) and [Tier names](entry:tier-names).`,
    })),
  ],
};

const stale: ReviewProposal = {
  ...demoProposals[2],
  changes: handoff.changes.map((change) => ({
    ...change,
    stale: true,
    staleRevision: "4",
  })),
};

// Long enough that the end of the new text starts below the window.
const userRules = (users: number) =>
  [
    "A trial holds {n} users for 30 days.",
    "An invoice covers {n} users each month.",
    "Adding a user past {n} asks an owner first.",
    "A guest counts toward the {n} users.",
    "Support quotes {n} users in every reply.",
    "The pricing page lists {n} users under Crew.",
    "A refund keeps {n} users until the period ends.",
    "The welcome email names the {n} users.",
    "A downgrade warns a team above {n} users.",
    "An export lists all {n} users by name.",
  ]
    .map((rule) => `## ${rule.replace("{n} ", "")}\n\n${rule}`)
    .join("\n\n")
    .replaceAll("{n}", String(users));

const revised: ReviewProposal = {
  ...crew,
  condition: "revised",
  changes: crew.changes.map((change, index) => ({
    ...change,
    ...(index === 0 && {
      before: userRules(10),
      after: userRules(25),
      effects: ["The pricing FAQ will show 25 named users."],
    }),
  })),
};

const ownParty: ReviewProposal = {
  ...crew,
  sponsor: "Elena Ortiz",
  group: "agents",
};

const mine: ReviewProposal = {
  ...newEntry,
  agent: approvers.elena.name,
  person: approvers.elena,
  sponsor: approvers.elena.name,
  harness: undefined,
  condition: "own-party",
  group: "agents",
  mine: "person",
  leftToAdmin: true,
  changes: newEntry.changes.map((change) => ({
    ...change,
    mayTakeBack: true,
    noDeclineDecision: true,
  })),
};

const mineStale: ReviewProposal = {
  ...mine,
  title: stale.title,
  folder: stale.folder,
  changes: stale.changes.map((change) => ({
    ...change,
    mayTakeBack: true,
    noDeclineDecision: true,
  })),
};

const agentStale: ReviewProposal = {
  ...stale,
  agent: "Quill",
  sponsor: approvers.elena.name,
  condition: "own-party",
  group: "agents",
  mine: "agent",
  leftToAdmin: true,
};

// The text it would undo is no longer in the entry.
const reversalStale: ReviewProposal = {
  ...crew,
  id: "R-52",
  condition: "reversing",
  changes: [{ ...crew.changes[0], before: "Crew includes up to 30 users." }],
};

// Opened by its address: the list only counts it.
const othersRule: ReviewProposal = {
  ...rule,
  condition: "viewer",
  adminDecides: true,
  group: "also",
};

const decided: ReviewProposal = {
  ...demoProposals[2],
  condition: "decided",
  settlement: {
    ...approvers.dana,
    date: "Nov 25, 10:42 AM",
    isoDate: "2026-11-25T10:42:00Z",
  },
};

const seatsChange = {
  ...crew.changes[0],
  id: "r55-users",
  path: "pricing/crew-plan-limits",
  writtenFor: 4,
};
const users: ReviewProposal = {
  ...crew,
  id: "R-55",
  rationale: "The FAQ still uses the old user limit.",
  changes: [seatsChange],
};

const commentsBatch: ReviewProposal = {
  ...crew,
  changes: [
    ...crew.changes.slice(1, 2),
    ...crew.changes.filter((_, index) => index !== 1),
  ],
};

const proposalStates: Readonly<Record<string, ReviewProposal>> = {
  "proposal-comments": users,
  "proposal-comments-empty": users,
  "proposal-comments-long": users,
  "proposal-comments-owner": users,
  "proposal-comments-failed": users,
  "proposal-comments-viewer": { ...users, condition: "viewer" },
  "proposal-comments-decided-viewer": { ...users, condition: "viewer" },
  "proposal-comments-batch": commentsBatch,
  "proposal-comments-batch-linked": commentsBatch,
  "proposal-comments-rule": rule,
  "request-erased": {
    ...users,
    title: "Erased · Nov 19",
    rationale: "",
    changes: [],
    condition: "decided",
    erasedAt: "2026-11-19T10:00:00.000Z",
  },
  "proposal-erased": {
    ...users,
    age: "3 d",
    hours: 72,
    rationale: "",
    changes: users.changes.map(({ id, entryId, kind }) => ({
      id,
      entryId,
      kind,
      title: "",
      before: "",
      after: "",
      placement: "",
      effects: [],
    })),
    erasure: { name: "Jordan Ellis", date: "Nov 25", isoDate: "2026-11-25" },
  },
};

export function proposalCommentScenario(state: string) {
  const scenarios: Readonly<Record<string, CommentScenario>> = {
    "proposal-comments": "populated",
    "proposal-comments-empty": "empty",
    "proposal-comments-long": "long",
    "proposal-comments-owner": "owner-menu",
    "proposal-comments-failed": "failed",
    "proposal-comments-viewer": "viewer",
    "proposal-comments-decided-viewer": "viewer",
    "proposal-comments-batch": "populated",
    "proposal-comments-batch-linked": "linked",
    "proposal-comments-rule": "populated",
  };
  return scenarios[state];
}

export function proposalCommentRecord(state: string) {
  const proposal = proposalStates[state];
  if (!proposal) return undefined;
  const [first, second, third] = proposal.changes.map(({ id, title }) => ({
    id,
    label: title,
    named: `the Knowledge proposal ${title} (${proposal.id})`,
  }));
  return {
    proposalId: proposal.id,
    primary: second ?? first,
    before: second ? first : undefined,
    after: third,
  };
}

const mixed: ReviewProposal = {
  ...crew,
  changes: crew.changes.map((change, index) =>
    index === 1 ? { ...change, stale: true, staleRevision: "4" } : change,
  ),
};

export const reviewOptions = {
  review: "Review · by batch",
  focused: "R-34 · 1 of 3 viewed",
  "review-unread": "R-34 · 0 of 3 viewed",
  "review-ready": "R-34 · 3 of 3 viewed",
  "review-preview": "R-34 · preview as approved",
  "review-edit": "R-34 · edit",
  "review-decline": "R-34 · decline",
  "review-rule": "R-15 · Rule change",
  "rule-approval": "Rule change · confirmation",
  "review-move": "Review · move",
  "review-rename": "Review · rename",
  "review-links": "Review · linked entries in a batch",
  "review-new": "Review · new entry",
  "review-remove": "Review · removal",
  "review-stale": "Review · out of date",
  "review-revised": "Review · changed since opened",
  "review-own": "Review · own party",
  "review-mine": "Review · your own change",
  "review-mine-stale": "Review · your own change needs redoing",
  "review-agent-stale": "Review · your agent’s change needs redoing",
  "review-reversal-stale": "Review · a reversal that no longer fits",
  "review-contributor": "Review · Contributor",
  "review-others-rule": "Review · another’s Rule change",
  "review-decided": "Review · decided elsewhere",
  "review-decided-single": "Review · decided with one change waiting",
  "review-withdrawn": "Withdrawn batch with a recorded decline",
  "review-mixed": "Review · partly stale, one declined",
  "review-taken-back": "Review · one approval taken back",
  "review-relayed-batch": "A batch with decisions made in chat",
  "review-relayed-reader": "A batch read by someone else",
  "review-empty": "Review · nothing waiting",
  "review-end": "R-34 · end of batch",
  "can-also-decide": "Review · can also decide",
  "proposal-comments": "R-55 · Comments",
  "proposal-comments-empty": "R-55 · no comments yet",
  "proposal-comments-long": "R-55 · long thread",
  "proposal-comments-owner": "R-55 · Owner",
  "proposal-comments-failed": "R-55 · send fails once",
  "proposal-comments-viewer": "R-55 · Viewer",
  "proposal-comments-decided-viewer": "R-55 · approved · Viewer",
  "proposal-comments-batch": "R-34 · Comments on a batch",
  "proposal-comments-batch-linked": "R-34 · Linked comment in a batch",
  "proposal-comments-rule": "R-15 · Comments on a Rule change",
  "proposal-erased": "R-55 · erased",
  "request-erased": "R-55 · erased request",
};
function relayedReview(eligible: boolean): ReviewProposal {
  return {
    ...crew,
    changes: crew.changes.map((change, index) => ({
      ...change,
      decision: sampleProposalDecision(
        crew.id,
        change.entryId,
        index === 0 ? "approval" : index === 1 ? "decline" : "direct",
        eligible,
      ),
    })),
  };
}

const reviewExamples: Readonly<Record<string, ReviewProposal>> = {
  "review-rule": rule,
  "rule-approval": rule,
  "review-move": move,
  "review-rename": rename,
  "review-links": linkedProposal,
  "review-new": newEntry,
  "review-remove": removal,
  "review-stale": stale,
  "review-revised": revised,
  "review-own": ownParty,
  "review-mine": mine,
  "review-mine-stale": mineStale,
  "review-agent-stale": agentStale,
  "review-reversal-stale": reversalStale,
  "review-others-rule": othersRule,
  "review-decided": decided,
  "review-withdrawn": {
    ...crew,
    condition: "decided",
    withdrawal: { by: crew.agent, requestKey: crew.id },
  },
  "review-mixed": mixed,
  "review-relayed-batch": relayedReview(true),
  "review-relayed-reader": relayedReview(false),
  "review-taken-back": {
    ...crew,
    changes: crew.changes.map((change, index) =>
      index === 0 ? { ...change, takenBackBy: approvers.elena.name } : change,
    ),
  },
};

const elenaReviewer = { kind: "person" as const, ...approvers.elena };

export function initialDecisions(state: string): Record<string, Decision> {
  if (state === "can-also-decide") return { "r34-users": { kind: "approved" } };
  if (state === "one-left")
    return {
      "r34-users": { kind: "approved" },
      "r34-phone": { kind: "approved" },
      "r15-rule": { kind: "approved", revision: "1" },
    };
  if (state === "review-relayed-batch" || state === "review-relayed-reader")
    return Object.fromEntries(
      crew.changes.map(({ id }, index) => [
        id,
        {
          kind: index === 1 ? "declined" : "approved",
          recordedBy: {
            reviewer:
              index < 2
                ? {
                    kind: "person",
                    name: relaySponsor,
                    initials: world.worstCase.long.initial,
                  }
                : elenaReviewer,
            at: knowledgeDate,
          },
        },
      ]),
    );
  if (state === "review-mixed")
    return { "r34-name": { kind: "declined", reason: "Not needed" } };
  if (state === "review-withdrawn")
    return {
      "r34-name": {
        kind: "declined",
        reason: "Not needed",
        recordedBy: { reviewer: elenaReviewer, at: "Nov 25" },
      },
    };
  if (state === "review-taken-back")
    return Object.fromEntries(
      crew.changes.map(({ id }) => [id, { kind: "approved" }]),
    );
  if (state === "proposal-comments-decided-viewer")
    return {
      "r55-users": {
        kind: "approved",
        recordedBy: { reviewer: elenaReviewer, at: "2026-11-25T09:40:00Z" },
      },
    };
  if (state === "proposal-erased")
    return {
      "r55-users": {
        kind: "declined",
        reason: "Not needed",
        recordedBy: { reviewer: elenaReviewer, at: "2026-11-22T15:10:00Z" },
        revision: changeRevision(seatsChange),
      },
    };
  return {};
}

export function reviewFixture(state: string) {
  if (state === "review-decided-single")
    return {
      queue: [decided, newEntry],
      initial: decided.id,
      others: [],
      hiddenRules: 0,
      opening: { viewed: [] },
    };
  const alone = proposalStates[state];
  if (alone)
    return {
      queue: [alone],
      initial: alone.id,
      others:
        state === "proposal-comments-viewer"
          ? [...otherChanges, { entryId: "crew-plan-limits", hours: 3 }]
          : otherChanges,
      hiddenRules: 0,
      opening: { viewed: [] },
    };
  if (state === "empty-proposed")
    return {
      queue: [newEntry],
      initial: undefined,
      others: [],
      hiddenRules: 0,
      opening: { viewed: [] },
    };
  const example = reviewExamples[state];
  const contributor = [
    "contributor",
    "review-contributor",
    "review-mine",
    "review-mine-stale",
    "review-agent-stale",
    "review-others-rule",
  ].includes(state);
  const empty = ["review-empty", "quiet", "empty", "empty-connect"].includes(
    state,
  );
  const onlyOthers = state === "others";
  const also = state === "can-also-decide";
  const available = proposals
    .filter(({ id }) => !contributor || id !== "R-15")
    .map((proposal) => {
      if (contributor && proposal.group === "agents") {
        return {
          ...proposal,
          condition: "own-party" as const,
          leftToAdmin: true,
        };
      }
      return (also && proposal.id === "R-34") ||
        (onlyOthers && proposal.group === "you")
        ? { ...proposal, group: "also" as const }
        : proposal;
    });
  const queue = empty
    ? []
    : example
      ? [example, ...available.filter(({ id }) => id !== example.id)]
      : available;
  const initial =
    example?.id ??
    (state === "review-end" ||
    state === "focused" ||
    (state.startsWith("review-") && state !== "review-empty")
      ? "R-34"
      : undefined);
  const seen =
    state === "review-ready"
      ? 3
      : state === "review-end"
        ? 2
        : [
              "focused",
              "review-preview",
              "review-edit",
              "review-decline",
              "review-contributor",
              "review-mixed",
            ].includes(state)
          ? 1
          : 0;
  return {
    queue,
    initial,
    others: empty ? [] : otherChanges,
    hiddenRules: contributor ? 1 : 0,
    opening: {
      viewed: crew.changes.slice(0, seen).map(({ id }) => id),
      end: ["review-end", "review-ready"].includes(state),
      collapsed: state === "review-unread",
      confirmation: state === "rule-approval",
      preview: state === "review-preview",
      form:
        state === "review-edit"
          ? ("edit" as const)
          : state === "review-decline"
            ? ("decline" as const)
            : undefined,
    },
  };
}

export function projectLibrary(
  root: Folder,
  proposals: readonly ReviewProposal[],
  decisions: Decisions,
  savedDraftBody?: (
    body: string,
    change: ReviewChange,
    decision: Decision,
  ) => string | undefined,
) {
  const changes = proposals.flatMap((proposal) =>
    proposal.changes.map((change) => ({ proposal, change })),
  );
  const original = entriesIn(root);
  const approver = {
    ...approvers.elena,
    date: "Nov 25",
    isoDate: "2026-11-25",
  };
  const approvedBy = (decision?: Decision) => {
    const recorded = decision?.recordedBy;
    if (!recorded) return approver;
    return {
      ...approver,
      name: recorded.reviewer.name,
      initials: recorded.reviewer.initials,
      date: new Intl.DateTimeFormat("en-US", {
        month: "short",
        day: "numeric",
        timeZone: "UTC",
      }).format(new Date(recorded.at)),
      isoDate: recorded.at.slice(0, 10),
    };
  };
  const approved = changes.flatMap(({ proposal, change }) => {
    const decision = decisionFor(change, decisions);
    return !change.stale && decision?.kind === "approved"
      ? [{ proposal, change, decision }]
      : [];
  });
  const removed = new Set([
    ...original.filter((entry) => entry.removed).map(({ id }) => id),
    ...approved
      .filter(({ change }) => change.kind === "remove")
      .map(({ change }) => change.entryId),
  ]);
  const moved = new Map(
    approved.flatMap(({ change, decision }) => {
      const path = decision.destinationPath ?? change.destinationPath;
      return change.kind === "move" &&
        path &&
        levelsAt(root, path).length === path.length + 1
        ? [[change.entryId, path] as const]
        : [];
    }),
  );
  const updatedEntry = (entry: Entry): Entry | undefined => {
    const matching = changes.filter(
      ({ change }) => change.entryId === entry.id,
    );
    if (matching.length === 0) return entry;
    const accepted = approved.filter(
      ({ change }) => change.entryId === entry.id,
    );
    const removal = accepted.find(({ change }) => change.kind === "remove");
    if (removal) {
      const { name, date } = approvedBy(removal.decision);
      return {
        ...entry,
        waitingChanges: undefined,
        changeWaiting: false,
        approver: approvedBy(removal.decision),
        changedAt: removal.decision.recordedBy?.at ?? approver.isoDate,
        removed: { name, date },
      };
    }
    if (
      entry.proposed &&
      matching.every(
        ({ change }) => decisionFor(change, decisions)?.kind === "declined",
      )
    )
      return undefined;
    const originalWaiting = entry.waitingChanges ?? 0;
    const resolved = matching.filter(
      ({ change }) => decisionFor(change, decisions) || change.stale,
    ).length;
    const waitingChanges = Math.max(0, originalWaiting - resolved);
    const body = accepted.reduce((body, { change, decision }) => {
      const draftBody = savedDraftBody?.(body, change, decision);
      if (draftBody !== undefined) return draftBody;
      const after = decision.after ?? change.after;
      return change.kind === "rule" || change.kind === "new"
        ? after
        : change.kind === "edit"
          ? body.replace(change.before, after)
          : body;
    }, entry.body);
    const rename = accepted.findLast(({ change }) => change.kind === "rename");
    const name = rename
      ? (rename.decision.name ?? rename.change.after)
      : entry.name;
    const renamedSlug = rename && slug(name).replace(/^-|-$/gu, "");
    const latestApproval = accepted.reduce<Decision | undefined>(
      (latest, { decision }) =>
        !latest ||
        (decision.recordedBy?.at ?? "") >= (latest.recordedBy?.at ?? "")
          ? decision
          : latest,
      undefined,
    );
    const destination = moved.get(entry.id);
    return {
      ...entry,
      name,
      ...(renamedSlug && { slug: renamedSlug }),
      ...(entry.canonicalPath && destination && { canonicalPath: destination }),
      body,
      waitingChanges,
      changeWaiting: entry.waitingChanges
        ? waitingChanges > 0
        : entry.changeWaiting,
      ...(accepted.some(({ change }) => change.kind === "rule") && {
        proposed: false,
      }),
      ...(accepted.some(({ change }) => change.kind === "new") && {
        proposed: false,
      }),
      ...(latestApproval && {
        approver: approvedBy(latestApproval),
        changedAt: latestApproval.recordedBy?.at ?? approver.isoDate,
        markedUpToDateBy: undefined,
        fresh: true,
      }),
    };
  };
  const visit = (folder: Folder, path: readonly string[] = []): Folder => {
    const entries = folder.entries
      .filter(({ id, canonicalPath }) => !moved.has(id) || canonicalPath)
      .flatMap((item) => updatedEntry(item) ?? []);
    for (const [id, destination] of moved) {
      if (
        destination.length !== path.length ||
        !destination.every((segment, index) => segment === path[index])
      )
        continue;
      const source = original.find((entry) => entry.id === id);
      const entry = source && updatedEntry(source);
      if (entry) entries.push({ ...entry, canonicalPath: undefined });
    }
    for (const { change, proposal, decision } of approved) {
      if (
        change.kind === "new" &&
        folder.id === proposal.folder &&
        !original.some(({ id }) => id === change.entryId)
      ) {
        entries.push({
          id: change.entryId,
          name: change.name ?? proposal.title,
          summary: (change.summary ?? change.after).slice(0, 120),
          body: decision.after ?? change.after,
          approver: approvedBy(decision),
          changedAt: decision.recordedBy?.at ?? approver.isoDate,
          fresh: true,
          dailyReads: days(change.entryId, 0),
        });
      }
    }
    return {
      ...folder,
      entries,
      folders: folder.folders.map((child) => visit(child, [...path, child.id])),
    };
  };
  const projected = visit(root);
  const entryIdFor = linkedEntryIds(
    projected,
    entriesIn(projected).filter(({ id }) => !removed.has(id)),
  );
  function projectLinks(folder: Folder): Folder {
    return {
      ...folder,
      entries: folder.entries.map((entry) => {
        const linksTo = linksIn(entry.body, entryIdFor);
        return {
          ...entry,
          linksTo,
          flag: linksTo.some(({ entryId }) => !entryId)
            ? "broken-links"
            : entry.flag === "broken-links"
              ? undefined
              : entry.flag,
        };
      }),
      folders: folder.folders.map(projectLinks),
    };
  }
  return projectLinks(projected);
}

// Stock records get the same fixture address before any copy action.
for (const { id } of world.spaces) {
  for (const entry of entriesIn(spaceKnowledgeRoot(id))) {
    if (!entry.removed && !entry.proposed) allocateAlias(id, entry.id);
  }
}
