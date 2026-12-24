import "server-only";

export interface SpaceStanding {
  role?: string | null;
  held?: boolean;
  state?: string;
}

/** What the reader may do with a change and who else has to, the same wherever it is drawn. */
export function ownChangeRights(
  space: SpaceStanding,
  change: { mine?: "person" | "agent"; open: boolean; approves: boolean },
) {
  const live = change.open && space.held !== true && space.state !== "archived";
  const writes = space.role != null && space.role !== "viewer";
  return {
    mayTakeBack: live && writes && change.mine === "person",
    // A step-up or a hold leaves approving out too, so only the role says that someone else approves.
    leftToAdmin:
      live &&
      change.mine !== undefined &&
      space.role === "contributor" &&
      !change.approves,
  };
}

/** A pending change is for its writer and for the roles that core's proposals list shows it to. */
export function mayReadPending(
  space: SpaceStanding,
  change: { mine?: "person" | "agent"; rule: boolean },
) {
  if (change.mine || space.role === "owner" || space.role === "admin")
    return true;
  return space.role === "contributor" && !change.rule;
}
