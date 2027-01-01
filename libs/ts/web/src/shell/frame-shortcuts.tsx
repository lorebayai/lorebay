"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import {
  Dialog,
  DialogBackdrop,
  DialogClose,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@lorebay/ui/dialog";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "@lorebay/ui/disclosure";
import { Kbd } from "@lorebay/ui/kbd";
import { Link } from "@lorebay/ui/link";
import { Notice } from "@lorebay/ui/notice";
import { SwitchRow } from "@lorebay/ui/switch";
import { EmailUs } from "./email-us";
import css from "./frame-shortcuts.module.css";
import type { Shortcut } from "./shortcuts";

const primaryShortcutIds = new Set([
  "search",
  "inbox",
  "spaces",
  "list-focus",
  "open-item",
  "help",
]);
const primaryShortcutCount = 6;

function BindingList({ shortcuts }: { shortcuts: readonly Shortcut[] }) {
  return (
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
  );
}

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
  const preferred = shortcuts.filter(({ id }) => primaryShortcutIds.has(id));
  const primary = (preferred.length ? preferred : shortcuts).slice(
    0,
    primaryShortcutCount,
  );
  const shown = new Set(primary.map(({ id }) => id));
  const extra = shortcuts.filter(({ id }) => !shown.has(id));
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
        <BindingList shortcuts={primary} />
        {extra.length > 0 && (
          <Disclosure className={css.more}>
            <DisclosureTrigger variant="detail">
              {t("web.shell.shortcuts.seeAllKeys")}
            </DisclosureTrigger>
            <DisclosurePanel>
              <BindingList shortcuts={extra} />
            </DisclosurePanel>
          </Disclosure>
        )}
        {helpEmail && <EmailUs address={helpEmail} />}
        {apiReferenceHref && (
          <p className={css.apiLink}>
            <Link href={apiReferenceHref}>
              {t("web.shell.apiReference.title")}
            </Link>
          </p>
        )}
        <DialogFooter className={css.sheetFooter}>
          <DialogClose render={<Button size="touch" variant="primary" />}>
            {t("web.shell.dialogParts.done")}
          </DialogClose>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
