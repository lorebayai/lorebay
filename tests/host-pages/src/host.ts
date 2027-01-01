import "server-only";
import {
  type Host,
  type HostPageRoute,
  type HostRoute,
  type NavMode,
} from "@lorebay/web";
import { coreRoles, getConfig, ossAuth, ossSession } from "@lorebay/web/server";
import { hostedAccountAuth } from "./hosted-account";
import { secondStepAuth } from "./second-step";
import {
  environment as fixtureEnvironment,
  getConfig as getFixtureConfig,
} from "./server/config";

const messages = { directory: { title: "Directory" } };

declare global {
  interface LorebayMessages {
    fixture: typeof messages;
  }
}

export const host: Host = {
  brand: { name: "Lorebay" },
  environment: fixtureEnvironment,
  locales: ["en"],
  messages: () => ({ fixture: messages }),
  get bases() {
    return getConfig().bases;
  },
  session: ossSession,
  get auth() {
    const variant = getFixtureConfig().WEB__FIXTURE__VARIANT;
    if (variant === "hosted") return hostedAccountAuth;
    return variant.startsWith("second-step") ? secondStepAuth : ossAuth;
  },
  get passwordRule() {
    return getFixtureConfig().WEB__FIXTURE__VARIANT === "hosted"
      ? () => ({
          sentence: "Use at least 8 characters.",
          minLength: 8,
          tooLong: { sentence: "Use a shorter password.", maxBytes: 72 },
        })
      : undefined;
  },
  get secondStepCodeRules() {
    const variant = getFixtureConfig().WEB__FIXTURE__VARIANT;
    return variant.startsWith("second-step")
      ? () => ({
          authenticator: "Enter the code from your authenticator app.",
          authenticatorFormat:
            variant === "second-step" ? ("six-digits" as const) : undefined,
          backup: "Enter one of your saved backup codes.",
        })
      : undefined;
  },
  roles: (locale) => [
    ...coreRoles(locale),
    {
      id: "reader",
      label: "Reader",
      description: "Reads in every space",
      surface: "fixture_extra",
    },
  ],
  slots: {
    settingsNavItems: (ctx) => {
      if (
        getFixtureConfig().WEB__FIXTURE__VARIANT !== "settings" ||
        !ctx.surfaces.has("fixture_surface")
      )
        return [];
      if (!ctx.namespace)
        return [
          {
            id: "personal-entry",
            label: "Working hours",
            href:
              getConfig().bases.web +
              (new URL(getConfig().bases.web).pathname === "/"
                ? "/settings/working-hours"
                : "/settings/%77orking-hours/"),
          },
        ];
      return ctx.namespace.permissions.has("fixture_settings")
        ? [
            ...(new URL(getConfig().bases.web).pathname !== "/"
              ? [
                  {
                    id: "personal-entry",
                    label: "Working hours",
                    href:
                      new URL(getConfig().bases.web).pathname +
                      "/settings/working-hours",
                  },
                ]
              : []),
            {
              id: "namespace-entry",
              label: "Calendars",
              href:
                getConfig().bases.web +
                `/${ctx.namespace.slug}/settings/` +
                (new URL(getConfig().bases.web).pathname === "/"
                  ? "calendars"
                  : "%63alendars/"),
            },
          ]
        : [];
    },
    navItems: (ctx) => [
      {
        id: "fixture_context",
        label: "Reports",
        href: ctx.surfaces.has("fixture_extra") ? "#fixture-extra" : "#fixture",
      },
    ],
  },
  restrictedTo(ctx): ReturnType<NavMode> {
    const variant = getFixtureConfig().WEB__FIXTURE__VARIANT;
    if (variant !== "mode" && variant !== "space_mode") return null;
    return {
      entries: ctx.namespace?.permissions.has("fixture_unknown")
        ? ["unknown_fixture"]
        : variant === "space_mode"
          ? ["fixture_page"]
          : ["fixture_page", "fixture_context"],
      redirects: ctx.namespace?.permissions.has("fixture_redirect")
        ? { fixture_page: getConfig().bases.web + "/settings/profile" }
        : {},
    };
  },
  get routes(): readonly HostRoute[] {
    const variant = getFixtureConfig().WEB__FIXTURE__VARIANT;
    if (variant === "settings")
      return [
        {
          id: "fixture_page",
          path: "/help",
          surface: "fixture_surface",
          audience: "signed_in",
          frame: "shell",
          hints: [],
        },
        {
          id: "fixture_person_settings",
          path: "/settings/[section]",
          surface: "fixture_surface",
          audience: "signed_in",
          frame: "shell",
          hints: [],
        },
        {
          id: "fixture_namespace_settings",
          path: "/[namespace]/settings/calendars",
          surface: "fixture_surface",
          audience: { permission: "fixture_access" },
          frame: "shell",
          hints: [],
        },
      ];
    const page: HostPageRoute = {
      id: "fixture_page",
      path:
        variant === "space_mode"
          ? "/help/[namespace]/[space]/reports"
          : variant === "mode"
            ? "/settings/directory"
            : variant === "static"
              ? "/settings/[section]"
              : "/help",
      surface: "fixture_surface",
      audience:
        variant === "signed_out" || variant === "static"
          ? "signed_out"
          : variant === "permission"
            ? { permission: "fixture_access" }
            : variant === "any" || variant === "mode"
              ? "any"
              : "signed_in",
      frame: "shell",
      nav:
        variant === "space_mode"
          ? "spaces"
          : variant === "mode"
            ? undefined
            : "rail",
      hints: ["audit"],
      searchName: () => "Directory",
    };
    return [
      page,
      ...(variant === "any"
        ? [
            {
              id: "fixture_namespace_settings",
              path: "/[namespace]/settings/calendars",
              surface: "fixture_surface",
              audience: "any" as const,
              frame: "shell" as const,
              hints: [],
            },
          ]
        : []),
      {
        id: "fixture_handler",
        path: "/web/fixture",
        surface: "fixture_surface",
        handler: true,
      },
    ];
  },
};
