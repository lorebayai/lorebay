import { agent, world } from "@lorebay/ui/story-data";
import {
  textIn,
  type PersonalContextAccess,
  type PersonalContextAgent,
  type PersonalContextDocument,
  type PersonalContextRemoval,
  type PersonalContextWriter,
} from "../views/spaces/knowledge/personal-context/personal-context-model";
import type { PersonalContextProps } from "../views/spaces/knowledge/personal-context/personal-context-panel";
import { requiredFixture } from "./required-fixture";

const spaceName = "Crew launch";
const now = Date.parse("2026-11-25T15:30:00Z");
const disclosure =
  "Tools that post only to you in this space receive this text automatically, including tools already connected. Review or disconnect them in My agents. Each tool's own data terms apply. Anyone with database access can read the stored text.";
const changedText =
  "Your Personal context changed. Read it again before continuing.";
const proposalChangedText = "That suggestion is no longer waiting.";
const withheld = "[secret removed by Lorebay]";

const reader = { id: "elena", name: world.me.name };
const person: PersonalContextWriter = { kind: "person", ...reader };

function agentFor(name: string): PersonalContextAgent {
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

const suggestedText = [
  "Keep replies to three bullets, then the numbers.",
  "Quote prices in euros, including cents.",
  "Call the field app “Crew” in internal notes, never “the scheduler”.",
  "",
  "Flag renewals 30 days ahead.",
  "I review anything about partner pricing before it goes out.",
].join("\n");

const otherToolText = savedText.replace(
  "without cents",
  "with cents on invoices",
);

const worstLine =
  "Antworten immer zweisprachig: Schadensersatzansprüche und Rückerstattungsbedingungen zuerst (€), then the summary. https://rowanfield.example/handbook/partner-refunds/outside-the-eu/before-the-holiday-cutoff/approval-thresholds";
const worstText = Array.from(
  Array.from({ length: 12 }, () => worstLine).join("\n"),
)
  .slice(0, 2000)
  .join("");

const worstSuggestion = Array.from(
  Array.from({ length: 12 }, (_, index) =>
    index === 1
      ? worstLine.replace("zuerst", "unbedingt vorab")
      : index === 3
        ? worstLine.replace("approval-thresholds", "escalations-and-approvals")
        : index === 5
          ? `${worstLine} — Bitte Freigabe durch Rechtsabteilung einholen.`
          : worstLine,
  ).join("\n"),
)
  .slice(0, 2000)
  .join("");

function documentFor(state: string): PersonalContextDocument {
  const empty = state.endsWith("empty");
  const worst = state.startsWith("worst");
  const hasSuggestion = state.includes("suggestion");
  return {
    revision: "r-1",
    text: empty ? null : worst ? worstText : savedText,
    ...(hasSuggestion && {
      proposal: {
        id: "p-1",
        text: worst ? worstSuggestion : suggestedText,
        writer: agentFor("harbor"),
        createdAt: "2026-11-25T15:10:00Z",
      },
    }),
    writer: empty
      ? null
      : state === "approved" || worst
        ? agentFor("quill")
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

function stripSecrets(text: string, field: "text" | "summary") {
  const removed: PersonalContextRemoval[] = [];
  const cleanText = text
    .split("\n")
    .map((line, index) => {
      const clean = line.replace(/(password:\s*)\S+/iu, `$1${withheld}`);
      if (clean !== line)
        removed.push({ field, kind: "secret", count: 1, line: index + 1 });
      return clean;
    })
    .join("\n");
  return { text: cleanText, removed };
}

function entryNameFor(path: string) {
  const last = path.split("/").filter(Boolean).at(-1) ?? path;
  const spaced = last.replace(/[-_]+/gu, " ").trim();
  const initial = spaced.charAt(0);
  return initial ? initial.toUpperCase() + spaced.slice(1) : "Proposed entry";
}

/** One person's text in Crew launch, held in memory by the rules the server applies. */
export function samplePersonalContext(state: string): PersonalContextProps {
  let document = documentFor(state);
  let revisions = 1;
  let reads = 0;

  function keep(
    text: string | null,
    writer = person,
    approvedBy: { id: string; name: string } | null = null,
  ) {
    revisions += 1;
    document = {
      ...document,
      revision: `r-${String(revisions)}`,
      text,
      proposal: undefined,
      writer: text === null ? null : writer,
      approvedBy,
      updatedAt: text === null ? null : new Date(now).toISOString(),
    };
  }
  // Another tool saves once, just before this person's first write.
  let interrupted = !state.startsWith("changed");
  function outdated(revision: string) {
    if (!interrupted) {
      interrupted = true;
      keep(otherToolText, agentFor("quill"));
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
        const clean = stripSecrets(text, "text");
        keep(clean.text);
        return Promise.resolve({ ok: true, value: { removed: clean.removed } });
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
      approve: ({ revision, proposal: id }) => {
        if (outdated(revision)) return Promise.resolve(changed);
        const proposal = document.proposal;
        if (!proposal || proposal.id !== id) {
          return Promise.resolve({
            ok: false,
            code: "not_found.generic",
            detail: proposalChangedText,
          });
        }
        keep(proposal.text, proposal.writer, reader);
        return Promise.resolve({ ok: true, value: undefined });
      },
      decline: ({ revision, proposal: id }) => {
        if (outdated(revision)) return Promise.resolve(changed);
        const proposal = document.proposal;
        if (!proposal || proposal.id !== id) {
          return Promise.resolve({
            ok: false,
            code: "not_found.generic",
            detail: proposalChangedText,
          });
        }
        document = {
          ...document,
          proposal: undefined,
        };
        return Promise.resolve({ ok: true, value: undefined });
      },
      previewShare: ({ revision, firstLine, lastLine, path, summary }) => {
        if (outdated(revision)) return Promise.resolve(changed);
        const normalizedPath = path.trim();
        if (normalizedPath.toLowerCase() === "pricing/discounts") {
          return Promise.resolve({
            ok: false,
            code: "knowledge.path_taken",
            detail: `An entry already holds ${normalizedPath}. Choose another path.`,
            fields: {
              path: `An entry already holds ${normalizedPath}. Choose another path.`,
            },
          });
        }
        const cleanSummary = stripSecrets(summary.trim(), "summary");
        return Promise.resolve({
          ok: true,
          value: {
            name: entryNameFor(normalizedPath),
            path: normalizedPath,
            summary: cleanSummary.text,
            body: textIn(document.text ?? "", firstLine, lastLine),
            audience: `Your party and people who can decide the change can review it when you send it. Everyone in ${spaceName} can read it after approval.`,
            removed: cleanSummary.removed,
          },
        });
      },
      share: ({ revision }) => {
        if (state === "unanswered")
          return Promise.reject(new Error("No answer"));
        if (state === "dropped")
          return Promise.reject(new TypeError("Failed to fetch"));
        if (outdated(revision)) return Promise.resolve(changed);
        return Promise.resolve({ ok: true, value: undefined });
      },
    },
  };
}
