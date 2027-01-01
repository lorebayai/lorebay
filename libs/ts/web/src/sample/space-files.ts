import { routePath } from "../routes";
import { requiredFixture } from "./required-fixture";
import type {
  FileCopy,
  FileViewRecord,
} from "../views/spaces/files/file-view/file-record";
import type { LinkCardRecord } from "../views/spaces/files/link-card/link-card-view";
import { agent, person, world } from "@lorebay/ui/story-data";
import { goalSample } from "./goal";
import { goalAddress } from "./space-goals";
import { taskAddress } from "./task-address";
import { downloadableText, recordsFor } from "./task-files";
import { taskSample } from "./task";
import { sampleFileAddress } from "./file-address";

const crew = requiredFixture(
  world.spaces.find(({ id }) => id === "crew"),
  "Crew launch",
);
export const crewAddress = routePath("space", {
  namespace: world.org.slug,
  space: crew.id,
});
const harbor = requiredFixture(agent("Harbor"), "Harbor");
const logoFile = requiredFixture(
  world.files.find(({ id }) => id === "rowanfield-logo"),
  "Rowanfield logo",
);
const previewFile = requiredFixture(
  world.files.find(({ id }) => id === "crew-launch-preview"),
  "Crew launch preview",
);
const goal = {
  id: "gid-crew-launch",
  title: crew.name,
  href: goalAddress(crew.id, "G-1"),
};
const task = {
  title: "Crew FAQ and emails",
  key: "T-19",
  sponsor: harbor.sponsor,
  href: taskAddress({ space: crew.id, key: "T-19" }),
  reviewHref: taskAddress({ space: crew.id, key: "T-19" }) + "?view=review",
};
const taskPreview = {
  title: "Crew launch preview",
  key: "T-29",
  sponsor: harbor.sponsor,
  href: taskAddress({ space: crew.id, key: "T-29" }),
};
const previewSource = "Rowanfield · Crew launch preview\n";
const hiddenMessage =
  "Internal review copy. Check answers 4 and 9 against the plan sheet before support uses them.";

export function fileHref(name: string, taskKey: string) {
  return routePath("file", {
    namespace: world.org.slug,
    space: crew.id,
    path: `${taskKey}/${name}`,
  });
}

export function linkRecord(reported: boolean): LinkCardRecord {
  return {
    id: "crew-plan-sheet",
    recordHref: fileHref("crew-plan-sheet", "T-19"),
    version: 1,
    title: "Crew plan sheet",
    href: "https://docs.google.com/document/",
    host: "docs.google.com",
    source: "Google Docs",
    kind: "document",
    author: harbor,
    sponsor: harbor.sponsor,
    date: "Nov 24",
    summary: "The FAQ and both launch emails match the Crew plan sheet.",
    live: reported,
    status: "Available",
    statusAt: "2026-11-16T16:15:00Z",
    statusExact: "Nov 16, 2026, 4:15 PM",
    statusStale: true,
    recordedAt: "Nov 24, 2026, 10:31 AM",
    copyDate: "Nov 24",
    copyAt: "Nov 24, 2026, 10:30 AM",
    statusAge: "9 days ago",
    access: "Audience unknown",
    accessKind: "unknown",
    check: {
      title: "Plan limits match the shipped plan sheet",
      href: goal.href,
    },
    task,
    sampleCopy: [
      "Crew includes up to 25 users.",
      "Phone support comes with Fleet.",
    ],
    reporters: reported
      ? [
          { id: "priya", name: "Priya Nair" },
          { id: "dana", name: "Dana Brooks" },
        ]
      : [],
    reportedOn: reported ? "Nov 23, Nov 24" : undefined,
  };
}

export function stagedLinkRecord(state: string): LinkCardRecord {
  const link = linkRecord(
    state === "link-reported" ||
      state === "link-reported-reader" ||
      state === "link-long-reported",
  );
  switch (state) {
    case "link-empty":
      return {
        ...link,
        title: "Crew reference",
        source: "",
        kind: "",
        summary: "",
        sponsor: "",
        date: "",
        status: "",
        access: "",
        task: { title: "", key: "", href: "" },
        check: undefined,
        recordedAt: undefined,
        copyAt: undefined,
        statusExact: undefined,
        sampleCopy: [],
      };
    case "link-summary":
      return {
        ...link,
        sampleCopy: [],
        copyAt: undefined,
        copyDate: undefined,
      };
    case "link-long":
    case "link-long-reported":
      return {
        ...link,
        title:
          "Crew plan sheet — usage limits, team access, and support handoff",
        sampleCopy: [
          ...link.sampleCopy,
          ...downloadableText(
            requiredFixture(recordsFor("review", false)[0], "Crew FAQ"),
          )
            .split("\n")
            .filter(Boolean)
            .slice(0, 28),
        ],
      };
    case "link-reported-reader":
      return {
        ...link,
        reportedOn: "Nov 23, Nov 24, today",
        reporters: [
          ...link.reporters,
          { id: world.me.personal, name: world.me.name },
        ],
      };
    default:
      return link;
  }
}

export function fileFixtures(state: string): FileViewRecord[] {
  const { checks } = goalSample("default");
  const verified = taskSample(
    "review",
    false,

    false,
    false,
    [],
  ).tested;
  const attach = state === "attached" || state === "remove-attachment";
  const picture = state === "not-scanned" || state === "compare-picture";
  const sparsePreview = state === "no-preview-minimum";
  const fullPreview = state === "no-preview-full";
  const unsupported = state === "no-preview" || sparsePreview || fullPreview;
  const hidden = state === "hidden";
  const declined = state === "declined";
  const longWords =
    "-Internationalisierungskonfigurationsdokumentationsrichtlinie-مراجعة-Συμβάσεις.";
  const documents = recordsFor("review", false)
    .filter(({ document }) => document !== undefined)
    .map((file, index): FileViewRecord => {
      const doc = requiredFixture(file.document, file.title);
      const versions = (index < 3 ? [2, 1] : [1]).map((number): FileCopy => {
        const source =
          downloadableText({ ...file, version: number }) +
          (hidden && index === 0 ? `\n<!-- ${hiddenMessage} -->\n` : "");
        return {
          number,
          basis: number,
          date: number === 1 && index < 3 ? "Nov 20" : "Nov 24",
          size: `${(new TextEncoder().encode(source).length / 1024).toFixed(1)} KB`,
          source,
          author: harbor,
          state: declined ? "declined" : undefined,
          verdict:
            index < 3 && !declined
              ? number === 2
                ? "to review"
                : "returned"
              : undefined,
          result: index < 3 && !declined ? number : undefined,
          checkIds: index < 3 && number === 2 ? ["C-1", "C-3"] : undefined,
          verified: index < 3 && number === 2 ? verified : undefined,
        };
      });
      const filename =
        state === "worst-case" ? doc.name.replace(".", longWords) : doc.name;
      return {
        id: doc.id,
        title: doc.title,
        filename,
        href: fileHref(doc.name, task.key),
        kind: doc.name.endsWith(".csv")
          ? "CSV"
          : doc.name.endsWith(".txt")
            ? "Text"
            : "Markdown",
        kindCode: doc.name.endsWith(".csv")
          ? "csv"
          : doc.name.endsWith(".txt")
            ? "plain_text"
            : "markdown",
        detail:
          doc.pages.length === 1
            ? "1 page"
            : `${String(doc.pages.length)} pages`,
        role: index < 3 ? undefined : "Supporting",
        document: doc,
        task,
        goal,
        versions,
        checks:
          index < 3
            ? checks.filter(({ id }) => id === "C-1" || id === "C-3")
            : [],
        live:
          index < 3
            ? {
                title: "Crew FAQ and emails · Chapter 2",
                href: task.href + "/live?at=2",
                question:
                  "Check answers 4 and 9 against the plan sheet before support uses them.",
              }
            : undefined,
        related: doc.name.endsWith(".md")
          ? {
              title: "Help center introduction also made a Markdown file",
              href: taskAddress({ space: crew.id, key: "T-64" }),
            }
          : undefined,
        hiddenText: hidden && index === 0 ? hiddenMessage : undefined,
        preview: state === "preparing" && index === 0 ? "preparing" : undefined,
        description: file.summary,
        earlierNote:
          "Priya returned v1 · The FAQ still has the old user limit and phone support.",
      };
    });
  if (attach) {
    return [
      {
        id: logoFile.id,
        title: "Rowanfield logo",
        filename: logoFile.name,
        kind: "Image",
        detail: "512 × 512",
        href: sampleFileAddress(logoFile),
        attached: true,
        attachedTo: { kind: "check", title: goal.title, href: goal.href },
        task,
        goal,
        versions: [
          {
            number: 1,
            basis: 1,
            date: "Nov 2",
            size: "48 KB",
            author: { name: "Alex Novak" },
            picture: {
              name: "Rowanfield",
              letter: "R",
              title: "Rowanfield logo",
              detail: "Rowanfield logo, 512 by 512 pixels",
            },
          },
        ],
        scanReason:
          "Lorebay doesn’t extract text from images, so it can’t check them for secrets.",
        checks: checks.filter(({ id }) => id === "C-2"),
      },
      ...documents,
    ];
  }
  if (picture) {
    return [
      {
        id: "crew-launch-cover",
        title: "Crew launch cover",
        filename: "crew-launch-cover.png",
        kind: "Image",
        detail: "1,200 × 675",
        href: fileHref("crew-launch-cover.png", task.key),
        task,
        goal,
        versions: [2, 1].map((number) => ({
          number,
          basis: number,
          date: number === 2 ? "Nov 24" : "Nov 20",
          size: "84 KB",
          author: harbor,
          checkIds: number === 2 ? ["C-2"] : undefined,
          picture: {
            name: "Rowanfield",
            title: "One board for your whole crew",
            description:
              number === 2
                ? "One board for your whole crew. 25 users · Help by email."
                : "One board for your whole crew. 20 users · Help by phone and email.",
            detail:
              number === 2
                ? "25 users · Help by email"
                : "20 users · Help by phone and email",
          },
        })),
        scanReason:
          "Lorebay doesn’t extract text from images, so it can’t check them for secrets.",
        checks: checks.filter(({ id }) => id === "C-2"),
      },
      ...documents,
    ];
  }
  if (unsupported) {
    const copy: FileCopy = {
      number: 1,
      basis: 1,
      date: "Nov 24",
      size: sparsePreview
        ? ""
        : `${String(new TextEncoder().encode(previewSource).byteLength)} B`,
      author: harbor,
      source: previewSource,
    };
    return [
      {
        id: previewFile.id,
        title: taskPreview.title,
        filename: fullPreview
          ? "crew-launch-preview-for-the-customer-success-and-implementation-teams.key"
          : previewFile.name,
        kind: "Presentation",
        kindCode: "slides",
        detail: "KEY",
        href: sampleFileAddress(previewFile),
        task: sparsePreview ? undefined : taskPreview,
        goal: sparsePreview ? undefined : goal,
        role: fullPreview ? "Supporting" : undefined,
        description: fullPreview
          ? "The slides cover what changes for the customer success team at launch, who handles the first handoff, and where to find the rollout calendar."
          : undefined,
        versions: fullPreview
          ? [4, 3, 2, 1].map((number) => ({
              ...copy,
              number,
              basis: number,
              date: `Nov ${String(20 + number)}`,
            }))
          : [copy],
        scanReason: sparsePreview
          ? undefined
          : "Lorebay doesn’t extract text from this file, so it can’t check it for secrets.",
      },
      ...documents,
    ];
  }
  return documents;
}

export function addressedSampleFile(
  file: (typeof world.files)[number],

  href: string,
  task?: FileViewRecord["task"],
): FileViewRecord {
  const rich =
    file.id === logoFile.id
      ? fileFixtures("attached").find(({ id }) => id === file.id)
      : file.id === previewFile.id
        ? fileFixtures("no-preview").find(({ id }) => id === file.id)
        : undefined;
  const author = agent(file.by);
  const copy = rich?.versions[0];
  return {
    ...rich,
    id: file.id,
    href,
    title: rich?.title ?? file.name,
    filename: file.name,
    kind: rich?.kind ?? file.kind,
    task,
    attached: !file.directory.startsWith("files/"),
    preview: copy?.picture ? undefined : "unsupported",
    versions: [
      {
        ...copy,
        number: copy?.number ?? 1,
        basis: copy?.basis ?? 1,
        date: copy?.date ?? file.age,
        size: file.size,
        author: {
          name: file.by,
          ...(author
            ? { agent: true, tint: author.tint, harness: author.harness }
            : {}),
        },
        source: undefined,
      },
    ],
  };
}

export function readOnlyFileRecordsWithComments(targetHref: string) {
  const priya = requiredFixture(person("priya"), "Priya Nair");
  return fileFixtures("read-only").map((record) =>
    record.href === targetHref
      ? {
          ...record,
          comments: [
            {
              id: "review-note",
              author: { id: priya.id, name: priya.name },
              age: "yesterday",
              dateTime: "2026-11-24T12:00:00Z",
              text: "Support approved this copy yesterday.",
            },
          ],
        }
      : record,
  );
}
