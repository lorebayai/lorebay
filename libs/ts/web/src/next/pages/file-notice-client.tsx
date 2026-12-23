"use client";

import {
  LinkNoticeView,
  type LinkNoticeViewProps,
} from "../../shell/link-notice/link-notice-view";
import { AddressStateView } from "../../shell/not-found/address-state-view";
import type { Notice } from "./link-notice";
import { useFreshRead } from "./use-fresh-read";

export function FileNoticeClient({
  readAt,
  readNotice,
  ...props
}: LinkNoticeViewProps & {
  readAt: number;
  readNotice: () => Promise<Notice>;
}) {
  const notice = useFreshRead(props.address, readAt, readNotice);
  if (notice === undefined) return <AddressStateView state="loading" />;
  if (notice === null) return <AddressStateView state="unknown" />;
  return (
    <LinkNoticeView
      {...props}
      {...notice}
      address={notice.address ?? props.address}
      back={notice.back ?? props.back}
    />
  );
}
