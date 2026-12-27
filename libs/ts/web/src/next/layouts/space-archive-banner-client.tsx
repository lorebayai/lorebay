"use client";

import { useTranslations } from "#translator";
import { Banner } from "@lorebay/ui/banner";
import { Button } from "@lorebay/ui/button";
import { OutcomeLine } from "@lorebay/ui/outcome-line";
import { Archive } from "lucide-react";
import { useContext, type ReactNode } from "react";

import { FrameOfflineRetry } from "../../shell/offline-retry";
import { useRestoreSpace } from "../pages/space-restore";
import css from "./space.module.css";

export function SpaceArchiveBannerClient({
  namespace,
  space,
  by,
  date,
  dateTime,
  canRestore,
}: {
  namespace: string;
  space: string;
  by?: string;
  date?: string;
  dateTime?: string;
  canRestore: boolean;
}) {
  const t = useTranslations();
  const offline = useContext(FrameOfflineRetry);
  const restore = useRestoreSpace(namespace);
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
    <>
      <Banner
        tone="neutral"
        icon={Archive}
        titleElement="span"
        title={title}
        actions={
          canRestore && !offline ? (
            <Button
              className={css.restore}
              variant="secondary"
              loading={outcome?.kind === "pending"}
              focusableWhenDisabled
              onClick={() => {
                void restore.run(space, dateTime);
              }}
            >
              {t("web.spaces.archiveBanner.restore")}
            </Button>
          ) : undefined
        }
      />
      {outcome?.kind !== "pending" && <OutcomeLine outcome={outcome} />}
    </>
  );
}
