import type { Request } from "../views/spaces/requests/request";
import type { RosterPerson } from "../views/spaces/spaces/members/members-model";
import { agent } from "@lorebay/ui/story-data";

export const crewLaunchQuestionId = "R-32";

export type RequestAssignment = {
  intent: "hand-off" | "reassign";
  from: string;
  to: string;
  actor: string;
  reason: string;
};

export function eligibleRequestRecipients(
  request: Request,
  rows: readonly RosterPerson[],
  assigned: string,
  sponsor = request.askerSponsor ?? agent(request.asker)?.sponsor,
) {
  if (
    request.fold ||
    request.person ||
    request.goalAction ||
    request.askBefore ||
    request.stepUpHref ||
    !["Question", "Approval", "Review"].includes(request.kind)
  )
    return [];

  return rows.filter(({ left, name, role }) => {
    if (left || name === assigned || role === "Viewer") return false;
    if (role === "Owner" || role === "Admin") return true;
    if (request.kind !== "Review") return true;
    return request.target.section === "tasks" && name !== sponsor;
  });
}

export function assignmentWords({
  intent,
  to,
  actor,
  reason,
}: RequestAssignment) {
  return `${intent === "reassign" ? "Reassigned" : "Handed"} to ${to} by ${actor}: “${reason}”`;
}
