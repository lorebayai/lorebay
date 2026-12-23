import { Button } from "@lorebay/ui/button";
import { OutcomeLine, type WriteOutcome } from "@lorebay/ui/outcome-line";
import {
  PeopleFacts,
  SpaceTile,
  type DirectorySpace,
} from "@lorebay/ui/space-card";

import { FrameOfflineNotice } from "../../../../shell/frame-offline-notice";
import css from "./join-space-view.module.css";

export type JoinSpaceViewProps = {
  space: DirectorySpace;
  outcome?: WriteOutcome;
  phone?: boolean;
  onJoin: () => void;
};

export function JoinSpaceView({
  space,
  outcome,
  phone = false,
  onJoin,
}: JoinSpaceViewProps) {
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
      <Button
        variant="primary"
        size={phone ? "touch" : "lg"}
        className={css.button}
        loading={outcome?.kind === "pending"}
        aria-label={`Join ${space.name}`}
        onClick={onJoin}
      >
        Join
      </Button>
      <OutcomeLine className={css.outcome} outcome={outcome} />
    </div>
  );
}
