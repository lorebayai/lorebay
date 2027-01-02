"use server";

import { host } from "@host";
import { cookies } from "next/headers";
import { z } from "zod";

import {
  createToken,
  deleteCliSignIn,
  revokeToken,
  tokenExpiry,
  tokenGrant,
  type CliSignInRecord,
  type PersonalTokenRecord,
} from "../../api/accounts";
import { isReleased } from "../../capabilities";
import { routePath } from "../../routes";
import { requestAddress, webAddress } from "../../server/address";
import { call, WebApiError } from "../../server/caller";
import { startDevice } from "../../server/device";
import { readDiscovery, readReleasedSurfaces } from "../../server/discovery";
import {
  clearFreshChallenge,
  freshChallengeCookie,
  freshReturnCookie,
  takeFreshChallenge,
} from "../../server/fresh-challenge";
import { readProfile } from "../../server/frame";
import { gate } from "../../server/gate";
import { requireViewer } from "../../server/session";
import type { SessionCookies } from "../../server/session-cookie";
import type { WebMessageKey } from "../../../messages";
import type { ActionResult } from "../../shell/action-result";
import { emailSignInOnly } from "../auth/account-entry";
import {
  endReplacedSession,
  liveCookies,
  mergeCookieChanges,
} from "../auth/auth-action";
import { answerAction } from "./answer-action";

async function inPageNamespace(path: string) {
  const { searchParams } = new URL(await requestAddress(), host.bases.web);
  const namespace = searchParams.get("namespace");
  return namespace
    ? `${path}?namespace=${encodeURIComponent(namespace)}`
    : path;
}

const tokenNameSchema = z
  .string()
  .min(1)
  .max(64)
  .regex(/^[a-z0-9-]+$/u);

const returnPathSchema = z
  .string()
  .min(1)
  .refine(
    (value) => value === routePath("settings_tokens"),
    "Unexpected return path",
  );

const createTokenInput = z.object({
  viewerId: z.string().min(1),
  idempotencyKey: z.uuidv7(),
  returnPath: returnPathSchema,
  namespaceId: z.uuid(),
  spaceId: z.uuid().nullable(),
  name: tokenNameSchema,
  can: tokenGrant,
  expires: tokenExpiry,
});

const verifyAndCreateTokenInput = createTokenInput.extend({
  password: z.string().min(1),
  resumeKey: z.uuidv7().optional(),
});

const revokeTokenInput = z.object({
  viewerId: z.string().min(1),
  idempotencyKey: z.uuidv7(),
  returnPath: returnPathSchema,
  namespaceId: z.uuid(),
  tokenId: z.uuid(),
});

const signOutCliInput = z.object({
  viewerId: z.string().min(1),
  idempotencyKey: z.uuidv7(),
  returnPath: returnPathSchema,
  namespaceId: z.uuid(),
  cliSignInId: z.uuid(),
});

export type CreatedTokenPayload = {
  readonly outcome: "done" | "waiting";
  readonly token: PersonalTokenRecord;
  readonly secret?: string;
};

export type CreateTokenActionResult = ActionResult<CreatedTokenPayload> & {
  retryAt?: string;
  stage?: "proof" | "create";
};

async function requireTokenAccess(
  viewerId: string,
  returnPath: string,
  requireTokensSurface: boolean,
) {
  const viewer = await requireViewer(await inPageNamespace(returnPath));
  if (viewer.userId !== viewerId) {
    throw new WebApiError(409, "viewer.changed", "problem");
  }
  const [access, released] = await Promise.all([
    gate("settings_tokens"),
    readReleasedSurfaces(),
  ]);
  if (
    access.kind !== "open" ||
    (requireTokensSurface && !isReleased("tokens", released))
  ) {
    throw new WebApiError(501, "server.feature_unsupported", "problem");
  }
  return viewer;
}

function toCreatedPayload(
  answer: z.output<typeof createToken.answer>,
): CreatedTokenPayload {
  return {
    outcome: answer.outcome,
    token: {
      id: answer.id,
      name: answer.name,
      space: answer.space,
      can: answer.can,
      created_at: answer.created_at,
      expires_at: answer.expires_at,
      last_used_at: answer.last_used_at,
      state: answer.state,
      reason: answer.reason,
    },
    ...(answer.secret !== undefined ? { secret: answer.secret } : {}),
  };
}

function cookieSnapshot(
  store: Awaited<ReturnType<typeof cookies>>,
): SessionCookies {
  return Object.fromEntries(
    store.getAll().map(({ name, value }) => [name, value]),
  );
}

export async function createTokenAction(
  raw: z.input<typeof createTokenInput>,
): Promise<CreateTokenActionResult> {
  const parsed = createTokenInput.safeParse(raw);
  if (!parsed.success) {
    return {
      ok: false,
      code: "validation.failed",
      messageKey: "web.account.tokens.feedback.checkInput",
    };
  }
  const {
    viewerId,
    idempotencyKey,
    returnPath,
    namespaceId,
    spaceId,
    name,
    can,
    expires,
  } = parsed.data;
  const result = await answerAction(
    async (): Promise<
      { created: CreatedTokenPayload } | { freshRequired: WebApiError }
    > => {
      await requireTokenAccess(viewerId, returnPath, true);
      try {
        const answer = await call(
          createToken,
          { namespace: namespaceId, name, space: spaceId, can, expires },
          { idempotencyKey },
        );
        return { created: toCreatedPayload(answer) };
      } catch (error) {
        if (
          error instanceof WebApiError &&
          error.code === "session.fresh_sign_in_required"
        ) {
          const challenge = freshChallengeCookie(error);
          if (challenge) (await cookies()).set(challenge);
          return { freshRequired: error };
        }
        throw error;
      }
    },
    { messageKey: "web.account.tokens.feedback.createFailed" },
  );

  if (!result.ok) {
    if (result.code === "viewer.changed") {
      return {
        ok: false,
        code: result.code,
        messageKey: "web.account.tokens.feedback.viewerChanged",
      };
    }
    const fieldDetail = result.fieldErrors?.[0]?.detail;
    return {
      ok: false,
      code: result.code,
      detail: fieldDetail ?? result.detail,
      messageKey: fieldDetail ? undefined : result.messageKey,
    };
  }
  if ("created" in result.value) {
    return { ok: true, value: result.value.created };
  }
  return {
    ok: false,
    code: "session.fresh_sign_in_required",
    detail: result.value.freshRequired.detail,
  };
}

function tokenResumeNext(returnPath: string, resumeKey?: string): string {
  const url = webAddress(host.bases, returnPath);
  if (resumeKey) url.searchParams.set("resume", resumeKey);
  return `${url.pathname}${url.search}`;
}

export async function verifyAndCreateTokenAction(
  raw: z.input<typeof verifyAndCreateTokenInput>,
): Promise<CreateTokenActionResult> {
  const parsed = verifyAndCreateTokenInput.safeParse(raw);
  if (!parsed.success) {
    return {
      ok: false,
      code: "validation.failed",
      messageKey: "web.account.tokens.feedback.checkInput",
    };
  }
  const {
    viewerId,
    idempotencyKey,
    returnPath,
    namespaceId,
    spaceId,
    name,
    can,
    expires,
    password,
    resumeKey,
  } = parsed.data;
  const proofState = { verified: false };

  const result = await answerAction(
    async (): Promise<
      | { created: CreatedTokenPayload }
      | {
          stage: "proof";
          code: string;
          messageKey?: WebMessageKey;
          detail?: string;
          retryAt?: string;
        }
    > => {
      const viewer = await requireTokenAccess(viewerId, returnPath, true);
      const discovery = await readDiscovery();
      if (
        !discovery.capabilities.sign_in_methods.password ||
        discovery.capabilities.flow_modes.session_token !== "run" ||
        discovery.capabilities.bot_check !== null
      ) {
        return { stage: "proof", code: "sign_in.failed" };
      }
      const profile = await readProfile();
      const login = emailSignInOnly(discovery)
        ? profile.email
        : (profile.email ?? (profile.username || null));
      if (!login) {
        return { stage: "proof", code: "sign_in.failed" };
      }

      const store = await cookies();
      const snapshot = cookieSnapshot(store);
      const freshChallenge = takeFreshChallenge(snapshot);
      const { result: answer, change } = await startDevice(() =>
        host.auth.signIn({
          method: "password",
          login,
          password,
          next: returnPath,
          freshChallenge,
          reauthenticate: true,
        }),
      );

      if (answer.kind === "refused") {
        for (const cookie of answer.changes?.cookies ?? []) {
          store.set(cookie);
        }
        return {
          stage: "proof",
          code: answer.code,
          messageKey: answer.messageKey,
          detail: answer.messageKey ? undefined : answer.sentence,
          retryAt: answer.retryAt,
        };
      }

      if (answer.kind === "next_page" && answer.page === "second_step") {
        const resumeNext = tokenResumeNext(returnPath, resumeKey);
        if (answer.changes) {
          const pendingSession = await host.session.read(
            liveCookies(answer.changes.cookies),
          );
          if (
            pendingSession.kind !== "signed_in" ||
            pendingSession.userId !== viewer.userId
          ) {
            await host.auth
              .signOut(liveCookies(answer.changes.cookies))
              .catch(() => undefined);
            return { stage: "proof", code: "sign_in.failed" };
          }
          const replaced = await endReplacedSession(snapshot);
          for (const cookie of mergeCookieChanges(
            replaced,
            answer.changes,
            change,
          )) {
            store.set(cookie);
          }
          store.set(clearFreshChallenge());
        }
        store.set(
          freshReturnCookie({ viewerId: viewer.userId, next: resumeNext }),
        );
        return { stage: "proof", code: "session.second_step_required" };
      }

      if (answer.kind !== "signed_in") {
        return { stage: "proof", code: "sign_in.failed" };
      }

      const newSession = await host.session.read(
        liveCookies(answer.changes.cookies),
      );
      if (
        newSession.kind !== "signed_in" ||
        newSession.userId !== viewer.userId
      ) {
        await host.auth
          .signOut(liveCookies(answer.changes.cookies))
          .catch(() => undefined);
        return { stage: "proof", code: "sign_in.failed" };
      }

      const replaced = await endReplacedSession(snapshot);
      for (const cookie of mergeCookieChanges(
        replaced,
        answer.changes,
        change,
      )) {
        store.set(cookie);
      }
      store.set(clearFreshChallenge());
      proofState.verified = true;

      let created;
      try {
        // Pass the newly minted access token explicitly because React cache() memoized the old session.
        created = await call(
          createToken,
          { namespace: namespaceId, name, space: spaceId, can, expires },
          { token: newSession.accessToken, idempotencyKey },
        );
      } catch (error) {
        if (
          error instanceof WebApiError &&
          error.code === "session.second_step_required"
        ) {
          store.set(
            freshReturnCookie({
              viewerId: viewer.userId,
              next: tokenResumeNext(returnPath, resumeKey),
            }),
          );
          return { stage: "proof", code: "session.second_step_required" };
        }
        throw error;
      }
      return { created: toCreatedPayload(created) };
    },
    { messageKey: "web.account.tokens.feedback.createFailed" },
  );

  if (!result.ok) {
    if (result.code === "viewer.changed") {
      return {
        ok: false,
        code: result.code,
        stage: "create",
        messageKey: "web.account.tokens.feedback.viewerChanged",
      };
    }
    const fieldDetail = result.fieldErrors?.[0]?.detail;
    return {
      ok: false,
      code: result.code,
      stage: proofState.verified ? "create" : "proof",
      detail: fieldDetail ?? result.detail,
      messageKey: fieldDetail ? undefined : result.messageKey,
    };
  }
  if ("created" in result.value) {
    return { ok: true, value: result.value.created };
  }
  return {
    ok: false,
    stage: result.value.stage,
    code: result.value.code,
    detail: result.value.detail,
    messageKey: result.value.messageKey,
    ...(result.value.retryAt !== undefined
      ? { retryAt: result.value.retryAt }
      : {}),
  };
}

export async function revokeTokenAction(
  raw: z.input<typeof revokeTokenInput>,
): Promise<ActionResult<PersonalTokenRecord>> {
  const parsed = revokeTokenInput.safeParse(raw);
  if (!parsed.success) {
    return {
      ok: false,
      code: "validation.failed",
      messageKey: "web.account.tokens.feedback.revokeFailed",
    };
  }
  const { viewerId, idempotencyKey, returnPath, namespaceId, tokenId } =
    parsed.data;
  const result = await answerAction(
    async () => {
      await requireTokenAccess(viewerId, returnPath, true);
      const answer = await call(
        revokeToken,
        { namespace: namespaceId, token: tokenId },
        { idempotencyKey },
      );
      return {
        id: answer.id,
        name: answer.name,
        space: answer.space,
        can: answer.can,
        created_at: answer.created_at,
        expires_at: answer.expires_at,
        last_used_at: answer.last_used_at,
        state: answer.state,
        reason: answer.reason,
      } satisfies PersonalTokenRecord;
    },
    { messageKey: "web.account.tokens.feedback.revokeFailed" },
  );
  if (!result.ok) {
    if (result.code === "viewer.changed") {
      return {
        ok: false,
        code: result.code,
        messageKey: "web.account.tokens.feedback.viewerChanged",
      };
    }
    return {
      ok: false,
      code: result.code,
      detail: result.detail,
      messageKey: result.messageKey,
    };
  }
  return result;
}

export async function signOutCliAction(
  raw: z.input<typeof signOutCliInput>,
): Promise<ActionResult<CliSignInRecord>> {
  const parsed = signOutCliInput.safeParse(raw);
  if (!parsed.success) {
    return {
      ok: false,
      code: "validation.failed",
      messageKey: "web.account.tokens.feedback.signOutFailed",
    };
  }
  const { viewerId, idempotencyKey, returnPath, namespaceId, cliSignInId } =
    parsed.data;
  const result = await answerAction(
    async () => {
      await requireTokenAccess(viewerId, returnPath, false);
      const answer = await call(
        deleteCliSignIn,
        { namespace: namespaceId, cli_sign_in: cliSignInId },
        { idempotencyKey },
      );
      return {
        id: answer.id,
        device: answer.device,
        created_at: answer.created_at,
        last_used_at: answer.last_used_at,
      } satisfies CliSignInRecord;
    },
    { messageKey: "web.account.tokens.feedback.signOutFailed" },
  );
  if (!result.ok) {
    if (result.code === "viewer.changed") {
      return {
        ok: false,
        code: result.code,
        messageKey: "web.account.tokens.feedback.viewerChanged",
      };
    }
    return {
      ok: false,
      code: result.code,
      detail: result.detail,
      messageKey: result.messageKey,
    };
  }
  return result;
}
