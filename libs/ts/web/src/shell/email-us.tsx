"use client";

import { useTranslations } from "#translator";
import { CopyButton } from "@lorebay/ui/copy-button";
import { Link } from "@lorebay/ui/link";
import { LtrValue } from "@lorebay/ui/ltr-value";
import { useRef } from "react";
import css from "./email-us.module.css";

/** "Email us" with the address after it, for a person with no mail app set up. */
export function EmailUs({ address }: { address: string }) {
  const t = useTranslations();
  const shown = useRef<HTMLElement>(null);
  return (
    <div className={css.line}>
      <Link
        href={`mailto:${encodeURIComponent(address).replace("%40", "@")}`}
        className={css.action}
      >
        {t("web.shell.emailUs.action")}
      </Link>
      <span className={css.address}>
        <LtrValue ref={shown}>{address}</LtrValue>
        <CopyButton
          iconOnly
          size="sm"
          label={t("web.shell.emailUs.copy")}
          text={address}
          selectionRef={shown}
        />
      </span>
    </div>
  );
}
