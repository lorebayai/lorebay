import { presetSignInProvider } from "@lorebay/ui/oauth-buttons";
import { formats } from "@lorebay/ui/format";
import { host } from "@host";
import { cookies } from "next/headers";
import { getLocale, getTranslations } from "next-intl/server";
import type { Translate } from "@lorebay/ui/messages";
import { webMessages } from "../../../messages";
import { pageTitleMetadata } from "../page-metadata";

import type { SessionDevice, WaysToSignIn } from "../../api/accounts";
import { isReleased } from "../../capabilities";
import { requestAddress } from "../../server/address";
import { readDiscovery, readReleasedSurfaces } from "../../server/discovery";
import { readFrameTimeZone } from "../../server/frame";
import { readPasswordResume } from "../../server/fresh-challenge";
import { gate } from "../../server/gate";
import { pageNamespace } from "../../server/namespace";
import { requireViewer } from "../../server/session";
import { readSessionDevices } from "../../server/session-devices";
import { readSignInMethods } from "../../server/sign-in-methods";
import { SettingsReadFailure } from "../../shell/settings-section";
import type { SecurityMethod } from "../../views/account/accounts/sign-in-and-security/security-model";
import { DrawnNamespace } from "../layouts/current-namespace";
import { withAreas } from "../messages";
import LinkNoticePage from "./link-notice";
import { guardedRead } from "./read-guard";
import {
  SettingsSecurityClient,
  type SecurityBrowser,
} from "./settings-security-client";

export const generateMetadata = pageTitleMetadata("settings_security");

const mobileSystemPattern = /ios|android|ipados|mobile/iu;

const browserLabels: Readonly<Record<string, string>> = {
  chrome: "Chrome",
  edge: "Edge",
  firefox: "Firefox",
  opera: "Opera",
  safari: "Safari",
};

const systemLabels: Readonly<Record<string, string>> = {
  android: "Android",
  chromeos: "ChromeOS",
  ios: "iOS",
  linux: "Linux",
  macos: "macOS",
  windows: "Windows",
};

function yesterdayKey(today: string): string | null {
  const [year, month, day] = today.split("-").map(Number);
  if (
    year === undefined ||
    month === undefined ||
    day === undefined ||
    Number.isNaN(year) ||
    Number.isNaN(month) ||
    Number.isNaN(day)
  ) {
    return null;
  }
  return new Date(Date.UTC(year, month - 1, day - 1))
    .toISOString()
    .slice(0, 10);
}

function formatLastSignIn(
  locale: string,
  iso: string,
  timeZone: string,
  nowMs: number,
  t: Translate,
): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return iso;
  const format = formats(locale, timeZone);
  const today = format.isoDay(nowMs);
  const yesterday = yesterdayKey(today);
  const target = format.isoDay(date);
  const time = format.time(iso);
  if (target === today) return t("web.account.sessions.todayAt", { time });
  if (yesterday !== null && target === yesterday)
    return t("web.account.sessions.yesterdayAt", { time });
  return t("web.account.sessions.dateAt", {
    date: format.date(iso, nowMs),
    time,
  });
}

function formatLastSignInShort(
  locale: string,
  iso: string,
  timeZone: string,
  nowMs: number,
): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return iso;
  return formats(locale, timeZone).date(iso, nowMs);
}

function toBrowserSession(
  locale: string,
  device: SessionDevice,
  index: number,
  timeZone: string,
  nowMs: number,
  t: Translate,
): SecurityBrowser {
  const live = device.current || device.session !== null;
  const id = device.current
    ? (device.session ?? "current")
    : (device.session ??
      `signed-out:${String(index)}:${device.last_signed_in_at}`);
  return {
    id,
    browser:
      device.browser && Object.hasOwn(browserLabels, device.browser)
        ? browserLabels[device.browser]
        : undefined,
    system:
      device.system && Object.hasOwn(systemLabels, device.system)
        ? systemLabels[device.system]
        : undefined,
    lastSignIn: formatLastSignIn(
      locale,
      device.last_signed_in_at,
      timeZone,
      nowMs,
      t,
    ),
    lastSignInShort: formatLastSignInShort(
      locale,
      device.last_signed_in_at,
      timeZone,
      nowMs,
    ),
    current: device.current,
    mobile: device.system ? mobileSystemPattern.test(device.system) : false,
    live,
  };
}

function mapBrowserSessions(
  locale: string,
  devices: readonly SessionDevice[],
  timeZone: string,
  t: Translate,
): readonly SecurityBrowser[] {
  const nowMs = Date.now();
  return devices
    .filter((device) => device.current || device.session !== null)
    .map((device, index) =>
      toBrowserSession(locale, device, index, timeZone, nowMs, t),
    );
}

function formatDate(locale: string, iso: string, timeZone: string): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return iso;
  return formats(locale, timeZone).date(iso, Date.now());
}

function mapSignInMethods(
  locale: string,
  ways: WaysToSignIn,
  oidcProviders: readonly { id: string; name: string }[],
  timeZone: string,
  passwordChangeEnabled: boolean,
): readonly SecurityMethod[] {
  const providerNames = new Map(
    oidcProviders.map((provider) => [provider.id, provider.name]),
  );
  const methods: SecurityMethod[] = [
    {
      method: { kind: "password" },
      set: ways.password !== null,
      change: passwordChangeEnabled
        ? ways.password !== null
          ? "change"
          : "set"
        : undefined,
      value: ways.password?.set_at
        ? formatDate(locale, ways.password.set_at, timeZone)
        : undefined,
    },
  ];
  for (const identity of ways.identities) {
    const preset = presetSignInProvider(identity.provider);
    methods.push({
      key: `identity:${identity.id}`,
      method: {
        kind: "provider",
        provider: {
          id: identity.provider,
          name:
            providerNames.get(identity.provider) ??
            preset?.name ??
            identity.provider,
        },
      },
      value: identity.address,
    });
  }
  return methods;
}

async function readTwoStep() {
  const [discovery, released] = await Promise.all([
    readDiscovery(),
    readReleasedSurfaces(),
  ]);
  const supported = discovery.capabilities.account.includes("second_step");
  return {
    supported,
    profileReleased: isReleased("profile", released),
    state:
      supported && isReleased("second_step", released)
        ? await host.auth.readSecondStep()
        : undefined,
  };
}

async function SettingsSecurityPage() {
  const address = await requestAddress();
  const result = await guardedRead(address, async () => {
    const access = await gate("settings_security");
    if (access.kind === "notice") return { kind: "notice" as const };
    const viewer = await requireViewer(address);
    const [discovery, devices, signInMethods, namespace, timeZone, twoStep] =
      await Promise.all([
        readDiscovery(),
        readSessionDevices(),
        readSignInMethods(),
        pageNamespace(),
        readFrameTimeZone(),
        readTwoStep(),
      ]);
    return {
      kind: "open" as const,
      viewerId: viewer.userId,
      namespaceId: namespace.id,
      discovery,
      devices,
      signInMethods,
      timeZone,
      twoStep,
    };
  });

  const locale = await getLocale();
  const title = webMessages(locale).shell.pageNames.settings_security;
  if (result.kind === "failed") {
    return (
      <SettingsReadFailure
        detail={result.detail}
        retryHref={new URL(address, host.bases.web).href}
        sectionTitle={title}
      />
    );
  }
  if (result.value.kind === "notice") {
    return <LinkNoticePage />;
  }

  const { viewerId, namespaceId, discovery, devices, signInMethods, timeZone } =
    result.value;
  const { supported, profileReleased, state } = result.value.twoStep;
  const [t, cookieStore] = await Promise.all([getTranslations(), cookies()]);
  const sessionMode = discovery.capabilities.flow_modes.session_token;
  const passwordChangeEnabled =
    discovery.capabilities.account.includes("password") &&
    (sessionMode === "run" || sessionMode === "hosted");
  const passwordRule =
    sessionMode === "hosted"
      ? host.passwordRule?.(locale).sentence
      : t("web.account.security.password.rule");
  const resumeParam = new URL(address, host.bases.web).searchParams.get(
    "resume",
  );
  const heldResume = resumeParam
    ? readPasswordResume(
        Object.fromEntries(
          cookieStore.getAll().map(({ name, value }) => [name, value]),
        ),
        resumeParam,
      )
    : undefined;
  const resumePasswordKey =
    heldResume !== undefined && heldResume.viewerId === viewerId
      ? heldResume.key
      : undefined;
  const methods = mapSignInMethods(
    locale,
    signInMethods,
    discovery.capabilities.sign_in_methods.oidc,
    timeZone,
    passwordChangeEnabled,
  );
  const browsers = mapBrowserSessions(locale, devices, timeZone, t);
  const showSecurityEmails =
    discovery.capabilities.notifier_channels.includes("email");

  return (
    <>
      <DrawnNamespace id={namespaceId} address={address} />
      <SettingsSecurityClient
        key={viewerId}
        viewerId={viewerId}
        title={title}
        initialMethods={methods}
        initialBrowsers={browsers}
        showSecurityEmails={showSecurityEmails}
        supportsSecondStep={supported}
        passwordChangeEnabled={passwordChangeEnabled}
        passwordStoreHosted={sessionMode === "hosted"}
        passwordRule={passwordRule}
        resumePasswordKey={resumePasswordKey}
        authenticator={
          state?.onSince
            ? {
                since: formatDate(
                  locale,
                  state.onSince.toISOString(),
                  timeZone,
                ),
                backupCodesLeft: state.backupCodesLeft,
                backupCodesOffered: state.backupCodesOffered,
              }
            : undefined
        }
        requiredBy={state?.requiredBy[0]}
        codeRule={host.secondStepCodeRules?.(locale).authenticator}
        codeFormat={host.secondStepCodeRules?.(locale).authenticatorFormat}
        timeZone={profileReleased ? timeZone : undefined}
      />
    </>
  );
}

export default withAreas(["account"], SettingsSecurityPage);
