"use client";

const storageKey = "lorebay:account-deleted-orgs";

export type DeletedAccountOrgs = {
  readonly accountId: string;
  readonly organizations: readonly {
    readonly id: string;
    readonly name: string;
  }[];
};

/** Stores the full organization display list once in the deleting tab before redirect. */
export function saveDeletedAccountOrgs(record: DeletedAccountOrgs): void {
  try {
    window.sessionStorage.setItem(storageKey, JSON.stringify(record));
  } catch {
    // Ignore storage failures; Account deleted still draws without the list.
  }
}

/** Reads and removes the one-time organization display list only if it matches `accountId`. */
export function consumeDeletedAccountOrgs(
  accountId: string,
): readonly string[] | null {
  try {
    const raw = window.sessionStorage.getItem(storageKey);
    if (!raw) return null;
    window.sessionStorage.removeItem(storageKey);
    const parsed: unknown = JSON.parse(raw);
    if (
      !parsed ||
      typeof parsed !== "object" ||
      !("accountId" in parsed) ||
      parsed.accountId !== accountId ||
      !("organizations" in parsed) ||
      !Array.isArray(parsed.organizations)
    ) {
      return null;
    }
    const names: string[] = [];
    for (const item of parsed.organizations as unknown[]) {
      if (item && typeof item === "object") {
        const record = item as Record<string, unknown>;
        if (typeof record.id === "string" && typeof record.name === "string") {
          names.push(record.name);
        }
      }
    }
    return names;
  } catch {
    try {
      window.sessionStorage.removeItem(storageKey);
    } catch {
      // Ignore storage failures.
    }
    return null;
  }
}
