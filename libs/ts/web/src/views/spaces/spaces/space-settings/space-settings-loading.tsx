"use client";

import { useTranslations } from "#translator";
import { Card } from "@lorebay/ui/card";
import { SettingsLayout } from "@lorebay/ui/settings-layout";
import { SettingsRows } from "@lorebay/ui/settings-row";
import { Skeleton } from "@lorebay/ui/skeleton";
import { Tray } from "@lorebay/ui/tray";

import css from "./space-settings-view.module.css";

/** Skeleton placeholder inside `SettingsLayout` while space settings load. */
export function SpaceSettingsLoading({ phone }: { phone: boolean }) {
  const t = useTranslations();
  return (
    <SettingsLayout
      composition="shell"
      title={t("web.spaces.settingsLoading.title")}
      compact={phone}
      hideHeading={phone}
      className={css.page}
    >
      <div
        className={css.placeholder}
        aria-busy="true"
        role="status"
        aria-label={t("web.spaces.settingsLoading.ariaLabel")}
      >
        {phone ? (
          <Card size="tight" className={css.phoneIndex}>
            {Array.from({ length: 6 }, (_, row) => (
              <div className={css.phonePlaceholderRow} key={row}>
                <Skeleton shape="circle" className={css.phonePlaceholderIcon} />
                <Skeleton className={css.placeholderLabel} />
              </div>
            ))}
          </Card>
        ) : (
          [
            { rows: 3, headed: false },
            { rows: 5, headed: true },
            { rows: 4, headed: true },
          ].map(({ rows, headed }, group) => (
            <Tray key={group}>
              {headed && <Skeleton className={css.placeholderTitle} />}
              <Card size="tight" className={css.rows}>
                <SettingsRows>
                  {Array.from({ length: rows }, (_, row) => (
                    <div className={css.placeholderRow} key={row}>
                      <Skeleton className={css.placeholderLabel} />
                      <Skeleton className={css.placeholderLine} />
                    </div>
                  ))}
                </SettingsRows>
              </Card>
            </Tray>
          ))
        )}
      </div>
    </SettingsLayout>
  );
}
