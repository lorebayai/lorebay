import { getLocale, getTranslations } from "next-intl/server";
import { host } from "@host";
import { pageTitleMetadata } from "../page-metadata";
import { readKnowledge } from "../../api/knowledge";
import { isReleased } from "../../capabilities";
import { routePath } from "../../routes";
import { requestAddress, webAddress } from "../../server/address";
import { call, WebApiError } from "../../server/caller";
import { readDiscovery } from "../../server/discovery";
import { gate } from "../../server/gate";
import { readKnowledgeTree } from "../../server/knowledge";
import {
  normalizeHealthFolder,
  readHealthPageSkippingWaitingOnly,
} from "../../server/knowledge-health";
import { readWayToChange } from "../../server/knowledge-review";
import { requireViewer } from "../../server/session";
import { slotContext } from "../../slots";
import {
  defaultOpenEntry,
  entryHasChangeWaiting,
  groupHealthItems,
  isFiveGroupFlag,
} from "../../views/spaces/knowledge/health/health-model";
import type { HealthSelectedEntry } from "../../views/spaces/knowledge/health/health-view";
import { folderPathLabel } from "../../views/spaces/knowledge/library/model";
import { DrawnNamespace } from "../layouts/current-namespace";
import { withAreas } from "../messages";
import { KnowledgeHealthClient } from "./knowledge-health-client";
import LinkNoticePage from "./link-notice";
import { guardedRead } from "./read-guard";
import {
  readSpacePage,
  redirectToCurrentSpace,
  SpacePageFailure,
} from "./space-page";

export const generateMetadata = pageTitleMetadata("knowledge");

type Params = { namespace: string; space: string };
type Search = {
  folder?: string | string[];
  entry?: string | string[];
  flag?: string | string[];
};
const single = (v: string | string[] | undefined) =>
  typeof v === "string" ? v.trim() || undefined : undefined;

async function readPage(params: Params, search: Search) {
  const [page, discovery, t] = await Promise.all([
    readSpacePage({ namespace: params.namespace, space: params.space }),
    host.slots.spaceBanner ? readDiscovery() : undefined,
    getTranslations(),
  ]);
  const folder = normalizeHealthFolder(single(search.folder));
  const entryParam = single(search.entry);
  const flagRaw = single(search.flag);
  const flagParam = isFiveGroupFlag(flagRaw) ? flagRaw : undefined;
  const idScope = { namespace: page.namespace.id, space: page.space.id };
  const slugScope = { namespace: page.namespace.slug, space: page.space.slug };

  // Read health strictly before reading any entry so an explicit unused click keeps its flag on load.
  const [health, tree] = await Promise.all([
    readHealthPageSkippingWaitingOnly({
      namespaceId: page.namespace.id,
      spaceId: page.space.id,
      folder,
      targetEntryId: entryParam,
    }),
    readKnowledgeTree(idScope),
  ]);
  const role = page.space.role;
  const missingIds = new Set<string>();
  let explicitEntry = false;
  let selected: ReturnType<typeof defaultOpenEntry>;
  let openedEntry: HealthSelectedEntry | undefined;
  let entryLoadError: string | undefined;

  for (let attempt = 0; attempt < 2; attempt++) {
    const visibleItems = health.items.filter(
      (item) => !missingIds.has(item.id),
    );
    const groups = groupHealthItems(visibleItems, role);
    const requested =
      attempt === 0 && entryParam
        ? groups.flatMap((g) => g.rows.filter((r) => r.entry.id === entryParam))
        : [];
    const picked = requested.find((r) => r.flag === flagParam) ?? requested[0];
    explicitEntry = Boolean(picked);
    const currentSelection = picked
      ? { entryId: picked.entry.id, flag: picked.flag }
      : defaultOpenEntry(groups);
    selected = currentSelection;
    const selectedItem = currentSelection
      ? visibleItems.find((item) => item.id === currentSelection.entryId)
      : undefined;
    if (!selected || !selectedItem) break;

    let fullEntry;
    try {
      fullEntry = await call(readKnowledge, {
        ...idScope,
        entry: selectedItem.id,
      });
    } catch (error) {
      if (!(error instanceof WebApiError)) throw error;
      if (error.code === "not_found.generic") {
        missingIds.add(selectedItem.id);
        continue;
      }
      entryLoadError = t("web.library.health.entryLoadFailed");
      break;
    }

    let waitingHref: string | undefined;
    if (entryHasChangeWaiting(selectedItem) && role !== "viewer") {
      try {
        const way = await readWayToChange({
          ...idScope,
          entryId: selectedItem.id,
          viewerPersonId: page.namespace.person_id,
          opensRequest: isReleased("focused_view", page.navigation.released),
        });
        const requestKey = way.link?.request ?? way.ownLink?.request;
        if (requestKey) {
          const target = webAddress(
            host.bases,
            routePath("knowledge", { ...slugScope, path: fullEntry.path }),
          );
          target.searchParams.set("request", requestKey);
          waitingHref = target.href;
        } else if (way.link || way.count > 0) {
          const target = webAddress(
            host.bases,
            routePath("knowledge", slugScope),
          );
          target.searchParams.set("view", "review");
          waitingHref = target.href;
        }
      } catch (error) {
        if (!(error instanceof WebApiError)) throw error;
      }
    }
    const path = fullEntry.path.split("/").filter(Boolean).join("/");
    const folderName = folderPathLabel(
      tree,
      path.split("/").slice(0, -1),
      t("web.library.header.title"),
    );
    const href = webAddress(
      host.bases,
      routePath("knowledge", { ...slugScope, path }),
    ).href;
    openedEntry = {
      id: selectedItem.id,
      body: fullEntry.content ?? "",
      href,
      editHref: `${href}?edit=1`,
      waitingHref,
      folderName,
      version: fullEntry.version ?? selectedItem.version,
      reviewDate:
        fullEntry.review_date ?? selectedItem.review_date ?? undefined,
    };
    break;
  }

  return {
    kind: "open" as const,
    ...page,
    folder,
    health: {
      ...health,
      items: health.items.filter((item) => !missingIds.has(item.id)),
    },
    tree,
    selected,
    explicitEntry,
    openedEntry,
    entryLoadError,
    webBase: host.bases.web,
    discovery,
  };
}

async function KnowledgeHealthPage({
  params,
  searchParams,
}: {
  params: Promise<Params>;
  searchParams: Promise<Search>;
}) {
  const address = await requestAddress();
  const [resolvedParams, resolvedSearch] = await Promise.all([
    params,
    searchParams,
  ]);
  const result = await guardedRead(address, async () => {
    const access = await gate("knowledge");
    return access.kind === "notice"
      ? ({ kind: "notice" } as const)
      : readPage(resolvedParams, resolvedSearch);
  });
  if (result.kind === "failed") {
    return <SpacePageFailure address={address} detail={result.detail} />;
  }
  if (result.value.kind === "notice") return <LinkNoticePage />;

  const {
    namespace,
    space,
    closed,
    navigation,
    folder,
    health,
    tree,
    selected,
    explicitEntry,
    openedEntry,
    entryLoadError,
    webBase,
    discovery,
  } = result.value;
  const reader = (await requireViewer(address)).userId;
  redirectToCurrentSpace(
    address,
    "knowledge",
    {
      namespace: resolvedParams.namespace,
      space: resolvedParams.space,
      path: "health",
    },
    space,
  );

  const [locale, t] = await Promise.all([getLocale(), getTranslations()]);
  const readOnlyReason =
    closed === "held"
      ? (space.hold?.sentence ?? t("web.library.client.readOnly"))
      : undefined;
  const canWrite =
    !closed &&
    navigation.permissions?.has("write_content") === true &&
    space.role !== "viewer";

  return (
    <>
      <DrawnNamespace id={namespace.id} address={address} />
      <KnowledgeHealthClient
        scene={{
          namespace: namespace.slug,
          namespaceId: namespace.id,
          spaceId: space.id,
          spaceSlug: space.slug,
          navigation,
        }}
        webBase={webBase}
        reader={reader}
        role={space.role}
        canWrite={canWrite}
        readOnlyReason={readOnlyReason}
        items={health.items}
        folders={health.folders.map(({ path, name }) => ({ path, name }))}
        tree={tree}
        folder={folder}
        nextCursor={health.next_cursor}
        selected={selected}
        explicitEntry={explicitEntry}
        openedEntry={openedEntry}
        entryLoadError={entryLoadError}
        hostBanner={
          discovery &&
          host.slots.spaceBanner?.(
            slotContext(
              discovery,
              namespace,
              { id: space.id, slug: space.slug },
              locale,
            ),
          )
        }
      />
    </>
  );
}

export default withAreas(["ui.knowledge", "web.library"], KnowledgeHealthPage);
