import "server-only";
import {
  coreRoles,
  type Host,
  type HostPageRoute,
  type HostRoute,
  type NavMode,
} from "@lorebay/web";
import { getConfig, ossAuth, ossSession } from "@lorebay/web/server";
import { getConfig as getFixtureConfig } from "./server/config";

export const host: Host = {
  brand: { name: "Lorebay" },
  get bases() {
    return getConfig().bases;
  },
  session: ossSession,
  auth: ossAuth,
  roles: [
    ...coreRoles,
    {
      id: "helper",
      label: "Helper",
      description: "Helps the team",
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
            label: "Host personal",
            href:
              getConfig().bases.web +
              (new URL(getConfig().bases.web).pathname === "/"
                ? "/settings/fixture"
                : "/settings/f%69xture/"),
          },
        ];
      return ctx.namespace.permissions.has("fixture_settings")
        ? [
            ...(new URL(getConfig().bases.web).pathname !== "/"
              ? [
                  {
                    id: "personal-entry",
                    label: "Host personal",
                    href:
                      new URL(getConfig().bases.web).pathname +
                      "/settings/fixture",
                  },
                ]
              : []),
            {
              id: "namespace-entry",
              label: "Host namespace",
              href:
                getConfig().bases.web +
                `/${ctx.namespace.slug}/settings/` +
                (new URL(getConfig().bases.web).pathname === "/"
                  ? "fixture"
                  : "f%69xture/"),
            },
          ]
        : [];
    },
    navItems: (ctx) => [
      {
        id: "fixture_context",
        label: ctx.surfaces.has("fixture_extra")
          ? "Host surface on"
          : "Host surface off",
        href: "#fixture",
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
          path: "/[namespace]/settings/fixture",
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
            ? "/settings/fixture"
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
      searchName: "Host page",
    };
    return [
      page,
      ...(variant === "any"
        ? [
            {
              id: "fixture_namespace_settings",
              path: "/[namespace]/settings/fixture",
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
