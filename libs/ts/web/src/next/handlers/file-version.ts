import type { GoneFileFields } from "@lorebay/ui/file-tombstone";
import { WebApiError } from "../../server/caller";
import { deletedVersionFields, isDeletedVersion } from "./file-content";

export async function readFileVersion<T extends object>(
  read: (version?: string) => Promise<T>,
  version?: string,
): Promise<{ file: T | GoneFileFields; notKept?: string }> {
  const selected = async (v?: string) =>
    read(v).catch((error: unknown) => {
      if (isDeletedVersion(error))
        return {
          ...deletedVersionFields(error),
          tombstone: error.detail ?? "",
        };
      throw error;
    });
  let missing: WebApiError | undefined;
  try {
    const file = await selected(version);
    if (version === undefined || !("tombstone" in file)) return { file };
  } catch (error) {
    if (
      version === undefined ||
      !(error instanceof WebApiError && error.status === 404)
    )
      throw error;
    missing = error;
  }
  const file = await selected();
  if (
    missing &&
    !("tombstone" in file) &&
    (!("version" in file) || file.version === undefined)
  )
    throw missing;
  return { file, notKept: "tombstone" in file ? undefined : version };
}
