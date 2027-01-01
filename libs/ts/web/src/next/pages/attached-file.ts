/** Whether a Knowledge path has the shape of an entry's or a proposal's file address. */
export function isKnowledgeFile(segments: readonly string[]): boolean {
  return (
    segments.length > 2 &&
    segments.at(-2) === "files" &&
    segments.every((segment) => !segment.includes("/"))
  );
}
