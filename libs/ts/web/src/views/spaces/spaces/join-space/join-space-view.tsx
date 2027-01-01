import { Button } from "@lorebay/ui/button";
import { FocusedPage } from "@lorebay/ui/focused-page";
import { Logo } from "@lorebay/ui/logo";
import { OutcomeLine, type WriteOutcome } from "@lorebay/ui/outcome-line";
import {
  PeopleFacts,
  SpaceTile,
  type DirectorySpace,
} from "@lorebay/ui/space-card";

import { FrameOfflineNotice } from "../../../../shell/frame-offline-notice";
import css from "./join-space-view.module.css";
import { useTranslations } from "#translator";

export type JoinSpaceViewProps = {
  space: DirectorySpace;
  /** Reached by an address under the space, such as a task's. */
  linked?: boolean;
  frame?: "shell" | "standalone";
  outcome?: WriteOutcome;
  phone?: boolean;
  onJoin: () => void;
};

export function JoinSpaceView({
  space,
  linked = false,
  frame = "shell",
  outcome,
  phone = false,
  onJoin,
}: JoinSpaceViewProps) {
  const t = useTranslations();
  const action = (
    <Button
      variant="primary"
      size={phone ? "touch" : "lg"}
      className={phone ? css.buttonPhone : css.button}
      loading={outcome?.kind === "pending"}
      aria-label={t("web.spaces.joinSpace.joinLabel", {
        name: `\u2068${space.name}\u2069`,
      })}
      onClick={onJoin}
    >
      {t("web.spaces.joinSpace.join")}
    </Button>
  );
  if (frame === "standalone") {
    return (
      <FocusedPage
        fullScreen
        align="center"
        brand={<Logo size="lg" />}
        trust={<SpaceTile space={space} large />}
        title={<h1 dir="auto">{space.name}</h1>}
        description={
          <div className={css.meta}>
            {space.about && (
              <p className={css.about} dir="auto">
                {space.about}
              </p>
            )}
            <PeopleFacts space={space} className={css.facts} />
          </div>
        }
      >
        <div className={css.standaloneBody}>
          <FrameOfflineNotice />
          {linked && (
            <p className={css.offer}>{t("web.spaces.joinSpace.offer")}</p>
          )}
          {action}
          <OutcomeLine className={css.outcome} outcome={outcome} />
        </div>
      </FocusedPage>
    );
  }
  return (
    <div className={css.join} data-phone={phone ? "" : undefined}>
      <div className={css.main}>
        <SpaceTile space={space} large />
        <h1 dir="auto">{space.name}</h1>
        <FrameOfflineNotice />
        {space.about && (
          <p className={css.about} dir="auto">
            {space.about}
          </p>
        )}
        <PeopleFacts space={space} className={css.facts} />
        {linked && (
          <p className={css.offer}>{t("web.spaces.joinSpace.offer")}</p>
        )}
      </div>
      {action}
      <OutcomeLine className={css.outcome} outcome={outcome} />
    </div>
  );
}
