import {
  createServer,
  type IncomingMessage,
  type ServerResponse,
} from "node:http";
import { once } from "node:events";
import { json as readBody } from "node:stream/consumers";
import { discoverySchema } from "@lorebay/web/api";
import { answerSecondStep, type SecondStep } from "./second-step-backend";

export type Variant =
  | "rail"
  | "any"
  | "signed_out"
  | "permission"
  | "mode"
  | "static"
  | "space_mode"
  | "settings"
  | "second-step"
  | "second-step-plain"
  | "hosted";
const initial = (extraProblem?: string) => ({
  page: true,
  extra: false,
  extraProblem,
  redirect: false,
  unknown: false,
  settingsPermission: true,
  settingsCore: true,
  settingsAccess: true,
  discoveryUnavailable: false,
  recovery: true,
  botCheck: false,
  oidc: true,
  signUpMode: "hosted" as "hosted" | "run",
  recoveryMode: "hosted" as "hosted" | "run",
  linkUsed: false,
  usedRecoveryCodes: [] as string[],
  usernameConfirmed: true,
  password: undefined as string | undefined,
  secondStep: "off" as SecondStep,
  secondStepLock: undefined as { retryAt?: string } | undefined,
  backupCodesOffered: true,
  setupFinish: undefined as "other" | "no-answer" | undefined,
  refusal: undefined as string | undefined,
  shortLinks: false,
  gatewayRefuses: false,
});
type SecondStepCall = Parameters<typeof answerSecondStep>[1];

async function answerSignIn(
  request: IncomingMessage,
  response: ServerResponse,
  login: string,
  password: string | undefined,
  linkUsed: boolean,
): Promise<void> {
  const body = (await readBody(request)) as {
    method?: string;
    login?: string;
    password?: string;
    recovery_expires_at?: string;
  };
  const recovery = body.method === "hosted";
  if (recovery && linkUsed) {
    response.writeHead(401, { "Content-Type": "application/problem+json" });
    response.end(JSON.stringify({ code: "sign_in.failed" }));
    return;
  }
  const wrong =
    body.login !== login ||
    (password !== undefined && body.password !== password);
  if (!recovery && wrong) {
    response.writeHead(401, { "Content-Type": "application/problem+json" });
    response.end(JSON.stringify({ code: "sign_in.failed" }));
    return;
  }
  const now = new Date().toISOString();
  const token = `e30.${Buffer.from(JSON.stringify({ sub: "viewer" })).toString("base64url")}.signature`;
  response.writeHead(200, { "Content-Type": "application/json" });
  response.end(
    JSON.stringify({
      outcome: "done",
      session: {
        id: "session",
        method: recovery ? "recovery" : "password",
        signed_in_at: now,
        new_device: false,
      },
      ...(recovery
        ? {
            recovery_reference: "reference-1",
            recovery_expires_at: body.recovery_expires_at,
          }
        : {
            access_token: token,
            refresh_token: "refresh",
            expires_at: new Date(Date.now() + 3_600_000).toISOString(),
          }),
    }),
  );
}

/** Serves the fixture's API, which signs in only the person whose login is `login`. */
export async function startBackend(
  variant: Variant,
  login: string,
  extraProblem?: string,
) {
  let web = "";
  const state = initial(extraProblem);
  const counts = {
    payload: 0,
    extra: 0,
    namespace: 0,
    signOut: 0,
    startSetup: 0,
    finishSetup: 0,
  };
  const calls: unknown[] = [];
  const namespace = {
    id: "tenant",
    slug: "sample-team",
    name: "Rowanfield",
    kind: "org",
  };
  const server = createServer((request, response) => {
    const path = new URL(request.url ?? "/", "http://localhost").pathname;
    const json = (body: unknown) => {
      response.setHeader("Content-Type", "application/json");
      return response.end(JSON.stringify(body));
    };
    if (path === "/v1/discovery" && state.discoveryUnavailable) {
      response.statusCode = 503;
      return json({
        code: "server.unavailable",
        detail: "Discovery is unavailable.",
      });
    }
    if (path === "/v1/discovery")
      return json(
        discoverySchema.parse({
          edition: "fixture",
          bases: { web, api: origin, mcp: origin + "/mcp", previews: null },
          surfaces: [
            "web",
            "web_api",
            "sign_in",
            "search_by_name",
            ...(variant === "hosted"
              ? ["profile", ...(state.oidc ? ["social_sign_in"] : [])]
              : []),
            ...(variant === "hosted" ? ["sign_up"] : []),
            ...(variant === "hosted" && state.recovery ? ["recovery"] : []),
            ...(variant.startsWith("second-step")
              ? ["sign_in_security", "second_step"]
              : []),
            ...(variant === "settings"
              ? [
                  "me_tab",
                  "namespace_settings",
                  ...(state.settingsCore
                    ? [
                        "profile",
                        "sign_in_security",
                        "notifications",
                        "appearance",
                        "tokens",
                        "members",
                        "audit_log",
                        "agent_registry",
                        "webhooks",
                        "api_reference",
                      ]
                    : []),
                ]
              : []),
            ...(variant === "space_mode" ? ["space_pages"] : []),
            ...(state.shortLinks ? ["short_links"] : []),
            ...(state.page ? ["fixture_surface"] : []),
            ...(state.extra ? ["fixture_extra"] : []),
          ],
          capabilities: {
            sign_up: variant === "hosted" ? "open" : null,
            flow_modes: {
              sign_up: variant === "hosted" ? state.signUpMode : "run",
              recovery: variant === "hosted" ? state.recoveryMode : "run",
              email_change: "run",
              social_sign_in: "run",
              session_token: variant === "hosted" ? "hosted" : "run",
            },
            account: variant.startsWith("second-step")
              ? ["password", "second_step"]
              : ["password"],
            sign_in_methods: {
              password: true,
              email_link: false,
              oidc:
                variant === "hosted" && state.oidc
                  ? [
                      { id: "google", name: "Google" },
                      { id: "github", name: "GitHub" },
                    ]
                  : [],
              device_code: false,
            },
            bot_check: state.botCheck
              ? { provider: "turnstile", site_key: "fixture" }
              : null,
            notifier_channels: [],
            many_orgs: false,
            create_org: false,
            org_join_prompt: false,
            limits_shown: false,
            preview_kinds: [],
            search_ranking: false,
          },
          extensions: [],
          commands: [],
        }),
      );
    if (state.refusal && request.headers.authorization) {
      response.writeHead(401, { "Content-Type": "application/problem+json" });
      return response.end(JSON.stringify({ code: state.refusal }));
    }
    if (path === "/v1/me/profile" && request.method === "GET") {
      const token = request.headers.authorization?.replace(/^Bearer\s+/iu, "");
      const payload = token?.split(".")[1];
      let sub = "viewer";
      if (payload) {
        try {
          const decoded = JSON.parse(
            Buffer.from(payload, "base64url").toString("utf8"),
          ) as { sub?: unknown };
          if (typeof decoded.sub === "string") sub = decoded.sub;
        } catch {
          sub = "viewer";
        }
      }
      const profileEmail =
        sub === "another"
          ? "jordan@rowanfield.example"
          : sub === "long"
            ? "aleksandra.wisniewska-kowalczyk.engineering-operations@rowanfield-international.example"
            : "elena@rowanfield.example";
      return json({
        id: sub,
        name: "Elena Ortiz",
        username: "elena",
        username_confirmed: state.usernameConfirmed,
        email: profileEmail,
        email_change: null,
        time_zone: "Europe/Lisbon",
        photo: null,
        updated_at: "2026-12-16T00:00:00Z",
      });
    }
    if (path === "/v1/me/sessions/refresh") {
      response.writeHead(401, { "Content-Type": "application/problem+json" });
      return response.end(JSON.stringify({ code: "session.ended" }));
    }
    if (path === "/v1/me/appearance")
      return json({
        theme: "device",
        motion: "device",
        text: "standard",
        underline_links: false,
        single_key_shortcuts: false,
        time_zone_offered: null,
        language: null,
        revision: 1,
        ...(request.method === "PATCH" ? { outcome: "done" } : {}),
      });
    if (path === "/v1/me/sessions" && request.method === "POST") {
      void answerSignIn(
        request,
        response,
        login,
        state.password,
        state.linkUsed,
      );
      return;
    }
    if (path === "/v1/me/sessions")
      return json({
        items: [
          {
            browser: "firefox",
            system: "linux",
            last_signed_in_at: new Date().toISOString(),
            current: true,
            session: "session",
            second_step_passed_at: null,
          },
        ],
        next_cursor: null,
      });
    if (path === "/v1/me/identities")
      return json({ password: { set_at: null }, identities: [] });
    if (path === "/v1/fixture/second-step") {
      void (readBody(request) as Promise<SecondStepCall>).then((input) => {
        if (input.call === "start") counts.startSetup++;
        if (input.call === "finish") {
          counts.finishSetup++;
          if (state.setupFinish === "no-answer") {
            response.destroy();
            return;
          }
          if (state.setupFinish === "other") {
            return json({
              kind: "refused",
              code: "unavailable",
              reason: "other",
              sentence: "Sign in again before you change your authenticator.",
            });
          }
        }
        const { step, answer } = answerSecondStep(
          state.secondStep,
          input,
          web,
          state.secondStepLock,
          state.backupCodesOffered,
        );
        state.secondStep = step;
        json(answer);
      });
      return;
    }
    if (path === "/v1/sign-in" && request.method === "DELETE") {
      counts.signOut++;
      return json({ outcome: "done" });
    }
    if (path === "/v1/me/password") {
      void readBody(request).then((body) => {
        const key = request.headers["idempotency-key"];
        const repeated = calls.some(
          (call) => (call as { key?: unknown }).key === key,
        );
        const { password: next } = body as { password?: string };
        const lost = calls.some(
          (call) =>
            (call as { body?: { password?: string } }).body?.password ===
            "answer-lost",
        );
        calls.push({ call: "changePassword", body, key });
        const refusal =
          next === "used-already"
            ? {
                status: 422,
                code: "password.unchanged",
                detail: "Choose a password you don't use here already.",
              }
            : next === "ended-at-save"
              ? { status: 401, code: "session.ended" }
              : next === "held-at-second-step"
                ? { status: 403, code: "session.second_step_required" }
                : next === "answer-lost" && !repeated
                  ? // The lost save went through, so a new key finds the proof spent.
                    lost
                    ? { status: 403, code: "session.fresh_sign_in_required" }
                    : { status: 500, code: "server.internal" }
                  : undefined;
        if (!refusal) {
          state.password = next;
          return json({
            outcome: "done",
            ended: { browsers: 1, cli_sign_ins: 1, tokens: 0 },
          });
        }
        response.writeHead(refusal.status, {
          "Content-Type": "application/problem+json",
        });
        response.end(JSON.stringify(refusal));
      });
      return;
    }
    if (path === "/v1/fixture/recovery-state" && request.method === "GET") {
      const code =
        new URL(request.url ?? "/", "http://localhost").searchParams.get(
          "code",
        ) ?? "";
      return json({ used: state.usedRecoveryCodes.includes(code) });
    }
    if (path === "/v1/fixture/account") {
      void readBody(request).then((call) => {
        calls.push(call);
        // The account store keeps the password a confirmed sign-up chose.
        const { form } = call as {
          form?: {
            step?: string;
            kind?: string;
            code?: string;
            password?: string;
          };
        };
        if (form?.step === "confirm_link" && form.password)
          state.password = form.password;
        if (
          form?.step === "confirm_link" &&
          form.kind === "recovery" &&
          form.code
        )
          state.usedRecoveryCodes.push(form.code);
        json({});
      });
      return;
    }
    if (path === "/v1/namespaces") {
      if (state.gatewayRefuses) {
        response.writeHead(403, { "Content-Type": "text/html" });
        return response.end("<h1>Forbidden</h1>");
      }
      counts.namespace++;
      return json({ items: [{ ...namespace, waiting: 0 }], next_cursor: null });
    }
    if (path === "/v1/namespaces/sample-team") {
      counts.namespace++;
      return json({
        ...namespace,
        permissions: [
          "read_tenant",
          ...(variant === "settings" && state.settingsPermission
            ? ["fixture_settings"]
            : []),
          ...(variant === "settings" && state.settingsAccess
            ? ["fixture_access"]
            : []),
          ...(variant === "space_mode" ? ["read_content"] : []),
          ...(state.redirect ? ["fixture_redirect"] : []),
          ...(state.unknown ? ["fixture_unknown"] : []),
        ],
      });
    }
    if (path === "/v1/namespaces/sample-team/spaces")
      return json({
        items: ["first", "second"].map((slug) => ({
          id: slug,
          slug,
          name: slug === "first" ? "Customer research" : "Crew launch",
          role: "contributor",
          visibility: "open",
          about: null,
          counts: {
            people: 2,
            agents: 0,
            by_role: { owner: 1, contributor: 1, admin: 0, viewer: 0 },
            tasks: 0,
            knowledge: 0,
            files: 0,
          },
          member_preview: [],
        })),
        next_cursor: null,
      });
    if (path === "/v1/namespaces/sample-team/requests")
      return json({ counts: {} });
    if (path === "/v1/fixture") return json({ counter: ++counts.payload });
    if (path === "/v1/fixture/extra") {
      if (state.extraProblem !== undefined) {
        response.writeHead(409, { "Content-Type": "application/problem+json" });
        return response.end(state.extraProblem);
      }
      return json({ counter: ++counts.extra });
    }
    response.statusCode = 404;
    json({ code: "not_found.generic" });
  });
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  const address = server.address();
  if (!address || typeof address === "string")
    throw new Error("Missing fixture address");
  const origin = `http://127.0.0.1:${String(address.port)}`;
  return {
    origin,
    counts,
    calls,
    setWeb(value: string) {
      web = value;
    },
    set(value: Partial<typeof state>) {
      Object.assign(state, value);
    },
    reset() {
      Object.assign(state, initial(extraProblem));
      counts.payload = 0;
      counts.extra = 0;
      counts.namespace = 0;
      counts.signOut = 0;
      counts.startSetup = 0;
      counts.finishSetup = 0;
      calls.length = 0;
    },
    async close() {
      server.closeAllConnections();
      await new Promise<void>((resolve, reject) =>
        server.close((error) => {
          if (error) reject(error);
          else resolve();
        }),
      );
    },
  };
}
