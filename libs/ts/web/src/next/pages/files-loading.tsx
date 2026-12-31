"use client";

import { FilesPageLoading as FilesLoadingView } from "../../views/spaces/files/files-page/files-loading";

export default function FilesLoading({ phone }: { phone?: boolean } = {}) {
  return <FilesLoadingView phone={phone} />;
}
