import { person } from "@lorebay/ui/story-data";
import type { GoalText } from "../api/decision-review";
import { requiredFixture } from "./required-fixture";

/** Goal words a person set, as the server sends them. */
export function quotedWords(quoted: string, name: string): GoalText {
  const by = requiredFixture(person(name), name);
  return { parts: [{ quoted, by: { id: by.id, name: by.name } }] };
}

export const wordsOf = ({ parts }: GoalText) =>
  parts
    .map((part) => ("quoted" in part ? part.quoted : part.inferred))
    .join(" ");

/** A claimed confirmation's checks, with the wording and evidence the server's tests record. */
export const claimedChecks = [
  {
    key: "C-1",
    wording: quotedWords("The release is usable", "Elena Ortiz"),
    evidence: ["https://ci.example.com/runs/1"],
    source: "Quill (Codex) for Priya Nair",
  },
  {
    key: "C-2",
    wording: {
      parts: [
        ...quotedWords("It is documented", "Elena Ortiz").parts,
        { inferred: "with a page for every command" },
      ],
    },
    evidence: ["Every command has a page · attached by Priya Nair · Nov 24"],
    source: "Priya Nair",
  },
];
