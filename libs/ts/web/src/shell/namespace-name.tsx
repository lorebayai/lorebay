import type { Translate } from "@lorebay/ui/messages";
import type { ReactNode } from "react";

/** A namespace as the reader's language names it: a person's own org is worded from their name. */
export function namespaceName(
  t: Translate,
  { name, person_name }: { name: string; person_name?: string },
): string {
  return person_name === undefined
    ? name
    : t.markup("web.shell.namespaceName.personal", {
        name: person_name,
        person: (chunks) => chunks,
      });
}

/** The same words with the person's name apart, for a surface that cuts it. */
export function personOrgParts(t: Translate, person: string): ReactNode {
  return t.rich("web.shell.namespaceName.personal", {
    name: person,
    person: (chunks) => <bdi>{chunks}</bdi>,
  });
}
