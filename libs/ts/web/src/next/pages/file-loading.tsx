"use client";

import { SpacePageLoading } from "@lorebay/ui/space-list";

import { usePhone } from "./use-phone";

export default function FileLoading() {
  const phone = usePhone();
  return (
    <div data-phone-header-pending={phone ? "" : undefined}>
      <SpacePageLoading page="file-view" release={1} phone={phone} />
    </div>
  );
}
