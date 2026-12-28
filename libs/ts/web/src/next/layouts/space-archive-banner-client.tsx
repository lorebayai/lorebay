"use client";

import { useTranslations } from "#translator";
import {
  archiveEffect,
  restoredSpaceWords,
} from "../../views/spaces/spaces/space-archive-words";
import { Banner } from "@lorebay/ui/banner";
import { Button } from "@lorebay/ui/button";
import { OutcomeLine } from "@lorebay/ui/outcome-line";
import { Archive } from "lucide-react";
import { useContext, useState, type ReactNode } from "react";

import { FrameOfflineRetry } from "../../shell/offline-retry";
import { useRestoreSpace } from "../pages/space-restore";
import css from "./space.module.css";

export function SpaceArchiveBannerClient({
  namespace,
  space,
  archive,
}: {
  namespace: string;
  space: string;
  archive?: {
    by?: string;
    date?: string;
    dateTime?: string;
    canRestore: boolean;
  };
}) {
  const t = useTranslations();
  const offline = useContext(FrameOfflineRetry);
  const restore = useRestoreSpace(namespace);
  const [receipt, setReceipt] = useState<{ dateTime?: string; name: string }>();
  if (receipt && archive && archive.dateTime !== receipt.dateTime)
    setReceipt(undefined);
  if (!archive) {
    return receipt ? (
      <div className={css.banner}>
        <Banner
          tone="success"
          titleElement="span"
          title={restoredSpaceWords(t, receipt.name)}
          role="status"
        />
      </div>
    ) : null;
  }
  const { by, date, dateTime, canRestore } = archive;
  const outcome = restore.attemptFor(space, dateTime)?.outcome;
  const actor = (chunks: ReactNode) => <bdi>{chunks}</bdi>;
  const time = (chunks: ReactNode) => <time dateTime={dateTime}>{chunks}</time>;
  const title = by
    ? date
      ? t.rich("web.spaces.archiveBanner.credited", {
          by,
          date,
          actor,
          when: time,
        })
      : t.rich("web.spaces.archiveBanner.by", { by, actor })
    : date
      ? t.rich("web.spaces.archiveBanner.dated", { date, when: time })
      : t("web.spaces.archiveBanner.archived");

  return (
    <div className={css.banner}>
      <Banner
        tone="neutral"
        icon={Archive}
        titleElement="span"
        title={title}
        layout="stacked"
        detail={archiveEffect(t)}
        actions={
          canRestore && !offline ? (
            <Button
              className={css.restore}
              variant="secondary"
              loading={outcome?.kind === "pending"}
              focusableWhenDisabled
              onClick={async () => {
                const restored = await restore.run(space, dateTime);
                if (restored) setReceipt({ dateTime, name: restored.name });
              }}
            >
              {t("web.spaces.archiveBanner.restore")}
            </Button>
          ) : undefined
        }
      />
      {outcome?.kind !== "pending" && <OutcomeLine outcome={outcome} />}
    </div>
  );
}
