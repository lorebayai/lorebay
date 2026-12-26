import { formats } from "@lorebay/ui/format";
import type { Translate } from "@lorebay/ui/messages";
import type { TaskDetail } from "../../api/tasks";
import type { Fact } from "../../views/spaces/tasks/task-page/model";
import { age, type TaskClock } from "./task-projection";

export function taskOfferFact(
  t: Translate,
  task: TaskDetail,
  clock: TaskClock,
  href?: string,
): Fact | undefined {
  const { offer } = task;
  if (task.state !== "planned" || !offer) return undefined;
  const request = task.waiting_requests.find(
    ({ id }) => id === offer.request_id,
  );
  const refParts = [offer.key];
  const subParts = request ? [age(request.asked_at, clock)] : [];
  return {
    id: `wait-${offer.request_id}`,
    label: t(
      offer.taken
        ? "web.taskOffer.status.takenBy"
        : "web.taskOffer.status.offeredTo",
    ),
    value: offer.to.name,
    who: offer.to.name,
    refParts,
    subParts,
    sub: formats(clock.locale).list([...refParts, ...subParts], "dot"),
    keepSub: true,
    href,
  };
}
