import { presetSignInProvider } from "@lorebay/ui/oauth-buttons";
import { host } from "@host";
import { getLocale } from "next-intl/server";

import type { SessionDevice, WaysToSignIn } from "../../api/accounts";
import { isReleased } from "../../capabilities";
import { requestAddress } from "../../server/address";
import { readDiscovery, readReleasedSurfaces } from "../../server/discovery";
import { readFrameTimeZone } from "../../server/frame";
import { gate } from "../../server/gate";
import { pageNamespace } from "../../server/namespace";
import { requireViewer } from "../../server/session";
import { readSessionDevices } from "../../server/session-devices";
import { readSignInMethods } from "../../server/sign-in-methods";
import { SettingsReadFailure } from "../../shell/settings-section";
import { noticeDate } from "../../tables/notice-change";
import type {
  BrowserSession,
  SecurityMethod,
} from "../../views/account/accounts/sign-in-and-security/security-model";
import { DrawnNamespace } from "../layouts/current-namespace";
import { withAreas } from "../messages";
import LinkNoticePage from "./link-notice";
import { guardedRead } from "./read-guard";
import { SettingsSecurityClient } from "./settings-security-client";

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

function dayKey(date: Date, timeZone: string): string {
  return new Intl.DateTimeFormat("en-CA", {
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
    timeZone,
  }).format(date);
}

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
): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return iso;
  try {
    const today = dayKey(new Date(nowMs), timeZone);
    const yesterday = yesterdayKey(today);
    const target = dayKey(date, timeZone);
    if (target === today) return "today";
    if (yesterday !== null && target === yesterday) return "yesterday";
    return noticeDate(locale, iso, timeZone, nowMs);
  } catch {
    return noticeDate(locale, iso, "UTC", nowMs);
  }
}

function deviceName(device: SessionDevice): string {
  const browser =
    device.browser && Object.hasOwn(browserLabels, device.browser)
      ? browserLabels[device.browser]
      : null;
  const system =
    device.system && Object.hasOwn(systemLabels, device.system)
      ? systemLabels[device.system]
      : null;
  if (browser && system) {
    return `${browser} on ${system}`;
  }
  if (browser) return `${browser} on an unknown system`;
  if (system) return `An unknown browser on ${system}`;
  return "An unknown browser";
}

function toBrowserSession(
  locale: string,
  device: SessionDevice,
  index: number,
  timeZone: string,
  nowMs: number,
): BrowserSession {
  const live = device.current || device.session !== null;
  const id = device.current
    ? (device.session ?? "current")
    : (device.session ??
      `signed-out:${String(index)}:${device.last_signed_in_at}`);
  return {
    id,
    name: deviceName(device),
    lastSignIn: formatLastSignIn(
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
): readonly BrowserSession[] {
  const nowMs = Date.now();
  return devices.map((device, index) =>
    toBrowserSession(locale, device, index, timeZone, nowMs),
  );
}

function formatDate(locale: string, iso: string, timeZone: string): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return iso;
  try {
    return noticeDate(locale, iso, timeZone);
  } catch {
    return noticeDate(locale, iso, "UTC");
  }
}

function mapSignInMethods(
  locale: string,
  ways: WaysToSignIn,
  oidcProviders: readonly { id: string; name: string }[],
  timeZone: string,
): readonly SecurityMethod[] {
  const providerNames = new Map(
    oidcProviders.map((provider) => [provider.id, provider.name]),
  );
  const methods: SecurityMethod[] = [
    {
      method: { kind: "password" },
      set: ways.password !== null,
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

  if (result.kind === "failed") {
    return (
      <SettingsReadFailure
        detail={result.detail}
        retryHref={new URL(address, host.bases.web).href}
        sectionTitle="Sign-in & security"
      />
    );
  }
  if (result.value.kind === "notice") {
    return <LinkNoticePage />;
  }

  const { viewerId, namespaceId, discovery, devices, signInMethods, timeZone } =
    result.value;
  const { supported, state } = result.value.twoStep;
  const locale = await getLocale();
  const methods = mapSignInMethods(
    locale,
    signInMethods,
    discovery.capabilities.sign_in_methods.oidc,
    timeZone,
  );
  const browsers = mapBrowserSessions(locale, devices, timeZone);
  const showSecurityEmails =
    discovery.capabilities.notifier_channels.includes("email");

  return (
    <>
      <DrawnNamespace id={namespaceId} address={address} />
      <SettingsSecurityClient
        key={viewerId}
        viewerId={viewerId}
        initialMethods={methods}
        initialBrowsers={browsers}
        showSecurityEmails={showSecurityEmails}
        supportsSecondStep={supported}
        authenticator={
          state?.onSince
            ? {
                since: formatDate(
                  locale,
                  state.onSince.toISOString(),
                  timeZone,
                ),
                backupCodesLeft: state.backupCodesLeft,
              }
            : undefined
        }
        requiredBy={state?.requiredBy[0]}
        codeRule={host.secondStepCodeRules?.(await getLocale()).authenticator}
      />
    </>
  );
}

export default withAreas(["account"], SettingsSecurityPage);
