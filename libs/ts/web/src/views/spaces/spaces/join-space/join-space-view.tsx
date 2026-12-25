import { Button } from "@lorebay/ui/button";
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
  outcome?: WriteOutcome;
  phone?: boolean;
  onJoin: () => void;
};

export function JoinSpaceView({
  space,
  linked = false,
  outcome,
  phone = false,
  onJoin,
}: JoinSpaceViewProps) {
  const t = useTranslations();
  return (
    <div className={css.join}>
      <SpaceTile space={space} large />
      <h1 dir="auto">{space.name}</h1>
      <FrameOfflineNotice />
      {space.about && (
        <p className={css.about} dir="auto">
          {space.about}
        </p>
      )}
      <PeopleFacts space={space} className={css.facts} />
      {linked && <p className={css.offer}>{t("web.spaces.joinSpace.offer")}</p>}
      <Button
        variant="primary"
        size={phone ? "touch" : "lg"}
        className={css.button}
        loading={outcome?.kind === "pending"}
        aria-label={t("web.spaces.joinSpace.joinLabel", {
          name: `\u2068${space.name}\u2069`,
        })}
        onClick={onJoin}
      >
        {t("web.spaces.joinSpace.join")}
      </Button>
      <OutcomeLine className={css.outcome} outcome={outcome} />
    </div>
  );
}
