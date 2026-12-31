import { taskFileMedia, world } from "@lorebay/ui/story-data";
import {
  docs,
  faq,
  fleetEmail,
  launchEmail,
  linkCheck,
  planCheck,
} from "./task-documents";
import type { Block, Doc, Text } from "@lorebay/ui/result-reader";
import {
  atVersion,
  type FileRecord,
} from "../views/spaces/tasks/task-page/files-model";

export const fileStates = {
  review: "Version 2 for review",
  first: "First version",
  returned: "Returned",
  accepted: "Accepted",
  many: "Many files",
  mixed: "Mixed file kinds",
  none: "No files",
  panel: "In the Tasks panel",
  "person-added": "A file added by a person",
};

export type FileState = keyof typeof fileStates;
const reviewScope = { spaceId: "crew", taskId: "T-19" };
export function fromDoc(
  doc: Doc,
  file: Omit<FileRecord, "id" | "title" | "filename" | "spaceId" | "taskId">,
  scope: Pick<FileRecord, "spaceId" | "taskId"> = reviewScope,
): FileRecord {
  return {
    ...scope,
    id: doc.id,
    title: doc.title,
    filename: doc.name,
    document: doc,
    ...file,
  };
}

const originals = [
  fromDoc(faq, {
    kind: "document",
    group: "review",
    version: 2,
    place: "a4",
    summary: "Plan table, answers 4 and 9",
    versionOne: "Plan limits and support answers",
  }),
  fromDoc(launchEmail, {
    kind: "email",
    group: "review",
    version: 2,
    place: "gets",
    summary: "User limit changed to 25",
    versionOne: "Announces Crew to teams on Starter",
  }),
  fromDoc(fleetEmail, {
    kind: "email",
    group: "review",
    version: 2,
    place: "gets",
    summary: "Clarifies that Fleet includes phone support",
    versionOne: "Explains Fleet to teams with several crews",
  }),
  fromDoc(planCheck, {
    kind: "sheet",
    group: "support",
    version: 1,
    mark: "Checked",
    summary: "Proof the FAQ and emails match the plan sheet",
  }),
  fromDoc(linkCheck, {
    kind: "document",
    group: "support",
    version: 1,
    summary: "Proof that all four links open",
  }),
  {
    ...reviewScope,
    id: "plan-link",
    kind: "link",
    group: "links",
    title: "Crew plan sheet",
    summary: "Source for user limits and support",
    host: "sheets.rowanfield.example",
    sourceMark: "R",
    url: "https://sheets.rowanfield.example/crew/plan",
    live: true,
    ...(world.people[0] && world.people[1]
      ? {
          cantOpenNotice: `${world.people[0].name} and ${world.people[1].name} can’t open this · reported Nov 23, Nov 24`,
        }
      : {}),
  },
] satisfies [
  FileRecord,
  FileRecord,
  FileRecord,
  FileRecord,
  FileRecord,
  FileRecord,
];

const extraKinds = [
  {
    ...reviewScope,
    id: "deck",
    kind: "deck",
    group: "review",
    version: 2,
    title: "Crew launch deck",
    filename: "crew-launch.odp",
    summary: "Introduces Crew and Fleet to the field team",
  },
  {
    ...reviewScope,
    id: "sheet",
    kind: "sheet",
    group: "support",
    version: 1,
    title: "User limits by plan",
    filename: "user-limits.csv",
    summary: "User limits and support by plan",
  },
  {
    ...reviewScope,
    id: "image",
    kind: "image",
    group: "review",
    version: 2,
    title: "Crew help center portrait",
    filename: "crew-help-center-portrait.webp",
    summary: "Portrait for the help center article",
  },
  {
    ...reviewScope,
    id: "video",
    kind: "video",
    group: "support",
    version: 1,
    title: "Crew schedule walkthrough",
    filename: "crew-walkthrough.webm",
    summary: "How dispatchers share a crew schedule",
  },
  {
    ...reviewScope,
    id: "pdf",
    kind: "pdf",
    group: "review",
    version: 2,
    title: "Crew rollout checklist",
    filename: "crew-rollout-checklist.pdf",
    summary: "Publishing checks for support and marketing",
    hiddenRun: {
      label: "1 hidden text run on page 1",
      words: "Internal review note",
    },
  },
  {
    ...reviewScope,
    id: "archive",
    kind: "archive",
    group: "support",
    version: 1,
    title: "Launch artwork bundle",
    filename: "launch-artwork.zip",
    summary: "Artwork for the launch emails",
    preview: "none",
  },
  {
    ...reviewScope,
    id: "scanning",
    kind: "document",
    group: "support",
    version: 1,
    title: "Support call transcript",
    filename: "support-call.txt",
    summary: "Notes from the support rehearsal",
    preview: "scanning",
  },
  {
    ...reviewScope,
    id: "draft",
    kind: "document",
    group: "support",
    title: "Help center article",
    filename: "help-center-article.md",
    summary: "When to choose Crew",
    draft: true,
  },
] satisfies FileRecord[];

const regions = [
  "Northeast",
  "Northwest",
  "Midwest",
  "South",
  "West",
  "Canada",
];
const many: FileRecord[] = [
  ...regions.flatMap((region, index): FileRecord[] => [
    {
      ...reviewScope,
      id: `handoff-${String(index)}`,
      kind: "document",
      group: "support",
      version: 1,
      title: `${region} dispatcher handoff for the Crew launch`,
      filename: `crew-launch-dispatcher-handoff-${region.toLowerCase()}.md`,
      summary: "User limit and publishing order",
    },
    {
      ...reviewScope,
      id: `schedule-${String(index)}`,
      kind: "sheet",
      group: "support",
      version: 1,
      title: `${region} schedule for marketing and customer support`,
      filename: `crew-publication-schedule-${region.toLowerCase()}.csv`,
      summary: "When each help center article goes live",
    },
    {
      ...reviewScope,
      id: `notes-${String(index)}`,
      kind: "document",
      group: "support",
      version: 1,
      title: `${region} eligibility notes for Donaudampfschifffahrtsgesellschaft and Ρόουανφιλντ`,
      filename: `crew-launch-eligibility-and-implementation-notes-${region.toLowerCase()}.md`,
      summary: "Who can move from Starter to Crew",
    },
  ]),
  {
    ...reviewScope,
    id: "publish-runbook",
    kind: "document",
    group: "support",
    version: 1,
    title:
      "Crew launch publication checklist for help center, account notices and in-product links",
    filename:
      "crew-launch-publication-checklist-for-help-center-account-notices-and-in-product-links.md",
    summary: "Publishing order for help, emails, and notices",
  },
];

const longTitles: Record<string, string> = {
  faq: "Crew FAQ for Donaudampfschifffahrtsgesellschaft accounts and Ρόουανφιλντ",
  launch:
    "Launch email for monthly Starter accounts moving to Crew midway through a billing cycle",
  fleet:
    "Fleet email for dispatch teams that coordinate work in several regions",
  "plan-link":
    "Crew plan sheet for regional launch, user limits, and phone support",
};

export function recordsFor(
  state: FileState,
  long: boolean,
  scope: Pick<FileRecord, "spaceId" | "taskId"> = reviewScope,
): FileRecord[] {
  const files: readonly FileRecord[] =
    state === "none"
      ? []
      : state === "first"
        ? [atVersion(originals[0], 1)]
        : state === "many"
          ? [...originals.slice(0, -1), ...many, originals[5]]
          : state === "mixed"
            ? [...originals.slice(0, -1), ...extraKinds, originals[5]]
            : originals;
  const placed =
    state === "returned"
      ? files.map((file) =>
          file.id === "faq" ? { ...file, place: "a9" } : file,
        )
      : files;
  const scoped = placed.map((file) => ({
    ...file,
    ...scope,
    ...(state === "person-added" && file.id === linkCheck.id
      ? { addedBy: world.me.name, summary: "" }
      : {}),
  }));
  return long
    ? scoped.map((file) => ({
        ...file,
        title: longTitles[file.id] ?? file.title,
        filename: file.filename?.replace(
          /\.(?=[^.]+$)/,
          "-final-for-customer-support-and-marketing.",
        ),
      }))
    : scoped;
}

function older(text: Text): Text {
  return typeof text === "string"
    ? text
    : text.flatMap((run) =>
        typeof run === "string" ? [run] : run.was ? [run.was] : [],
      );
}

function olderBlock(block: Block): Block {
  switch (block.kind) {
    case "table":
      return { ...block, rows: block.rows.map((row) => row.map(older)) };
    case "list":
      return { ...block, items: block.items.map(older) };
    case "field":
    case "lead":
    case "answer":
    case "text":
      return { ...block, text: older(block.text) };
    default:
      return block;
  }
}

const sampleText: Record<string, readonly string[]> = {
  deck: [
    "Crew includes up to 25 users and email support.",
    "Fleet includes phone support.",
  ],
  pdf: [
    "Confirm the plan table and answers 4 and 9.",
    "Check both launch emails against the plan sheet.",
    "Publish the help center article with the emails.",
  ],
  draft: [
    "Choose Crew when one team needs its own schedule and up to 25 people need access.",
    "Choose Fleet when several teams share a schedule or need phone support.",
  ],
  "publish-runbook": [
    "Confirm the Crew user limit and the phone-support wording.",
    "Publish the help center article before sending the launch emails.",
  ],
  handoff: [
    "Tell dispatchers that Crew includes up to 25 users and support by email.",
    "Send questions about phone support to the Fleet team.",
  ],
  notes: [
    "Teams on Starter can move to Crew if one team uses up to 25 users.",
    "Use Fleet when several teams share a schedule or need phone support.",
  ],
  scanning: [
    "In rehearsal, the support team read answer 4 aloud and checked it against the plan sheet.",
  ],
};

export function readDocument(file: FileRecord, version = file.version): Doc {
  const doc = docs[file.id];
  if (!doc) {
    const sample =
      sampleText[file.id] ?? sampleText[file.id.split("-", 1)[0] ?? file.id];
    const table: Block =
      file.id === "sheet"
        ? {
            id: "table",
            kind: "table",
            head: ["Plan", "Users", "Support"],
            rows: [
              ["Crew", "25", "Email"],
              ["Fleet", "26+", "Email and phone"],
            ],
          }
        : {
            id: "table",
            kind: "table",
            head: ["When", "Work"],
            rows: [
              ["Nov 24", "Review the answer and user limits"],
              ["After review", "Publish the help center article"],
            ],
          };
    return {
      id: file.id,
      name: file.filename ?? file.title,
      title: file.title,
      pages: [
        [
          { id: "title", kind: "title", text: file.title },
          { id: "summary", kind: "lead", text: file.summary },
          ...(file.kind === "sheet" ? [table] : []),
          ...(sample
            ? [
                {
                  id: "contents",
                  kind: "list" as const,
                  items: sample,
                },
              ]
            : []),
        ],
      ],
    };
  }
  if (version === 1 && file.versionOne && file.group === "review") {
    return { ...doc, pages: doc.pages.map((page) => page.map(olderBlock)) };
  }
  return doc;
}

function words(text: Text) {
  return typeof text === "string"
    ? text
    : text
        .map((run) => (typeof run === "string" ? run : (run.now ?? "")))
        .join("");
}

export function documentPlanSeats(doc: Doc) {
  const plans = doc.pages.flat().find(({ id }) => id === "plans");
  if (plans?.kind !== "table") return undefined;
  const users = plans.rows.find(([label]) => label === "Users");
  return users?.slice(1).flatMap((cell, index) => {
    const name = plans.head[index + 1];
    const text = words(cell);
    const limit = text.match(/\d+/)?.[0];
    return name && limit
      ? [
          {
            name,
            users: `${limit}${text.endsWith(" and more") ? "+" : ""} users`,
          },
        ]
      : [];
  });
}

function line(block: Block): string {
  switch (block.kind) {
    case "title":
      return `# ${block.text}`;
    case "heading":
      return `## ${block.text}`;
    case "button":
      return block.text;
    case "answer":
      return `### ${String(block.n)}. ${block.ask}\n\n${words(block.text)}`;
    case "field":
      return `${block.label}: ${words(block.text)}`;
    case "list":
      return block.items.map((item) => `- ${words(item)}`).join("\n");
    case "table":
      return [
        block.head.join(" | "),
        block.head.map(() => "---").join(" | "),
        ...block.rows.map((row) => row.map(words).join(" | ")),
      ].join("\n");
    default:
      return words(block.text);
  }
}

export function downloadableText(file: FileRecord) {
  const blocks = readDocument(file).pages.flat();
  if (file.kind === "sheet") {
    const table = blocks.find((block) => block.kind === "table");
    if (table)
      return [table.head, ...table.rows.map((row) => row.map(words))]
        .map((row) =>
          row.map((cell) => `"${cell.replaceAll('"', '""')}"`).join(","),
        )
        .join("\n");
  }
  const hidden =
    file.hiddenRun && file.kind === "email"
      ? `\n<!-- ${file.hiddenRun.words} -->\n`
      : "";
  return blocks.map(line).join("\n\n") + "\n" + hidden;
}

const { photo, poster, video } = taskFileMedia;
const assetDownloads: Readonly<Record<string, string>> = {
  archive: new URL("./task-assets/launch-artwork.zip", import.meta.url).href,
  deck: new URL("./task-assets/crew-launch.odp", import.meta.url).href,
  pdf: new URL("./task-assets/crew-rollout-checklist.pdf", import.meta.url)
    .href,
  image: photo,
  video,
};

export function withPreview(file: FileRecord): FileRecord {
  const asset =
    file.kind === "image"
      ? {
          url: photo,
          thumbnail: photo,
          alt: "Illustrated portrait for the Crew help center",
        }
      : file.kind === "video"
        ? { url: video, thumbnail: poster }
        : undefined;
  const document =
    file.kind === "link" || asset || file.preview
      ? undefined
      : readDocument(file);
  const downloadUrl = assetDownloads[file.id];
  return {
    ...file,
    asset,
    document,
    download: !file.filename
      ? undefined
      : downloadUrl
        ? { url: downloadUrl }
        : { text: downloadableText(file) },
  };
}
