import { person } from "@lorebay/ui/story-data";
import type { GoalText } from "../api/decision-review";

/** Goal words a person set, as the server sends them. */
export function quotedWords(quoted: string, name: string): GoalText {
  const by = person(name);
  return {
    parts: [{ quoted, by: { id: by?.id ?? name, name: by?.name ?? name } }],
  };
}

export const wordsOf = ({ parts }: GoalText) =>
  parts
    .map((part) => ("quoted" in part ? part.quoted : part.inferred))
    .join(" ");
