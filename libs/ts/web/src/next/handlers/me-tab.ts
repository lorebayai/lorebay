import type { Translate } from "@lorebay/ui/messages";
import { getLocale, getTranslations } from "next-intl/server";
import { listAgents } from "../../api/agents";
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

export async function GET(request?: Request): Promise<Response> {
  try {
    if (!(await getViewer())) return emptyResponse(401);
    const discovery = await readDiscovery();
    const released = releasedSurfaces(discovery);
    if (!isReleased("web", released)) return emptyResponse(501);
    const params = request ? new URL(request.url).searchParams : undefined;
    if (params?.get("email") === "1") {
      if (!isReleased("profile", released)) return emptyResponse(404);
      const profile = await readProfile();
      return Response.json(
        { email: profile.email ?? undefined },
        { headers: privateHeaders },
      );
    }
    if (!isReleased("me_tab", released)) {
      return emptyResponse(501);
    }

    const namespaceId = params?.get("namespace")?.trim() || undefined;
    const canReadEmail =
      isReleased("notifications", released) &&
      emailOffered(discovery.capabilities);
    const canReadAgents =
      Boolean(namespaceId) && isReleased("my_agents", released);

    const [profile, devices, notificationSettings, agentPage] =
      await Promise.all([
        isReleased("profile", released) ? readProfile() : undefined,
        isReleased("sign_in_security", released)
          ? readSessionDevices()
          : undefined,
        canReadEmail ? call(getNotificationSettings, {}) : undefined,
        canReadAgents && namespaceId
          ? call(listAgents, {
              namespace: namespaceId,
              limit: 1,
            }).catch(() => undefined)
          : undefined,
      ]);

    const payload: MeTabData = {};
    if (profile) {
      payload.name = profile.name;
    }

    const summaries: NonNullable<MeTabData["summaries"]> = {};
    const t: Translate | undefined =
      notificationSettings || devices || agentPage
        ? await getTranslations()
        : undefined;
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
    if (agentPage?.counts?.status.waiting_on_you !== undefined) {
      summaries.agentsWaitingCount = agentPage.counts.status.waiting_on_you;
    }
    if (Object.keys(summaries).length > 0) {
      payload.summaries = summaries;
    }

    return Response.json(payload, { headers: privateHeaders });
  } catch (error) {
    return readFailure(error);
  }
}
