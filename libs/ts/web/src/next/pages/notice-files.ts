import { notFound } from "next/navigation";
import { z } from "zod";

import { getFile, getGoal, listFiles } from "../../api/objects";
import { call } from "../../server/caller";

type Scope = { namespace: string; space: string };

export async function readCheckFile(
  scope: Scope,
  goalRef: string,
  checkRef: string,
  name: string,
  version?: number,
) {
  const goal = await call(getGoal, { ...scope, goal: goalRef });
  let cursor: string | undefined;
  do {
    const page = await call(listFiles, {
      ...scope,
      goal: goal.key,
      group: "goal",
      limit: 100,
      cursor,
    });
    for (const group of page.items) {
      const check = group.check;
      if (
        group.goal?.id !== goal.id ||
        !check ||
        (check.key !== checkRef && check.id !== checkRef)
      )
        continue;
      const listed = group.files.find((file) => file.name === name);
      if (!listed) continue;
      const file = await call(getFile, {
        ...scope,
        file: listed.id,
        v: version,
      });
      if (
        file.id !== listed.id ||
        file.name !== name ||
        file.attached_to?.check?.id !== check.id
      )
        notFound();
      if (file.attached_to.goal && file.attached_to.goal.id !== goal.id)
        notFound();
      return file;
    }
    cursor = page.next_cursor ?? undefined;
  } while (cursor !== undefined);
  notFound();
}

export async function readFilePath(
  scope: Scope,
  path: string,
  version?: number,
) {
  if (/^F-[1-9][0-9]*$/iu.test(path) || z.uuid().safeParse(path).success)
    return call(getFile, { ...scope, file: path, v: version });

  let cursor: string | undefined;
  do {
    const page = await call(listFiles, { ...scope, limit: 100, cursor });
    for (const group of page.items) {
      const listed = group.files.find((file) => file.name === path);
      if (!listed) continue;
      const file = await call(getFile, {
        ...scope,
        file: listed.id,
        v: version,
      });
      if (file.id !== listed.id || file.name !== path) notFound();
      return file;
    }
    cursor = page.next_cursor ?? undefined;
  } while (cursor !== undefined);
  notFound();
}
