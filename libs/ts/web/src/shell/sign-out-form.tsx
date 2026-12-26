import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import type { ComponentProps } from "react";
import styles from "./sign-out-form.module.css";

/** Signs out without scripts, where the account menu can't open. */
export function SignOutForm({
  action,
}: Pick<ComponentProps<"form">, "action">) {
  const t = useTranslations();
  return (
    <form className={styles.form} action={action}>
      <Button type="submit" size="page-action">
        {t("web.shell.account.signOut")}
      </Button>
    </form>
  );
}
