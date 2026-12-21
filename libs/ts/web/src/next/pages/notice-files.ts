import { notFound } from "next/navigation";

import { getFile, getGoal, listFiles } from "../../api/objects";
import { call } from "../../server/caller";

type Scope = { namespace: string; space: string };

export async function readCheckFile(
  scope: Scope,
  goalRef: string,
  checkRef: string,
  name: string,
  version?: string,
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
      if ("tombstone" in file) return file;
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
