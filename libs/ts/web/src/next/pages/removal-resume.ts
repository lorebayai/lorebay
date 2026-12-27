"use client";

import { clearResumesWhere } from "../../shell/resume";

export type RemovalResumeEntry = {
  readonly action: "removePerson";
  readonly key: string;
  readonly viewerId: string;
  readonly namespaceId: string;
  readonly personId: string;
  readonly addedAt: string;
  readonly signature: string;
  readonly made: number;
  readonly sent?: boolean;
};

export function isRemovalResumeEntry(
  raw: unknown,
  expectedKey: string,
): raw is RemovalResumeEntry {
  if (typeof raw !== "object" || raw === null) return false;
  const entry = raw as Partial<RemovalResumeEntry>;
  return (
    entry.action === "removePerson" &&
    entry.key === expectedKey &&
    typeof entry.viewerId === "string" &&
    entry.viewerId.length > 0 &&
    typeof entry.namespaceId === "string" &&
    entry.namespaceId.length > 0 &&
    typeof entry.personId === "string" &&
    entry.personId.length > 0 &&
    typeof entry.addedAt === "string" &&
    entry.addedAt.length > 0 &&
    typeof entry.signature === "string" &&
    typeof entry.made === "number" &&
    (entry.sent === undefined || typeof entry.sent === "boolean")
  );
}

export function clearRemovalResumes(viewerId: string, namespaceId: string) {
  clearResumesWhere((raw) => {
    if (typeof raw !== "object" || raw === null) return false;
    const entry = raw as Partial<RemovalResumeEntry>;
    return (
      entry.action === "removePerson" &&
      entry.viewerId === viewerId &&
      entry.namespaceId === namespaceId
    );
  });
}
