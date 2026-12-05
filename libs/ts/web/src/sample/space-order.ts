import type { FrameSpace } from "../shell/app-frame";

export type SpaceOrder = readonly { id: string; pinned: boolean }[];

export function pinnedFirst(
  spaces: readonly FrameSpace[],
  pinned: readonly string[],
): FrameSpace[] {
  const marked = spaces.map((space) => ({
    ...space,
    pinned: pinned.includes(space.id),
  }));
  return [
    ...marked.filter((space) => space.pinned),
    ...marked.filter((space) => !space.pinned),
  ];
}

export function joinedSpaces(
  spaces: readonly FrameSpace[],
  joined: FrameSpace,
): FrameSpace[] {
  const pins = spaces.filter((space) => space.pinned);
  return [
    ...pins,
    { ...joined, pinned: false },
    ...spaces.filter((space) => !space.pinned),
  ];
}

export function withSavedOrder(
  spaces: readonly FrameSpace[],
  order: SpaceOrder | undefined,
): readonly FrameSpace[] {
  if (!order) return spaces;
  const arranged = order.flatMap(({ id, pinned }) => {
    const space = spaces.find((entry) => entry.id === id);
    return space ? [{ ...space, pinned }] : [];
  });
  const added = spaces
    .filter(({ id }) => !order.some((entry) => entry.id === id))
    .map((space) => ({ ...space, pinned: false }));
  return [
    ...arranged.filter((space) => space.pinned),
    ...added,
    ...arranged.filter((space) => !space.pinned),
  ];
}

export function orderOf(spaces: readonly FrameSpace[]): SpaceOrder {
  return spaces.map(({ id, pinned = false }) => ({ id, pinned }));
}
