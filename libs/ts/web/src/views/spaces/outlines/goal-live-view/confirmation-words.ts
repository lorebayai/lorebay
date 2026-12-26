import type { Translate } from "@lorebay/ui/messages";
import type { ConfirmationWords } from "../../requests/waiting-on-you/decision-view";
import { isolateText } from "../task-live-view/model";

export function confirmationWords(
  t: Translate,
  agent: string,
): ConfirmationWords {
  return {
    confirm: t("web.goalOutlines.request.confirmAchieved"),
    notYet: t("web.goalOutlines.request.notYet"),
    reason: {
      label: t("web.goalOutlines.request.remaining"),
      variant: "required",
      options: [],
      hint: t("web.goalOutlines.request.nextCall", {
        agent: isolateText(agent),
      }),
      submit: t("web.goalOutlines.request.keepOpen"),
      cancelLabel: t("web.goalOutlines.record.cancel"),
    },
  };
}
