"use client";

import { AddressStateView } from "../shell/not-found/address-state-view";

export default function ErrorPage({ retry }: { retry: () => void }) {
  return (
    <main>
      <AddressStateView state="error" onRetry={retry} />
    </main>
  );
}
