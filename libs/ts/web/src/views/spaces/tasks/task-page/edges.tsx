import { useTranslations } from "#translator";
import { AddressStateView } from "../../../../shell/not-found/address-state-view";
import { OfflineNotice } from "../../../../shell/state-view";
import { CapabilityLine } from "@lorebay/ui/capability-line";
import type { TaskView } from "./use-task";
export { LoadingTask, useServerMarkup } from "./task-loading";

export function MissingTask({ view }: { view: TaskView }) {
  const t = useTranslations();
  return (
    <AddressStateView
      state={view.availability === "no-access" ? "no-access" : "unknown"}
      phone={view.phone}
      backLabel={t("web.tasks.taskPage.backToSpaces")}
      onBack={
        view.onBack ??
        (view.backHref
          ? () => {
              view.navigate(view.backHref ?? "");
            }
          : undefined)
      }
    />
  );
}

export function TaskAvailability({
  offline,
  retry,
}: {
  offline: boolean;
  retry: () => void;
}) {
  const t = useTranslations();
  if (offline)
    return (
      <OfflineNotice onRetry={retry}>
        {t("web.tasks.taskPage.offlineLastSaved")}
      </OfflineNotice>
    );
  return (
    <CapabilityLine cause="read-only">
      {t("web.tasks.taskPage.spaceReadOnly")}
    </CapabilityLine>
  );
}
