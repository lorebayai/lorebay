import { fileSelection } from "../api/files";
import { routePath } from "../routes";
import { world } from "@lorebay/ui/story-data";

export function sampleFileAddress({
  space,
  directory,
  name,
}: (typeof world.files)[number]) {
  return routePath("file", {
    namespace: world.org.slug,
    space,
    path: `${directory}/${name}`,
  });
}

import type {
  FileAddress,
  FileCopy,
} from "../views/spaces/files/file-view/file-record";

export function resolveFileSelection(
  query: URLSearchParams,
  versions: readonly Pick<FileCopy, "number" | "deleted">[],
): Omit<FileAddress, "record"> | undefined {
  const selection = fileSelection(query);
  if (!selection) return;
  if (selection.compare) {
    const [from, to] = selection.compare.split("..");
    const first = Number(from);
    const last = Number(to);
    if (
      [first, last].every((number) =>
        versions.some((copy) => copy.number === number),
      )
    )
      return { compare: [first, last] };
    return;
  }
  if (!selection.v) return {};
  const version = Number(selection.v);
  if (versions.some((copy) => copy.number === version)) return { version };
}
