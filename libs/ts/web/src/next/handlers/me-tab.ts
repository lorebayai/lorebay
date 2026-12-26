import type { Translate } from "@lorebay/ui/messages";
import { getLocale, getTranslations } from "next-intl/server";
import { getNotificationSettings } from "../../api/notifications";
import { emailOffered, isReleased, releasedSurfaces } from "../../capabilities";
import { readDiscovery } from "../../server/discovery";
import { readProfile } from "../../server/frame";
import { getViewer } from "../../server/session";
import { readSessionDevices } from "../../server/session-devices";
import type { MeTabData } from "../../shell/me-sheet";
import { notificationSummary } from "../../views/catch-up/notifications/notification-settings/model";
import { call } from "../../server/caller";
import { emptyResponse, privateHeaders, readFailure } from "./response";

export async function GET(): Promise<Response> {
  try {
    if (!(await getViewer())) return emptyResponse(401);
    const discovery = await readDiscovery();
    const released = releasedSurfaces(discovery);
    if (!isReleased("web", released) || !isReleased("me_tab", released)) {
      return emptyResponse(501);
    }

    const canReadEmail =
      isReleased("notifications", released) &&
      emailOffered(discovery.capabilities);

    const [profile, devices, notificationSettings] = await Promise.all([
      isReleased("profile", released) ? readProfile() : undefined,
      isReleased("sign_in_security", released)
        ? readSessionDevices()
        : undefined,
      canReadEmail ? call(getNotificationSettings, {}) : undefined,
    ]);

    const payload: MeTabData = {};
    if (profile) {
      payload.name = profile.name;
    }

    const summaries: NonNullable<MeTabData["summaries"]> = {};
    const t: Translate | undefined =
      notificationSettings || devices ? await getTranslations() : undefined;
    if (notificationSettings && t) {
      const locale = await getLocale();
      payload.notificationSettings = notificationSettings;
      summaries.notifications = notificationSummary(
        t,
        notificationSettings,
        locale,
      );
    }
    if (devices && t) {
      const liveBrowsers = devices.filter(
        (device) => device.current || device.session !== null,
      ).length;
      summaries.sessionCount = liveBrowsers;
      summaries.sessions = t("web.shell.meSheet.activeBrowsers", {
        count: liveBrowsers,
      });
    }
    if (Object.keys(summaries).length > 0) {
      payload.summaries = summaries;
    }

    return Response.json(payload, { headers: privateHeaders });
  } catch (error) {
    return readFailure(error);
  }
}
