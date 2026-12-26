"use client";

import { useTranslations } from "#translator";
import {
  Dialog,
  DialogBackdrop,
  DialogClose,
  DialogContent,
  DialogHeader,
  DialogTitle,
} from "@lorebay/ui/dialog";
import { Kbd } from "@lorebay/ui/kbd";
import { Link } from "@lorebay/ui/link";
import { Notice } from "@lorebay/ui/notice";
import { SwitchRow } from "@lorebay/ui/switch";
import { EmailUs } from "./email-us";
import css from "./frame-shortcuts.module.css";
import type { Shortcut } from "./shortcuts";

export function FrameShortcuts({
  open,
  shortcuts,
  singleKeys,
  refused,
  helpEmail,
  apiReferenceHref,
  onOpenChange,
  onSingleKeys,
}: {
  open: boolean;
  shortcuts: readonly Shortcut[];
  singleKeys: boolean;
  refused?: boolean;
  helpEmail?: string;
  apiReferenceHref?: string;
  onOpenChange: (open: boolean) => void;
  onSingleKeys?: (enabled: boolean) => void;
}) {
  const t = useTranslations();
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogBackdrop />
      <DialogContent>
        <DialogHeader>
          <DialogTitle>{t("web.shell.account.help")}</DialogTitle>
          <DialogClose aria-label={t("web.shell.shortcuts.close")} />
        </DialogHeader>
        {onSingleKeys && (
          <>
            <SwitchRow
              label={t("web.shell.shortcuts.singleKeys")}
              switchProps={{
                checked: singleKeys,
                onCheckedChange: onSingleKeys,
              }}
            />
            {refused && (
              <Notice className={css.refused} tone="warning" role="status">
                {t("web.shell.shortcuts.refused")}
              </Notice>
            )}
          </>
        )}
        <dl className={css.bindings}>
          {shortcuts.map(({ id, keys, label }) => (
            <div key={id}>
              <dt>{label}</dt>
              <dd>
                {keys.map((key) => (
                  <Kbd key={key}>{key}</Kbd>
                ))}
              </dd>
            </div>
          ))}
        </dl>
        {helpEmail && <EmailUs address={helpEmail} />}
        {apiReferenceHref && (
          <p className={css.apiLink}>
            <Link href={apiReferenceHref}>
              {t("web.shell.apiReference.title")}
            </Link>
          </p>
        )}
      </DialogContent>
    </Dialog>
  );
}
