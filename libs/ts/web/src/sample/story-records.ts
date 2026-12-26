const spaceRecords: Readonly<Record<string, string>> = {
  crew: "space-demo-1",
  ops: "space-demo-2",
  research: "space-demo-3",
  "partner-launch": "space-demo-partner-launch",
};

export function storyRequestRecordKey(
  spaceId: string,
  targetId: string,
  requestId: string,
) {
  return JSON.stringify([storySpaceRecordId(spaceId), targetId, requestId]);
}

export function storySpaceRecordId(spaceId: string) {
  return spaceRecords[spaceId] ?? spaceId;
}
