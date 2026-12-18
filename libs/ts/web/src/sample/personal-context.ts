import { agent, world } from "@lorebay/ui/story-data";
import type { PersonalContextProps } from "../views/spaces/knowledge/personal-context/personal-context-panel";
import type {
  PersonalContextAccess,
  PersonalContextDocument,
  PersonalContextRemoval,
  PersonalContextWriter,
} from "../views/spaces/knowledge/personal-context/personal-context-model";
import { requiredFixture } from "./required-fixture";

const spaceName = "Crew launch";
const now = Date.parse("2026-11-25T15:30:00Z");
const disclosure =
  "Tools that post only to you in this space receive this text automatically, including tools already connected. Review or disconnect them in My agents. Each tool's own data terms apply. Anyone with database access can read the stored text.";
const changedText =
  "Your Personal context changed. Read it again before continuing.";
const withheld = "[secret removed by Lorebay]";

const reader = { id: "elena", name: world.me.name };
const person: PersonalContextWriter = { kind: "person", ...reader };

function writerFor(name: string): PersonalContextWriter {
  const record = requiredFixture(agent(name), `agent ${name}`);
  return {
    kind: "agent",
    id: record.id,
    name: record.name,
    vendor: { code: record.harness, name: record.vendor },
  };
}

const savedText = [
  "Keep replies to three bullets, then the numbers.",
  "Quote prices in euros, without cents.",
  "Call the field app “Crew”, never “the scheduler”.",
  "",
  "I review anything about partner pricing before it goes out.",
  "Meeting notes: decisions first, then who does what.",
].join("\n");
const otherToolText = savedText.replace(
  "without cents",
  "with cents on invoices",
);

const worstLine =
  "Antworten immer zweisprachig: Schadensersatzansprüche und Rückerstattungsbedingungen zuerst 🧾, then the summary. https://rowanfield.example/handbook/partner-refunds/outside-the-eu/before-the-holiday-cutoff/approval-thresholds";
const worstText = Array.from(
  Array.from({ length: 12 }, () => worstLine).join("\n"),
)
  .slice(0, 2000)
  .join("");

function documentFor(state: string): PersonalContextDocument {
  const empty = state.endsWith("empty");
  const worst = state === "worst";
  return {
    revision: "r-1",
    text: empty ? null : worst ? worstText : savedText,
    writer: empty
      ? null
      : state === "approved" || worst
        ? writerFor("quill")
        : person,
    approvedBy: worst
      ? { id: "aleksandra", name: world.worstCase.long.name }
      : state === "approved"
        ? reader
        : null,
    updatedAt: empty ? null : "2026-11-25T13:30:00Z",
    disclosure,
  };
}

function accessFor(state: string): PersonalContextAccess {
  if (state.startsWith("viewer"))
    return {
      kind: "read",
      reason: `Viewer in ${spaceName} · set by ${spaceName}. You can only read Personal context.`,
    };
  if (state.startsWith("archived"))
    return { kind: "clear", reason: "This space is read-only." };
  return { kind: "write" };
}

/** One person's text in Crew launch, held in memory by the rules the server applies. */
export function samplePersonalContext(state: string): PersonalContextProps {
  let document = documentFor(state);
  let revisions = 1;
  let reads = 0;

  function keep(text: string | null, writer = person) {
    revisions += 1;
    document = {
      ...document,
      revision: `r-${String(revisions)}`,
      text,
      writer: text === null ? null : writer,
      approvedBy: null,
      updatedAt: text === null ? null : new Date(now).toISOString(),
    };
  }
  // Another tool saves once, just before this person's first write.
  let interrupted = state !== "changed";
  function outdated(revision: string) {
    if (!interrupted) {
      interrupted = true;
      keep(otherToolText, writerFor("quill"));
    }
    return revision !== document.revision;
  }
  const changed = {
    ok: false,
    code: "knowledge.context_changed",
    detail: changedText,
  } as const;

  return {
    sessionKey: reader.id,
    access: accessFor(state),
    now,
    source: {
      read: () => {
        reads += 1;
        if (state === "loading") return new Promise(() => undefined);
        return state === "offline" || (state === "unreachable" && reads === 1)
          ? Promise.reject(new TypeError("Failed to fetch"))
          : Promise.resolve({ ok: true, value: document });
      },
      save: ({ revision, text }) => {
        if (outdated(revision)) return Promise.resolve(changed);
        const removed: PersonalContextRemoval[] = [];
        const kept = text
          .split("\n")
          .map((line, index) => {
            const clean = line.replace(/(password:\s*)\S+/iu, `$1${withheld}`);
            if (clean !== line)
              removed.push({
                field: "text",
                kind: "secret",
                count: 1,
                line: index + 1,
              });
            return clean;
          })
          .join("\n");
        keep(kept);
        return Promise.resolve({ ok: true, value: { removed } });
      },
      previewDelete: ({ revision }) =>
        Promise.resolve(
          outdated(revision)
            ? changed
            : {
                ok: true,
                value: {
                  effect: `Delete your Personal context and discard any pending proposal in ${spaceName}? Changes already sent to Knowledge stay there.`,
                },
              },
        ),
      delete: ({ revision }) => {
        if (outdated(revision)) return Promise.resolve(changed);
        keep(null);
        return Promise.resolve({ ok: true, value: undefined });
      },
      approve: () => Promise.resolve({ ok: true, value: undefined }),
      decline: () => Promise.resolve({ ok: true, value: undefined }),
      previewShare: ({ path, summary }) =>
        Promise.resolve({
          ok: true,
          value: {
            name: path,
            path,
            summary,
            body: "",
            audience: "",
            removed: [],
          },
        }),
      share: () => Promise.resolve({ ok: true, value: undefined }),
    },
  };
}
