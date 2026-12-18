import { getNotificationSettings } from "../../api/notifications";
import { emailOffered, isReleased } from "../../capabilities";
import { readDiscovery, readReleasedSurfaces } from "../../server/discovery";
import { readProfile } from "../../server/frame";
import { getViewer } from "../../server/session";
import { readSessionDevices } from "../../server/session-devices";
import type { MeTabData } from "../../shell/me-sheet";
import { notificationSummary } from "../../views/catch-up/notifications/notification-settings/model";
import { call } from "../../server/caller";
import { emptyResponse, privateHeaders, readFailure } from "./response";

function formatActiveBrowsers(count: number): string {
  return `${String(count)} active ${count === 1 ? "browser" : "browsers"}`;
}

export async function GET(): Promise<Response> {
  try {
    if (!(await getViewer())) return emptyResponse(401);
    const released = await readReleasedSurfaces();
    if (!isReleased("web", released) || !isReleased("me_tab", released)) {
      return emptyResponse(501);
    }

    const canReadNotifications = isReleased("notifications", released);
    const discovery = canReadNotifications ? await readDiscovery() : undefined;
    const canReadEmail =
      canReadNotifications &&
      discovery !== undefined &&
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
    if (notificationSettings) {
      summaries.notifications = notificationSummary(notificationSettings);
    }
    if (devices) {
      const liveBrowsers = devices.filter(
        (device) => device.current || device.session !== null,
      ).length;
      summaries.sessions = formatActiveBrowsers(liveBrowsers);
    }
    if (Object.keys(summaries).length > 0) {
      payload.summaries = summaries;
    }

    return Response.json(payload, { headers: privateHeaders });
  } catch (error) {
    return readFailure(error);
  }
}
