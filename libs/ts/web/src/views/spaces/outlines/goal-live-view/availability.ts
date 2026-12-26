import type { Formats } from "@lorebay/ui/format";
import type { Translate } from "@lorebay/ui/messages";
import { isolateText } from "../task-live-view/model";
import type { Scene } from "./records";

export function goalAvailability(t: Translate, formats: Formats, scene: Scene) {
  const details = scene.availabilityDetails;
  const actor = isolateText(details?.actor ?? "");
  const date = details?.date ? formats.monthDay(details.date) : "";
  const newer = details?.newerVersion;
  switch (scene.surface) {
    case "read-only":
      return {
        availability: t("web.goalOutlines.live.readOnly"),
        label: t("web.goalOutlines.live.openSpace"),
      };
    case "moved":
      return {
        availability: t("web.goalOutlines.live.moved", {
          space: isolateText(details?.destination ?? ""),
        }),
        label: t("web.goalOutlines.live.openGoal"),
      };
    case "archived":
      return {
        availability: t("web.goalOutlines.live.archived", { actor, date }),
      };
    case "removed":
      return {
        availability: t("web.goalOutlines.live.removed", { actor, date }),
      };
    case "version-kept":
      if (details?.currentVersion === undefined || newer === undefined)
        return {};
      return {
        availability: t("web.goalOutlines.live.versionKept", {
          current: details.currentVersion,
          newer,
        }),
        label: t("web.goalOutlines.live.openVersion", { version: newer }),
      };
    case "version-expired":
      return {
        availability: t("web.goalOutlines.live.versionExpired"),
        label: t("web.goalOutlines.live.openCurrent"),
      };
    default:
      return {};
  }
}
