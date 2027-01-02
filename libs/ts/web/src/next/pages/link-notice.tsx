import {
  fileTombstoneText,
  type GoneFileFields,
} from "@lorebay/ui/file-tombstone";
import type { DirectorySpace } from "@lorebay/ui/space-card";
import type { Translate } from "@lorebay/ui/messages";
import type { ReactNode } from "react";
import { headers } from "next/headers";
import { getLocale, getTranslations } from "next-intl/server";

import {
  SettingsSection,
  SettingsReadFailure,
} from "../../shell/settings-section";
import { settingsRouteScope } from "../../routes/settings";
import { host } from "@host";
import { readPageNames } from "../../server/page-names";
import {
  redirectWithPageQuery,
  readPageRoutes,
} from "../../server/page-routes";
import { notFound, redirect } from "next/navigation";

import { getLink } from "../../api/keys";
import { isReleased } from "../../capabilities";
import {
  fileSelection,
  fileVersionParam,
  getSpaceFile,
  type FileAttachment,
} from "../../api/files";
import {
  getFile,
  getGoal,
  getKnowledge,
  getNamespaceRequest,
  getRequest,
  getTask,
} from "../../api/objects";
import {
  matchRoute,
  pageRoute,
  relativeWebPath,
  routePath,
  type RouteId,
} from "../../routes";
import { isPageRead, requestAddress, webAddress } from "../../server/address";
import { call, WebApiError } from "../../server/caller";
import { readReleasedSurfaces } from "../../server/discovery";
import {
  readDeletionPreview,
  type DeletionPreviewRead,
} from "../../server/account-deletion";
import { readFrameTimeZone, readProfile } from "../../server/frame";
import { actedBy } from "../../server/knowledge";
import { gate } from "../../server/gate";
import { pageNamespace } from "../../server/namespace";
import { requireViewer } from "../../server/session";
import {
  isBareSpaceRoute,
  readSpace,
  readSpaceAddress,
} from "../../server/space";
import {
  LinkNoticeView,
  type LinkNoticeViewProps,
  type NoticeWayBack,
} from "../../shell/link-notice/link-notice-view";
import {
  unavailableTitle,
  wayOnLabel,
} from "../../shell/link-notice/link-notice-words";
import { AddressStateView } from "../../shell/not-found/address-state-view";
import {
  newerChange,
  removedChange,
  serverChange,
} from "../../tables/notice-change";
import { routeIsVisible } from "../../shell/route-navigation";
import { requestNotice as noticeForRequest } from "../../tables/request-notice";
import { DrawnNamespace } from "../layouts/current-namespace";
import { MovedAddress } from "../layouts/moved-address";
import { isKnowledgeFile } from "./attached-file";
import { readFileVersion } from "../handlers/file-version";
import {
  inboxAddress,
  namespaceNotice,
  noticeWayBack,
} from "./notice-namespace";
import { DocumentRedirect } from "./document-redirect";
import { FileNoticeClient } from "./file-notice-client";
import { JoinSpaceClient } from "./join-space-client";
import { Messages } from "../messages";
import { directorySpace } from "./namespace-projection";
import {
  readRuleStepUp,
  normalRequestHref,
  requestLinkDestination,
} from "../../server/request-step-up";
import {
  RequestStepUpClient,
  RequestStepUpLost,
} from "./request-step-up-client";
import { AccountDeletionStepUpClient } from "./account-deletion-step-up-client";
import { StandaloneNoticeClient } from "./standalone-notice-client";
import { noteMovedSpace } from "./space-page";
import { guardedRead } from "./read-guard";

type Scope = { namespace: string; space: string };
type SpaceRead = Awaited<ReturnType<typeof readSpaceAddress>>;
type RouteMatch = NonNullable<ReturnType<typeof matchRoute>>;
export type Notice = Partial<
  Pick<
    LinkNoticeViewProps,
    "object" | "change" | "address" | "membershipRequired" | "back"
  >
>;

/** What a read found, and whose space or Inbox the notice's one button opens. */
type Found = Omit<Notice, "back"> & {
  within?: { namespace: string; space?: { slug: string; name: string } };
  /** The space has moved from the address the open tab holds. */
  moved?: boolean;
  join?: { namespace: string; space: DirectorySpace };
  switchNamespace?: string;
};

function noticeAttachment(attached: FileAttachment | null | undefined) {
  if (!attached) return undefined;
  const title =
    attached.kind === "check" ? attached.goal?.title : attached.entry?.name;
  return title === undefined
    ? undefined
    : { title, proposed: attached.kind === "proposal" };
}

async function fileNotice(
  {
    file,
    notKept,
  }: {
    file:
      | {
          key: string;
          title?: string;
          name: string;
          version?: number;
          attached_to?: FileAttachment | null;
        }
      | GoneFileFields;
    notKept?: string;
  },
  space: string,
): Promise<Found> {
  if ("tombstone" in file) {
    const [t, locale, timeZone] = await Promise.all([
      getTranslations(),
      getLocale(),
      readFrameTimeZone(),
    ]);
    return {
      change: serverChange(
        fileTombstoneText(t, file, { locale, timeZone, now: Date.now() }),
      ),
    };
  }
  const t = await getTranslations();
  return {
    object: {
      kind: "file",
      key: file.key,
      title: file.title ?? file.name,
      space,
      attachedTo: noticeAttachment(file.attached_to),
    },
    change:
      notKept !== undefined && file.version !== undefined
        ? serverChange(
            t("web.account.linkChange.versionNotKept", {
              asked: notKept,
              current: String(file.version),
            }),
          )
        : undefined,
  };
}

function numberParam(query: URLSearchParams, name: string): number | undefined {
  const text = query.get(name);
  if (!text || !/^[1-9][0-9]*$/u.test(text)) return undefined;
  const number = Number(text);
  return Number.isSafeInteger(number) ? number : undefined;
}

function noticeFileVersion(query: URLSearchParams, comparable = false) {
  if (comparable) {
    const selection = fileSelection(query);
    if (!selection) notFound();
    return selection.v;
  }
  const parsed = fileVersionParam(query);
  if (!parsed?.success) notFound();
  return parsed.data;
}

function relativePath(path: string): string {
  return relativeWebPath(host.bases.web, path);
}

/** Reads the space; a page load at its old slug or ID redirects, keeping the rest of the address. */
async function currentSpace(
  match: RouteMatch,
  scope: Scope,
  query: URLSearchParams,
  requestRef?: string,
): Promise<SpaceRead> {
  const space = await readSpaceAddress(
    scope.namespace,
    scope.space,
    !requestRef && isBareSpaceRoute(match.id, query),
  );
  if (space.slug !== scope.space) {
    const target = webAddress(
      host.bases,
      routePath(
        match.id,
        { ...match.params, space: space.slug },
        readPageRoutes(),
      ),
    );
    noteMovedSpace(target, scope.space, space);
    redirectWithPageQuery(host.bases.web, target.href, query);
  }
  return space;
}

async function readRequestForNotice(
  namespace: string,
  space: string | undefined,
  reference: string,
) {
  if (space) {
    try {
      return await call(getRequest, {
        namespace,
        space,
        request: reference,
      });
    } catch (error) {
      if (
        !(error instanceof WebApiError) ||
        (error.status !== 404 && error.status !== 403)
      )
        throw error;
    }
  }
  return call(getNamespaceRequest, { namespace, request: reference });
}

type PageNamespace = Awaited<ReturnType<typeof pageNamespace>>;

async function requestNotice(
  namespace: PageNamespace,
  space: string | undefined,
  reference: string,
): Promise<Found> {
  const request = await readRequestForNotice(namespace.id, space, reference);
  const t = await getTranslations();
  return {
    ...noticeForRequest(t, request, namespace.person_id),
    within: { namespace: namespace.slug, space: request.space ?? undefined },
  };
}

async function knowledgeNotice(
  scope: Scope,
  spaceName: string,
  ref: string,
  query: URLSearchParams,
): Promise<Found> {
  const r = numberParam(query, "r");
  const [entry, newest] = await Promise.all([
    call(getKnowledge, { ...scope, entry: ref, r }),
    r === undefined ? undefined : call(getKnowledge, { ...scope, entry: ref }),
  ]);
  const current = newest ?? entry;
  const opened = entry.version ?? r;
  const t = await getTranslations();
  const moved = entry.moved_notice ?? current.moved_notice;
  const newer =
    opened !== undefined && current.version != null && current.version > opened
      ? newerChange(t, current.version, opened)
      : undefined;
  const change =
    current.kind === "deletion" && current.provenance
      ? removedChange(
          t,
          await getLocale(),
          actedBy(current.provenance),
          current.provenance.at,
          await readFrameTimeZone(),
        )
      : moved
        ? newer
          ? {
              kind: "version" as const,
              title: moved,
              detail: newer.detail
                ? `${newer.title} ${newer.detail}`
                : newer.title,
            }
          : serverChange(moved)
        : newer;
  return {
    object: {
      kind: "knowledge",
      key: entry.key,
      title: entry.name,
      space: spaceName,
    },
    change,
  };
}

async function readObject(
  kind: "goal" | "task" | "knowledge" | "file",
  scope: Scope,
  spaceName: string,
  ref: string,
  query: URLSearchParams,
): Promise<Found> {
  switch (kind) {
    case "goal": {
      const goal = await call(getGoal, {
        ...scope,
        goal: ref,
        v: numberParam(query, "v"),
      });
      return {
        object: { kind, key: goal.key, title: goal.title, space: spaceName },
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
    case "knowledge":
      return knowledgeNotice(scope, spaceName, ref, query);
    case "file": {
      const result = await readFileVersion(
        (v) => call(getFile, { ...scope, file: ref, v }),
        noticeFileVersion(query),
      );
      return fileNotice(result, spaceName);
    }
  }
}

// An entry at the whole path wins over a file under its parent.
async function knowledgePathNotice(
  scope: Scope,
  spaceName: string,
  path: string,
  query: URLSearchParams,
): Promise<Found> {
  try {
    return await readObject("knowledge", scope, spaceName, path, query);
  } catch (error) {
    if (
      !(error instanceof WebApiError && error.status === 404) ||
      !isKnowledgeFile(path.split("/"))
    )
      throw error;
    return readObject("file", scope, spaceName, `knowledge/${path}`, query);
  }
}

function spaceNotice(
  namespace: string,
  space: SpaceRead,
  leadRequired = false,
): Found {
  if (
    !("joinable" in space) &&
    leadRequired &&
    space.role !== "owner" &&
    space.role !== "admin"
  )
    notFound();
  return {
    object: { kind: "space", key: space.slug, title: space.name },
    within: { namespace, space },
    membershipRequired: "joinable" in space,
  };
}

/** The server's sentence wins, then a removal, then a newer version than the link names. */
function shortChange(
  t: Translate,
  link: { notice?: string | null; version?: number; latest_version?: number },
  own: Found["change"],
): Found["change"] {
  if (link.notice) return serverChange(link.notice);
  if (own?.kind === "removed") return own;
  if (link.version && link.latest_version && link.version < link.latest_version)
    return newerChange(t, link.latest_version, link.version);
  return own;
}

const shortLinks = {
  request_link: "request",
  goal_link: "goal",
  consent_link: "consent_hand_off",
  task_link: "task",
  space_link: "space",
  knowledge_link: "knowledge",
  file_link: "file",
  suggestion_link: "suggestion",
} as const;

const shortLinkLetters: Partial<
  Record<keyof typeof shortLinks, "r" | "g" | "t" | "k" | "f" | "s" | "c">
> = {
  request_link: "r",
  goal_link: "g",
  consent_link: "c",
  task_link: "t",
  space_link: "s",
  knowledge_link: "k",
  file_link: "f",
};

const joinOfferLinks = new Set<keyof typeof shortLinks>([
  "request_link",
  "goal_link",
  "task_link",
  "knowledge_link",
  "file_link",
]);

async function shortNotice(
  id: keyof typeof shortLinks,
  token: string,
  query: URLSearchParams,
  frame: LinkNoticeViewProps["frame"],
): Promise<Found> {
  const [namespace, released] = await Promise.all([
    pageNamespace(),
    readReleasedSurfaces(),
  ]);
  const canJoin =
    joinOfferLinks.has(id) &&
    (isReleased("namespace_page", released) ||
      isReleased("space_pages", released));
  const selectors =
    id === "file_link"
      ? fileSelection(query)
      : {
          v: numberParam(query, "v"),
          r: numberParam(query, "r"),
          compare: query.get("compare") ?? undefined,
        };
  if (!selectors) notFound();
  const link = await call(getLink, {
    namespace: namespace.id,
    token,
    ...selectors,
    expect: shortLinkLetters[id],
    offer_join: canJoin ? true : undefined,
  });
  if (link.kind === "space" && link.join_offer && joinOfferLinks.has(id)) {
    // Joining reloads this address, so it must name the organization drawn here.
    if (
      frame === "shell" &&
      (!query.has("namespace") || link.namespace.id !== namespace.id)
    ) {
      return { switchNamespace: link.namespace.id };
    }
    const record = await readSpaceAddress(
      link.namespace.id,
      link.space.id,
      true,
    );
    if (!("joinable" in record)) notFound();
    return {
      join: {
        namespace: link.namespace.id,
        space: directorySpace(record, 0, ""),
      },
    };
  }
  if (link.kind !== shortLinks[id]) notFound();
  if (link.kind === "consent_hand_off") return {};

  const scope = link.space && {
    namespace: link.namespace.id,
    space: link.space.id,
  };
  const addressScope = link.space && {
    namespace: link.namespace.slug,
    space: link.space.slug,
  };
  // A person decides a request on a page, never from a notice.
  if (link.kind === "request") {
    redirect(requestLinkDestination(link, query));
  }
  if (!scope || !addressScope) notFound();
  if (
    link.kind === "task" ||
    link.kind === "file" ||
    link.kind === "knowledge"
  ) {
    const destination =
      link.kind === "file"
        ? webAddress(
            host.bases,
            routePath("file", { ...addressScope, path: link.id }),
          ).href
        : link.address;
    return redirectWithPageQuery(host.bases.web, destination, query, [
      "namespace",
    ]);
  }
  if (link.kind === "space" && !link.join_offer) {
    const space = await readSpaceAddress(
      scope.namespace,
      link.space.id,
      !query.has("request"),
    );
    return spaceNotice(addressScope.namespace, space);
  }
  if (link.kind === "space") notFound();
  const space = await readSpace(scope.namespace, scope.space);
  const t = await getTranslations();
  const within = {
    namespace: addressScope.namespace,
    space: { slug: space.slug, name: space.name },
  };
  if (link.kind === "suggestion") {
    return {
      object: { kind: "suggestion", key: link.key, space: space.name },
      within,
    };
  }
  // Other explained links may name a version that's gone.
  const read = link.notice ? new URLSearchParams() : query;
  const notice = await readObject(link.kind, scope, space.name, link.id, read);
  return { ...notice, change: shortChange(t, link, notice.change), within };
}

async function readScopedNotice(
  match: RouteMatch,
  query: URLSearchParams,
  leadRequired: boolean,
  namespace: string,
  read: SpaceRead,
  current?: PageNamespace,
): Promise<Found> {
  const { key, path, check, name } = match.params;
  const scope = { namespace, space: read.slug };
  switch (match.id) {
    case "goal":
    case "goal_history":
    case "goal_live":
      if (!key) notFound();
      return readObject("goal", scope, read.name, key, query);
    case "task":
    case "task_live":
      if (!key) notFound();
      return readObject("task", scope, read.name, key, query);
    case "request":
      if (!key) notFound();
      return requestNotice(current ?? (await pageNamespace()), read.id, key);
    case "knowledge":
      return path
        ? knowledgePathNotice(scope, read.name, path, query)
        : spaceNotice(namespace, read);
    case "file": {
      if (!path) notFound();
      const result = await readFileVersion(
        (v) => call(getSpaceFile, { ...scope, file: path, v }),
        noticeFileVersion(query, true),
      );
      return fileNotice(result, read.name);
    }
    case "goal_check_file": {
      if (!key || !check || !name) notFound();
      const file = `goals/${key}/checks/${check}/files/${name}`;
      return readObject("file", scope, read.name, file, query);
    }
    default:
      return spaceNotice(namespace, read, leadRequired);
  }
}

async function resolveNotice(
  match: RouteMatch,
  query: URLSearchParams,
  leadRequired: boolean,
  current?: PageNamespace,
  frame: LinkNoticeViewProps["frame"] = "shell",
): Promise<Found> {
  const { namespace, space, token } = match.params;
  if (token && Object.hasOwn(shortLinks, match.id))
    return shortNotice(
      match.id as keyof typeof shortLinks,
      token,
      query,
      frame,
    );

  if (!namespace || !space) return {};

  const read = await currentSpace(
    match,
    { namespace: current?.id ?? namespace, space },
    query,
  );
  const found = await readScopedNotice(
    match,
    query,
    leadRequired,
    namespace,
    read,
    current,
  );
  const moved = "moved" in read;
  return { within: { namespace, space: read }, ...found, moved };
}

/** The notice's one button: the thing's space, else the Inbox, and never back to this notice. */
async function wayOn(
  within: NonNullable<Found["within"]>,
  pathname: string,
): Promise<NoticeWayBack | undefined> {
  const [released, t] = await Promise.all([
    readReleasedSurfaces(),
    getTranslations(),
  ]);
  const { namespace, space } = within;
  let target: URL;
  let label: ReactNode;
  if (space && routeIsVisible({ released }, "space")) {
    target = webAddress(
      host.bases,
      routePath("space", { namespace, space: space.slug }),
    );
    label = wayOnLabel(t, space.name);
  } else if (routeIsVisible({ released }, "inbox")) {
    target = inboxAddress(namespace);
    label = wayOnLabel(t);
  } else {
    return undefined;
  }
  return target.pathname === pathname
    ? undefined
    : { href: target.href, label };
}

async function finishNotice(
  { within, membershipRequired, ...found }: Found,
  pathname: string,
): Promise<Notice> {
  const [back, released] = await Promise.all([
    wayOn(within ?? { namespace: (await pageNamespace()).slug }, pathname),
    readReleasedSurfaces(),
  ]);
  return {
    ...found,
    back,
    membershipRequired:
      membershipRequired && routeIsVisible({ released }, "space"),
  };
}

// A typed address of a page that isn't built goes to its nearest neighbor that is.
const standIns: Partial<Record<string, RouteId>> = {
  home: "start",
  settings_tokens: "settings",
  settings_webhooks: "settings",
  goals: "space",
};

async function followStandIn(match: RouteMatch, query: URLSearchParams) {
  const target = standIns[match.id];
  if (!target) return;
  const released = await readReleasedSurfaces();
  if (!routeIsVisible({ released }, target)) return;
  redirectWithPageQuery(
    host.bases.web,
    webAddress(host.bases, routePath(target, match.params)).href,
    query,
  );
}

async function readFileNoticeFrame(frame: LinkNoticeViewProps["frame"]) {
  const namespace = frame === "shell" ? await pageNamespace() : undefined;
  return { namespace, readAt: Date.now() };
}

export default async function LinkNoticePage() {
  const address = await requestAddress();
  const parsed = new URL(address, host.bases.web);
  const match = matchRoute(relativePath(parsed.pathname), readPageRoutes());
  if (!match) notFound();

  const entry = pageRoute(match.id, readPageRoutes());
  if (!entry) notFound();
  const { frame, audience } = entry;
  const pageNames = readPageNames(await getLocale());
  const title = pageNames[match.id] ?? pageNames.settings ?? "";
  const wrap = (heading: string, children: ReactNode) =>
    settingsRouteScope(entry) ? (
      <SettingsSection title={heading}>{children}</SettingsSection>
    ) : (
      children
    );
  const full = new URL(
    parsed.pathname + parsed.search,
    new URL(host.bases.web).origin,
  );
  full.searchParams.delete("notice", "moved");
  if (["file", "goal_check_file"].includes(match.id)) {
    const viewer = await requireViewer(address);
    await gate(match.id);
    noticeFileVersion(parsed.searchParams, match.id === "file");
    const { namespace, readAt } = await readFileNoticeFrame(frame);
    const pathname = parsed.pathname;
    const search = parsed.search;
    async function readFileNotice(): Promise<Notice> {
      "use server";

      await requireViewer(address);
      const current = matchRoute(relativePath(pathname), readPageRoutes());
      if (!current) notFound();
      const access = await gate(current.id);
      const found = await resolveNotice(
        current,
        new URLSearchParams(search),
        access.kind === "open" && audience === "space_lead",
      );
      return finishNotice(found, new URL(pathname, host.bases.web).pathname);
    }
    const fileNotice = (
      <>
        {namespace && <DrawnNamespace id={namespace.id} address={address} />}
        <FileNoticeClient
          address={full.href}
          {...(frame === "shell"
            ? { frame }
            : { frame, back: noticeWayBack() })}
          readAt={readAt}
          readNotice={readFileNotice}
        />
      </>
    );
    return frame === "standalone" ? (
      <StandaloneNoticeClient
        webBase={host.bases.web}
        reader={viewer.userId}
        returnPath={address}
      >
        {fileNotice}
      </StandaloneNoticeClient>
    ) : (
      fileNotice
    );
  }
  const page = await guardedRead(address, async () => {
    const viewer = await requireViewer(address);
    const access = await gate(match.id);
    if (match.id === "step_up_link" && match.params.token) {
      const released = await readReleasedSurfaces();
      if (
        access.kind === "open" &&
        isReleased("short_links", released) &&
        isReleased("account_deletion", released) &&
        isReleased("profile", released)
      ) {
        const namespace = await pageNamespace();
        const link = await call(getLink, {
          namespace: namespace.id,
          token: match.params.token,
          expect: "u",
        });
        if (
          link.kind !== "step_up_hand_off" ||
          link.decision !== "delete_account"
        )
          notFound();
        const profile = await readProfile();
        const preview = await readDeletionPreview(profile).catch(
          (): DeletionPreviewRead => ({ deletionReadFailed: true }),
        );
        return {
          kind: "account_deletion" as const,
          viewerId: viewer.userId,
          preview,
          account: {
            id: profile.id,
            name: profile.name,
            photo: profile.photo ?? undefined,
          },
          terminalName: link.name ?? undefined,
          exportHref: webAddress(host.bases, routePath("settings_export")).href,
        };
      }
    }
    if (match.id === "request_link" && match.params.token) {
      const released = await readReleasedSurfaces();
      if (
        isReleased("step_up", released) &&
        isReleased("short_links", released)
      ) {
        // A held approval returns here, to say what became of the request.
        const resumed = parsed.searchParams.has("resume");
        let ruleStepUp;
        try {
          ruleStepUp = await readRuleStepUp(match.params.token, {
            allowClosed: resumed,
          });
        } catch (error) {
          if (
            resumed &&
            error instanceof WebApiError &&
            (error.status === 404 || error.status === 403)
          ) {
            const returnUrl = new URL(
              parsed.pathname + parsed.search,
              host.bases.web,
            );
            returnUrl.searchParams.delete("resume");
            const safeNext = returnUrl.pathname + returnUrl.search;
            const changeAccountUrl = webAddress(
              host.bases,
              routePath("sign_in"),
            );
            changeAccountUrl.searchParams.set("next", safeNext);
            return {
              kind: "rule_step_up_lost" as const,
              viewerId: viewer.userId,
              token: match.params.token,
              webBase: host.bases.web,
              changeAccountHref: changeAccountUrl.href,
              homeHref: routeIsVisible({ released }, "home")
                ? webAddress(host.bases, routePath("home")).href
                : undefined,
              startHref: webAddress(host.bases, routePath("start")).href,
            };
          }
          throw error;
        }
        if (ruleStepUp?.kind === "redirect") redirect(ruleStepUp.href);
        if (
          ruleStepUp &&
          (ruleStepUp.kind === "goal" ||
            ruleStepUp.kind === "goal-change" ||
            ruleStepUp.kind === "goal-proposal" ||
            ruleStepUp.kind === "approval" ||
            ruleStepUp.changes.length > 0)
        ) {
          const isOpenStepUp =
            ruleStepUp.status === "pending" &&
            (ruleStepUp.kind === "goal" ||
              ((ruleStepUp.kind === "goal-change" ||
                ruleStepUp.kind === "goal-proposal" ||
                ruleStepUp.kind === "approval") &&
                !ruleStepUp.readOnly) ||
              ruleStepUp.changes.some((item) => item.kind === "open"));
          const normalHref =
            resumed && !isOpenStepUp
              ? await normalRequestHref(match.params.token, parsed.searchParams)
              : undefined;
          return {
            kind: "rule_step_up" as const,
            viewerId: viewer.userId,
            model: ruleStepUp,
            webBase: host.bases.web,
            normalHref,
          };
        }
      }
    }
    await followStandIn(match, parsed.searchParams);
    const namespace = frame === "shell" ? await pageNamespace() : undefined;
    const requestQuery =
      match.id === "namespace" ? parsed.searchParams.get("request") : null;
    const {
      moved = false,
      join,
      switchNamespace,
      ...found
    }: Found = namespace && requestQuery
      ? await requestNotice(namespace, undefined, requestQuery)
      : namespace && (match.id === "namespace" || match.id === "home")
        ? namespaceNotice(namespace)
        : await resolveNotice(
            match,
            parsed.searchParams,
            access.kind === "open" && audience === "space_lead",
            namespace,
            frame,
          );
    if (switchNamespace) {
      const target = new URL(parsed.pathname + parsed.search, host.bases.web);
      target.searchParams.set("namespace", switchNamespace);
      if (!isPageRead(await headers())) redirect(target.href);
      return { kind: "switch_namespace" as const, href: target.href };
    }
    if (join) {
      return { kind: "join" as const, viewerId: viewer.userId, join };
    }
    const notice = await finishNotice(found, full.pathname);
    return {
      kind: "notice" as const,
      viewerId: viewer.userId,
      namespace,
      notice,
      moved,
    };
  });
  if (page.kind === "failed" && settingsRouteScope(entry))
    return (
      <SettingsReadFailure
        detail={page.detail}
        retryHref={full.href}
        sectionTitle={title}
      />
    );
  if (page.kind === "failed")
    return wrap(
      title,
      <AddressStateView
        state="error"
        outside={frame === "standalone" ? "standalone" : undefined}
        detail={page.detail}
        retryHref={full.href}
      />,
    );
  if (page.value.kind === "account_deletion") {
    return (
      <StandaloneNoticeClient
        webBase={host.bases.web}
        reader={page.value.viewerId}
        returnPath={address}
      >
        <Messages areas={["web.account", "web.changeSummary", "web.stepUp"]}>
          <AccountDeletionStepUpClient
            viewerId={page.value.viewerId}
            webBase={host.bases.web}
            returnPath={routePath("step_up_link", match.params)}
            exportHref={page.value.exportHref}
            account={page.value.account}
            terminalName={page.value.terminalName}
            {...page.value.preview}
          />
        </Messages>
      </StandaloneNoticeClient>
    );
  }
  if (page.value.kind === "rule_step_up_lost") {
    return (
      <StandaloneNoticeClient
        webBase={host.bases.web}
        reader={page.value.viewerId}
        returnPath={address}
      >
        <Messages
          areas={[
            "web.stepUp",
            "web.goalStepUp",
            "web.requestStepUp",
            "web.requests",
          ]}
        >
          <RequestStepUpLost
            token={page.value.token}
            viewerId={page.value.viewerId}
            changeAccountHref={page.value.changeAccountHref}
            homeHref={page.value.homeHref}
            startHref={page.value.startHref}
            webBase={page.value.webBase}
          />
        </Messages>
      </StandaloneNoticeClient>
    );
  }
  if (page.value.kind === "rule_step_up") {
    const isFramedRule =
      frame === "shell" &&
      (page.value.model.kind === "rule" ||
        page.value.model.kind === "approval");
    const stepUp = (
      <Messages
        areas={[
          "ui.diffView",
          "ui.goals",
          "web.requests",
          "web.requestReview",
          "web.knowledge",
          "web.requestStepUp",
          "web.stepUp",
          "web.goalStepUp",
        ]}
      >
        {isFramedRule && (
          <DrawnNamespace id={page.value.model.namespaceId} address={address} />
        )}
        <RequestStepUpClient
          initial={page.value.model}
          webBase={page.value.webBase}
          viewerId={page.value.viewerId}
          normalHref={page.value.normalHref}
        />
      </Messages>
    );
    return !isFramedRule ? (
      <StandaloneNoticeClient
        webBase={page.value.webBase}
        reader={page.value.viewerId}
        returnPath={address}
        reloadOnRestore
      >
        {stepUp}
      </StandaloneNoticeClient>
    ) : (
      stepUp
    );
  }
  if (page.value.kind === "switch_namespace") {
    return <DocumentRedirect href={page.value.href} />;
  }
  if (page.value.kind === "join") {
    const { viewerId, join } = page.value;
    const isFramedJoin = frame === "shell" && match.id !== "request_link";
    const offer = (
      <Messages areas={["spaces", "ui.spaceParts", "ui.files"]}>
        {isFramedJoin && (
          <DrawnNamespace id={join.namespace} address={address} />
        )}
        <JoinSpaceClient
          namespace={join.namespace}
          space={join.space}
          linked
          frame={isFramedJoin ? "shell" : "standalone"}
          reload={isFramedJoin}
        />
      </Messages>
    );
    return !isFramedJoin ? (
      <StandaloneNoticeClient
        webBase={host.bases.web}
        reader={viewerId}
        returnPath={address}
      >
        {offer}
      </StandaloneNoticeClient>
    ) : (
      offer
    );
  }
  const { viewerId, namespace, notice, moved } = page.value;
  // An address that names no thing is told apart by the title alone.
  const heading =
    settingsRouteScope(entry) && !notice.object
      ? unavailableTitle(await getTranslations())
      : title;
  const view = (
    <>
      {namespace && <DrawnNamespace id={namespace.id} address={address} />}
      <LinkNoticeView
        {...notice}
        address={notice.address ?? full.href}
        frame={frame}
        back={
          notice.back ?? (frame === "standalone" ? noticeWayBack() : undefined)
        }
        settings={Boolean(settingsRouteScope(entry))}
      />
      <MovedAddress moved={moved} />
    </>
  );
  return wrap(
    heading,
    frame === "standalone" ? (
      <StandaloneNoticeClient
        webBase={host.bases.web}
        reader={viewerId}
        returnPath={address}
      >
        {view}
      </StandaloneNoticeClient>
    ) : (
      view
    ),
  );
}
