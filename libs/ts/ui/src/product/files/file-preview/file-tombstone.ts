import type { Translate } from "../../../../messages";
import { formats } from "../../../format";

export interface GoneFileFields {
  tombstone: string;
  tombstone_code?: string;
  tombstone_values?: Record<string, unknown>;
}

export interface GoneFileClock {
  locale: string;
  now: number;
  timeZone: string;
}

const bdi = (value: string) => `\u2068${value}\u2069`;

function positiveInt(value: unknown): number | undefined {
  return typeof value === "number" && Number.isInteger(value) && value > 0
    ? value
    : undefined;
}

function formattedAt(value: unknown, clock: GoneFileClock): string | undefined {
  if (typeof value !== "string" || Number.isNaN(Date.parse(value))) {
    return undefined;
  }
  return formats(clock.locale, clock.timeZone).date(value, clock.now);
}

function actorName(value: unknown): string | undefined {
  return typeof value === "string" && value.length > 0 ? bdi(value) : undefined;
}

function reasonText(value: unknown): string | undefined {
  return typeof value === "string" && value.trim().length > 0
    ? bdi(value.trim())
    : undefined;
}

/** Formats a gone file or version line in the reader's language and time zone. */
export function fileTombstoneText(
  t: Translate,
  fields: GoneFileFields,
  clock: GoneFileClock,
  fallbackVersion?: number,
): string {
  const { tombstone, tombstone_code: code, tombstone_values: values } = fields;
  const version = positiveInt(values?.version) ?? positiveInt(fallbackVersion);
  const at = formattedAt(values?.at, clock);
  if (code === "file_gone.erased") {
    if (version !== undefined && at) {
      return t("ui.files.fileGone.erasedVersionAt", { version, at });
    }
    if (version !== undefined) {
      return t("ui.files.fileGone.erasedVersion", { version });
    }
    if (at) {
      return t("ui.files.fileGone.erasedAt", { at });
    }
    return t("ui.files.fileGone.erased");
  }
  const by = actorName(values?.by);
  const reason = reasonText(values?.reason);
  if (code === "file_gone.deleted") {
    if (version !== undefined && by && at && reason) {
      return t("ui.files.fileGone.deletedVersionByReason", {
        version,
        by,
        at,
        reason,
      });
    }
    if (by && at && reason) {
      return t("ui.files.fileGone.deletedByReason", { by, at, reason });
    }
    if (version !== undefined && at && reason) {
      return t("ui.files.fileGone.deletedVersionAtReason", {
        version,
        at,
        reason,
      });
    }
    if (at && reason) {
      return t("ui.files.fileGone.deletedAtReason", { at, reason });
    }
    if (version !== undefined && reason) {
      return t("ui.files.fileGone.deletedVersionReason", { version, reason });
    }
    if (reason) {
      return t("ui.files.fileGone.deletedReason", { reason });
    }
    if (version !== undefined && by && at) {
      return t("ui.files.fileGone.deletedVersionBy", { version, by, at });
    }
    if (by && at) {
      return t("ui.files.fileGone.deletedBy", { by, at });
    }
    if (version !== undefined && at) {
      return t("ui.files.fileGone.deletedVersionAt", { version, at });
    }
    if (at) {
      return t("ui.files.fileGone.deletedAt", { at });
    }
    if (version !== undefined) {
      return t("ui.files.fileGone.deletedVersion", { version });
    }
    return t("ui.files.fileGone.deleted");
  }
  if (code === "file_gone.removed") {
    if (version !== undefined && by && at) {
      return t("ui.files.fileGone.removedVersionBy", { version, by, at });
    }
    if (by && at) {
      return t("ui.files.fileGone.removedBy", { by, at });
    }
    if (version !== undefined && at) {
      return t("ui.files.fileGone.removedVersionAt", { version, at });
    }
    if (at) {
      return t("ui.files.fileGone.removedAt", { at });
    }
    if (version !== undefined) {
      return t("ui.files.fileGone.removedVersion", { version });
    }
    return t("ui.files.fileGone.removed");
  }
  return tombstone;
}
