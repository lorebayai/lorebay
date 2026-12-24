import { host } from "@host";
import { notFound } from "next/navigation";
import { getLocale, getTranslations } from "next-intl/server";
import { Suspense } from "react";

import { getNamespacePersonRequest } from "../../api/requests";
import { isReleased } from "../../capabilities";
import { routePath } from "../../routes";
import { requestAddress, webAddress } from "../../server/address";
import { redirectWithPageQuery } from "../../server/page-routes";
import { call, WebApiError } from "../../server/caller";
import { readDiscovery, readReleasedSurfaces } from "../../server/discovery";
import {
  readSpaceDirectory,
  readFrameProjection,
  readFrameTimeZone,
} from "../../server/frame";
import { gate } from "../../server/gate";
import { pageNamespace } from "../../server/namespace";
import { readNamespaceNavigation } from "../../server/namespace-navigation";
import { viewStateKey } from "../../shell/route-navigation";
import { slotContext } from "../../slots";
import { DrawnNamespace } from "../layouts/current-namespace";
import { withAreas } from "../messages";
import { FocusedRequestClient } from "./focused-request-client";
import LinkNoticePage from "./link-notice";
import { inboxAddress } from "./notice-namespace";
import { NamespaceClient, NamespaceLoading } from "./namespace-client";
import {
  directorySpace,
  namespaceQuery,
  type NamespaceQuery,
} from "./namespace-projection";
import type { Search } from "./query-values";
import { guardedRead } from "./read-guard";
import {
  isSupportedFocusedRequest,
  projectFocusedRequest,
  type FocusedRequestModel,
} from "./request-projection";
import { SpacePageFailure } from "./space-page";

async function Spaces({
  slug,
  address,
  query,
  focusedRequest,
}: {
  slug: string;
  address: string;
  query: NamespaceQuery;
  focusedRequest?: FocusedRequestModel;
}) {
  const result = await guardedRead(address, async () => {
    const [listed, { frame }, { namespace, navigation }, discovery] =
      await Promise.all([
        readSpaceDirectory(slug),
        readFrameProjection(),
        readNamespaceNavigation(),
        readDiscovery(),
      ]);
    return {
      listed,
      waiting: frame.counts.spaces,
      namespace,
      navigation,
      discovery,
    };
  });
  if (result.kind === "failed")
    return (
      <SpacePageFailure
        address={address}
        detail={
          result.detail ??
          "Your spaces couldn’t load. It’s on our side, and nothing you did is lost — try again or reload the page."
        }
      />
    );
  const { listed, waiting, namespace, navigation, discovery } = result.value;
  const personal = namespace.kind === "personal";
  const spaces = listed.map((space) =>
    directorySpace(
      space,
      waiting[space.id] ?? 0,
      webAddress(
        host.bases,
        routePath("space", { namespace: namespace.slug, space: space.slug }),
      ).href,
    ),
  );
  return (
    <NamespaceClient
      key={viewStateKey(namespace.id)}
      organization={namespace.name}
      namespace={namespace.slug}
      navigation={navigation}
      webBase={host.bases.web}
      spaces={spaces}
      query={query}
      focusedRequest={focusedRequest}
      personal={personal}
      spacesTabEmpty={
        personal && spaces.length === 0
          ? host.slots.spacesTabEmpty?.(
              slotContext(discovery, namespace, null, await getLocale()),
            )
          : undefined
      }
    />
  );
}

async function readNamespacePage(requestQuery: string | undefined) {
  const [access, released] = await Promise.all([
    gate("namespace"),
    readReleasedSurfaces(),
  ]);
  // A request without a space has this page alone, with or without the focused view.
  const requestRef = requestQuery || undefined;
  if (access.kind === "notice" && !requestRef)
    return { kind: "notice" } as const;
  const namespace = await pageNamespace();
  const personalOff =
    namespace.kind === "personal" && !isReleased("personal_spaces", released);
  if (personalOff && !requestRef) {
    if (!isReleased("inbox", released)) return { kind: "notice" } as const;
    const { href } = inboxAddress(namespace.slug);
    return { kind: "redirect", href } as const;
  }
  let focusedRequest: FocusedRequestModel | undefined;
  if (requestRef) {
    if (
      !getNamespacePersonRequest.input.shape.request.safeParse(requestRef)
        .success
    ) {
      notFound();
    }
    const [timeZone, focusedRaw] = await Promise.all([
      readFrameTimeZone(),
      call(getNamespacePersonRequest, {
        namespace: namespace.slug,
        request: requestRef,
      }).catch((error: unknown) => {
        if (
          error instanceof WebApiError &&
          error.kind === "problem" &&
          (error.code === "not_found.generic" ||
            error.status === 404 ||
            error.status === 403)
        ) {
          return null;
        }
        throw error;
      }),
    ]);
    if (!focusedRaw) notFound();
    if (focusedRaw.space !== null) {
      return {
        kind: "redirect",
        href: webAddress(
          host.bases,
          routePath("request", {
            namespace: namespace.slug,
            space: focusedRaw.space.slug,
            key: focusedRaw.key ?? focusedRaw.id,
          }),
        ).href,
      } as const;
    }
    if (!isSupportedFocusedRequest(focusedRaw)) {
      if (namespace.kind === "personal" || access.kind === "notice") {
        return { kind: "notice" } as const;
      }
      notFound();
    }
    const [t, locale] = await Promise.all([getTranslations(), getLocale()]);
    focusedRequest = projectFocusedRequest(t, focusedRaw, {
      webBase: host.bases.web,
      locale,
      now: Date.now(),
      timeZone,
      namespace: namespace.slug,
      reader: namespace.person_id,
    });
  }
  return {
    kind: "open",
    namespace,
    focusedRequest,
    requestOnly: personalOff || access.kind === "notice",
    released,
  } as const;
}

async function NamespacePage({
  searchParams,
}: {
  searchParams: Promise<Search>;
}) {
  const address = await requestAddress();
  const query = namespaceQuery(await searchParams);
  const result = await guardedRead(address, () =>
    readNamespacePage(query.request),
  );
  if (result.kind === "failed")
    return (
      <SpacePageFailure
        address={address}
        detail={
          result.detail ??
          "Your spaces couldn’t load. It’s on our side, and nothing you did is lost — try again or reload the page."
        }
      />
    );
  if (result.value.kind === "notice") return <LinkNoticePage />;
  if (result.value.kind === "redirect")
    redirectWithPageQuery(host.bases.web, result.value.href, address, [
      "request",
    ]);
  const { namespace, focusedRequest, requestOnly, released } = result.value;
  if (requestOnly) {
    return (
      <>
        <DrawnNamespace id={namespace.id} address={address} />
        <FocusedRequestClient
          variant="page"
          model={focusedRequest}
          navigation={{
            released,
            namespace: namespace.slug,
            permissions: namespace.permissions,
          }}
        />
      </>
    );
  }
  return (
    <>
      <DrawnNamespace id={namespace.id} address={address} />
      <Suspense fallback={<NamespaceLoading />}>
        <Spaces
          slug={namespace.slug}
          address={address}
          query={query}
          focusedRequest={focusedRequest}
        />
      </Suspense>
    </>
  );
}

export default withAreas(
  ["agents", "files", "goals", "home", "knowledge", "requests", "spaces"],
  NamespacePage,
);
