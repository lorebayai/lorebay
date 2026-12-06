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
  const version = query.getAll("v");
  const compare = query.getAll("compare");
  if (
    version.length > 1 ||
    compare.length > 1 ||
    (version.length && compare.length)
  )
    return;
  if (compare.length) {
    const parts = /^([1-9]\d*)\.\.([1-9]\d*)$/u.exec(compare[0] ?? "");
    const first = Number(parts?.[1]);
    const last = Number(parts?.[2]);
    if (
      first === last ||
      ![first, last].every((number) =>
        versions.some((copy) => copy.number === number && !copy.deleted),
      )
    )
      return;
    return { compare: [first, last] };
  }
  if (version.length) {
    const number = Number(version[0]);
    if (
      !/^[1-9]\d*$/u.test(version[0] ?? "") ||
      !versions.some((copy) => copy.number === number)
    )
      return;
    return { version: number };
  }
  return {};
}
