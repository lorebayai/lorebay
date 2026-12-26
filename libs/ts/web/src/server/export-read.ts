import "server-only";

import { getExportByScope, type ExportRecord } from "../api/exports";
import { call, WebApiError } from "./caller";

/** Reads the caller's export for a space or namespace; returns null only when none exists or another person started it. */
export async function readInitialExport(
  namespaceId: string,
  spaceId?: string,
): Promise<ExportRecord | null> {
  try {
    return await call(
      getExportByScope,
      spaceId !== undefined
        ? { namespace: namespaceId, space: spaceId }
        : { namespace: namespaceId, org: true },
    );
  } catch (error) {
    if (
      error instanceof WebApiError &&
      error.kind === "problem" &&
      (error.status === 404 || error.code === "export.not_starter")
    ) {
      return null;
    }
    throw error;
  }
}
