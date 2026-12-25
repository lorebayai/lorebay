import type { FileTombstone } from "../views/spaces/files/file-view/file-record";

export function tombstoneWords(tombstone: FileTombstone) {
  return `Deleted by ${tombstone.by} · ${tombstone.date} · ${tombstone.reason}`;
}
