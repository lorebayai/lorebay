import { host } from "@host";
import { notFound } from "next/navigation";

import { getLink } from "../../api/keys";
import {
  getFile,
  getGoal,
  getKnowledge,
  getNamespaceRequest,
  getRequest,
  getSpace,
  getTask,
} from "../../api/objects";
import { matchRoute, routePath, routes } from "../../routes";
import { requestAddress, webAddress } from "../../server/address";
import { call, WebApiError } from "../../server/caller";
import { gate } from "../../server/gate";
import { pageNamespace } from "../../server/namespace";
import {
  AccountStoreUnreachable,
  endSessionOnRefusal,
  requireViewer,
} from "../../server/session";
import { LinkNoticeView } from "../../shell/link-notice/link-notice-view";
import { AddressStateView } from "../../shell/not-found/address-state-view";
import { requestCommands } from "../../tables/request-commands";
import { DrawnNamespace } from "../layouts/current-namespace";
import { readCheckFile, readFilePath } from "./notice-files";

type ObjectKind = "space" | "goal" | "task" | "request" | "knowledge" | "file";
type Scope = { namespace: string; space: string };
type ObjectRef =
  | { kind: ObjectKind; key: string; title: string; space?: string }
  | { kind: "suggestion"; key: string; space?: string };
type Notice = {
  object?: ObjectRef;
  decide?: ReturnType<typeof requestCommands>;
};

function numberParam(query: URLSearchParams, name: string): number | undefined {
  const text = query.get(name);
  if (!text || !/^[1-9][0-9]*$/u.test(text)) return undefined;
  const number = Number(text);
  return Number.isSafeInteger(number) ? number : undefined;
}

function relativePath(path: string): string {
  const prefix = new URL(host.bases.web).pathname.replace(/\/+$/u, "");
  if (path === prefix) return "/";
  return path.startsWith(prefix + "/") ? path.slice(prefix.length) : path;
}

function requestLink(link: string | undefined): string | undefined {
  if (!link) return undefined;
  const base = new URL(host.bases.web);
  const expanded =
    link.startsWith("/") || link.includes("://") ? link : `https://${link}`;
  const target = URL.parse(expanded, base);
  if (!target || target.host !== base.host) return undefined;
  const match = matchRoute(relativePath(target.pathname));
  if (match?.id !== "request_link") return undefined;
  return webAddress(host.bases, routePath("request_link", match.params)).href;
}

async function spaceName(scope: Scope): Promise<string> {
  return (await call(getSpace, scope)).name;
}

async function requestNotice(
  namespace: string,
  space: string | undefined,
  reference: string,
  shortLink?: string,
): Promise<Notice> {
  const request = space
    ? await call(getRequest, { namespace, space, request: reference })
    : await call(getNamespaceRequest, { namespace, request: reference });
  const link = shortLink ?? requestLink(request.link);
  const key = request.key ?? request.id;
  const slug = request.space?.slug;
  return {
    object: {
      kind: "request",
      key,
      title: request.target.title,
      space: slug ? await spaceName({ namespace, space: slug }) : undefined,
    },
    decide: link
      ? requestCommands(request, link)
      : request.key && slug
        ? requestCommands(request, request.key, `${namespace}/${slug}`)
        : undefined,
  };
}

async function readObject(
  kind: "goal" | "task" | "knowledge" | "file",
  scope: Scope,
  ref: string,
  query: URLSearchParams,
): Promise<Notice> {
  switch (kind) {
    case "goal": {
      const goal = await call(getGoal, {
        ...scope,
        goal: ref,
        v: numberParam(query, "v"),
      });
      return {
        object: {
          kind,
          key: goal.key,
          title: goal.title,
          space: await spaceName(scope),
        },
      };
    }
    case "task": {
      const task = await call(getTask, {
        ...scope,
        task: ref,
        attempt: numberParam(query, "v"),
      });
      return {
        object: {
          kind,
          key: task.key,
          title: task.title,
          space: task.space.name,
        },
      };
    }
    case "knowledge": {
      const entry = await call(getKnowledge, {
        ...scope,
        entry: ref,
        r: numberParam(query, "r"),
      });
      return {
        object: {
          kind,
          key: entry.key,
          title: entry.name,
          space: await spaceName(scope),
        },
      };
    }
    case "file": {
      const file = await call(getFile, {
        ...scope,
        file: ref,
        v: numberParam(query, "v"),
      });
      return {
        object: {
          kind,
          key: file.key,
          title: file.title ?? file.name,
          space: await spaceName(scope),
        },
      };
    }
  }
}

async function spaceNotice(
  scope: Scope,
  leadRequired = false,
): Promise<Notice> {
  const space = await call(getSpace, scope);
  if (leadRequired && space.role !== "owner" && space.role !== "admin")
    notFound();
  return { object: { kind: "space", key: space.slug, title: space.name } };
}

const shortLinks = {
  request_link: "request",
  goal_link: "goal",
  step_up_link: "step_up_hand_off",
  consent_link: "consent_hand_off",
  task_link: "task",
  space_link: "space",
  knowledge_link: "knowledge",
  file_link: "file",
  suggestion_link: "suggestion",
} as const;

async function shortNotice(
  id: keyof typeof shortLinks,
  token: string,
  query: URLSearchParams,
): Promise<Notice> {
  const namespace = await pageNamespace();
  const link = await call(getLink, {
    namespace: namespace.slug,
    token,
    v: numberParam(query, "v"),
    r: numberParam(query, "r"),
    compare: query.get("compare") ?? undefined,
  });
  if (link.kind !== shortLinks[id]) notFound();
  if (link.kind === "step_up_hand_off" || link.kind === "consent_hand_off")
    return {};

  const scope = link.space && {
    namespace: link.namespace.slug,
    space: link.space.slug,
  };
  if (link.kind === "request") {
    const shortLink = webAddress(
      host.bases,
      routePath("request_link", { token }),
    ).href;
    return requestNotice(
      link.namespace.slug,
      scope?.space,
      link.key ?? link.id,
      shortLink,
    );
  }
  if (!scope) notFound();
  if (link.kind === "space") return spaceNotice(scope);
  if (link.kind === "suggestion") {
    return {
      object: {
        kind: "suggestion",
        key: link.key,
        space: link.space?.name ?? (await spaceName(scope)),
      },
    };
  }
  if (link.kind === "task")
    return readObject(link.kind, scope, link.key, query);
  return readObject(link.kind, scope, link.key ?? link.id, query);
}

async function resolveNotice(
  match: NonNullable<ReturnType<typeof matchRoute>>,
  query: URLSearchParams,
  leadRequired: boolean,
): Promise<Notice> {
  const { id, params } = match;
  const { namespace, space, key, path, check, name, token } = params;
  if (token && Object.hasOwn(shortLinks, id))
    return shortNotice(id as keyof typeof shortLinks, token, query);

  if (!namespace || !space) return {};

  const scope = { namespace, space };
  switch (id) {
    case "goal":
    case "goal_history":
    case "goal_live":
      if (!key) notFound();
      return readObject("goal", scope, key, query);
    case "task":
    case "task_live":
      if (!key) notFound();
      return readObject("task", scope, key, query);
    case "request":
      if (!key) notFound();
      return requestNotice(namespace, space, key);
    case "knowledge":
      return path
        ? readObject("knowledge", scope, path, query)
        : spaceNotice(scope);
    case "file": {
      if (!path) notFound();
      const file = await readFilePath(scope, path, numberParam(query, "v"));
      return {
        object: {
          kind: "file",
          key: file.key,
          title: file.title ?? file.name,
          space: await spaceName(scope),
        },
      };
    }
    case "goal_check_file": {
      if (!key || !check || !name) notFound();
      const file = await readCheckFile(
        scope,
        key,
        check,
        name,
        numberParam(query, "v"),
      );
      return {
        object: {
          kind: "file",
          key: file.key,
          title: file.title ?? file.name,
          space: await spaceName(scope),
        },
      };
    }
    default:
      return spaceNotice(scope, leadRequired);
  }
}

function isOutage(error: unknown): boolean {
  return (
    error instanceof AccountStoreUnreachable ||
    (error instanceof WebApiError &&
      (error.kind !== "problem" || error.status >= 500 || error.status === 429))
  );
}

export default async function LinkNoticePage() {
  const address = await requestAddress();
  const parsed = new URL(address, host.bases.web);
  const match = matchRoute(relativePath(parsed.pathname));
  if (!match) notFound();

  const { frame, audience } = routes[match.id];
  const full = new URL(
    parsed.pathname + parsed.search,
    new URL(host.bases.web).origin,
  );
  const page = await (async () => {
    await requireViewer(address);
    const access = await gate(match.id);
    const namespace = frame === "shell" ? await pageNamespace() : undefined;
    const notice = await resolveNotice(
      match,
      parsed.searchParams,
      access.kind === "open" && audience === "space_lead",
    );
    return { kind: "ready" as const, namespace, notice };
  })().catch((error: unknown) => {
    endSessionOnRefusal(error, address);
    if (
      error instanceof WebApiError &&
      error.kind === "problem" &&
      (error.code === "not_found.generic" ||
        error.code === "validation.failed" ||
        error.status === 403)
    )
      notFound();
    if (!isOutage(error)) throw error;
    return {
      kind: "failed" as const,
      detail: error instanceof WebApiError ? error.detail : undefined,
    };
  });
  if (page.kind === "failed")
    return (
      <AddressStateView
        state="error"
        outside={frame === "standalone" ? "standalone" : undefined}
        detail={page.detail}
        retryHref={full.href}
      />
    );
  return (
    <>
      {page.namespace && (
        <DrawnNamespace id={page.namespace.id} address={address} />
      )}
      <LinkNoticeView {...page.notice} address={full.href} frame={frame} />
    </>
  );
}
