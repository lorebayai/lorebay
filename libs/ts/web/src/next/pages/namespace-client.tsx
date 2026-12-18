"use client";

import type { DirectorySpace } from "@lorebay/ui/space-card";
import { SpacePageLoading } from "@lorebay/ui/space-list";
import { useRouter } from "next/navigation";
import { useState } from "react";

import type { RouteNavigation } from "../../shell/route-navigation";
import {
  OrgSpacesView,
  type DirectoryDialogState,
} from "../../views/spaces/spaces/org-spaces/org-spaces-view";
import { namespaceSearch, type NamespaceQuery } from "./namespace-projection";
import { words } from "./query-values";
import { useAddressQuery } from "./use-address-query";
import { usePhone } from "./use-phone";

const keywordLimit = 200;
const keywordCharacter = /\P{White_Space}/u;
const noop = () => {};

export function NamespaceLoading() {
  return <SpacePageLoading page="org-spaces" release={0} phone={usePhone()} />;
}

export function NamespaceClient({
  organization,
  namespace,
  navigation,
  webBase,
  spaces,
  query,
}: {
  organization: string;
  namespace: string;
  navigation: RouteNavigation;
  webBase: string;
  spaces: readonly DirectorySpace[];
  query: NamespaceQuery;
}) {
  const router = useRouter();
  const phone = usePhone();
  const [dialog, setDialog] = useState<DirectoryDialogState | undefined>();
  const [shown, change] = useAddressQuery(query, namespaceSearch);
  const [searchDraft, setSearchDraft] = useState({
    source: shown.q,
    value: shown.q ?? "",
  });
  if (searchDraft.source !== shown.q) {
    setSearchDraft({
      source: shown.q,
      value:
        shown.q ??
        (keywordCharacter.test(searchDraft.value) ? "" : searchDraft.value),
    });
  }

  return (
    <OrgSpacesView
      organization={organization}
      namespace={namespace}
      navigation={{
        ...navigation,
        onNavigate: (href) => {
          router.push(href);
        },
      }}
      webBase={webBase}
      phone={phone}
      spaces={spaces}
      query={searchDraft.value}
      filter="all"
      showVisibility={false}
      page={shown.page - 1}
      morePage={0}
      dialog={dialog}
      canJoin={false}
      canJoinAsOwner={false}
      canRestore={false}
      onQuery={(value) => {
        const draft = Array.from(value.replaceAll("\0", ""))
          .slice(0, keywordLimit)
          .join("");
        setSearchDraft({ source: shown.q, value: draft });
        change({ q: words(draft) });
      }}
      onFilter={noop}
      onPage={(next) => {
        change({ page: next + 1 });
      }}
      onMorePage={noop}
      onDialog={setDialog}
      onRetry={() => {
        router.refresh();
      }}
      onJoin={noop}
      onRestore={noop}
      onCreate={noop}
    />
  );
}
