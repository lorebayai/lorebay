"use client";

import { SpacePageLoading } from "@lorebay/ui/space-list";

import css from "../../views/spaces/spaces/members/members-view.module.css";
import { usePhone } from "./use-phone";

export default function SpaceMembersLoading() {
  const phone = usePhone();
  return (
    <section className={css.page} data-space-phone={phone || undefined}>
      <SpacePageLoading page="members" release={1} phone={phone} />
    </section>
  );
}
