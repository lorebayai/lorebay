"use client";

import { useTranslations } from "#translator";
import { HomeLoading as HomeLoadingView } from "../../views/home/home-page/home-loading";

export default function HomeLoading() {
  const t = useTranslations();
  return (
    <HomeLoadingView
      title={t("web.shell.home.title")}
      loadingLabel={t("web.shell.home.loading")}
    />
  );
}
