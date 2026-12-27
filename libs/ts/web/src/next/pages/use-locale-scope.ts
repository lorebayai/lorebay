import { useLocale } from "#translator";
import { useState } from "react";

export type LocaleScope = { locale: string };

export function useLocaleScope(): LocaleScope {
  const locale = useLocale();
  const [scope, setScope] = useState({ locale });
  if (scope.locale !== locale) setScope({ locale });
  return scope;
}
