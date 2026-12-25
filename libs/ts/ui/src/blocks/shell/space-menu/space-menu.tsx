"use client";

import { useTranslations } from "#translator";
import { Copy, Ellipsis, Settings } from "lucide-react";
import { useId } from "react";
import { useFormats } from "../../../format";
import { Icon } from "../../../icon";
import { IconButton } from "../../../primitives/icon-button";
import { Link } from "../../../primitives/link";
import {
  Menu,
  MenuContent,
  MenuGroup,
  MenuGroupLabel,
  MenuItem,
  MenuTrigger,
} from "../../../primitives/menu";
import styles from "./space-menu.module.css";

export type SpaceMenuProps = {
  spaceName: string;
  peopleCount: number;
  agentCount: number;
  onOpenMembers: () => void;
  onOpenJoinPrompt: () => void;
  /** Absent when the viewer cannot leave the space. */
  onLeave?: () => void;
  /** Renders the phone sheet's head, for a switcher's `currentSpaceMenu`. */
  phone: boolean;
};

export type SpaceMenuFootProps = Pick<SpaceMenuProps, "onLeave"> & {
  onOpenSettings?: () => void;
};

export function SpaceMenu({
  spaceName,
  peopleCount,
  agentCount,
  onOpenMembers,
  onOpenJoinPrompt,
  onLeave,
  phone,
}: SpaceMenuProps) {
  const t = useTranslations();
  const formats = useFormats();
  const title = useId();
  const people = t("ui.blocks.spaceMenu.people", {
    number: peopleCount,
    count: formats.number(peopleCount),
  });
  const agents = t("ui.blocks.spaceMenu.agents", {
    number: agentCount,
    count: formats.number(agentCount),
  });
  const copyJoinPrompt = t("ui.blocks.spaceMenu.copyJoinPrompt");
  const spaceActions = t("ui.blocks.spaceMenu.spaceActions");

  if (phone)
    return (
      <MenuGroup aria-labelledby={title} className={styles.sheet}>
        <MenuGroupLabel id={title} className={styles.title}>
          {spaceName}
        </MenuGroupLabel>
        <div className={styles.row}>
          <span className={styles.counts}>
            <MenuItem
              value="members"
              className={styles.people}
              onSelect={onOpenMembers}
            >
              {people}
            </MenuItem>
            <span aria-hidden="true">·</span>
            <span>{agents}</span>
          </span>
          <MenuItem
            value="join-prompt"
            className={styles.copy}
            aria-label={copyJoinPrompt}
            onSelect={onOpenJoinPrompt}
          >
            <Icon icon={Copy} />
          </MenuItem>
        </div>
      </MenuGroup>
    );

  return (
    <div role="group" aria-label={spaceName} className={styles.row}>
      <span className={styles.counts}>
        <Link render={<button type="button" />} onClick={onOpenMembers}>
          {people}
        </Link>
        <span aria-hidden="true">·</span>
        <span>{agents}</span>
      </span>
      <span className={styles.actions}>
        <IconButton
          icon={Copy}
          label={copyJoinPrompt}
          onClick={onOpenJoinPrompt}
        />
        {onLeave && (
          <Menu presentation="popover">
            <MenuTrigger
              render={<IconButton icon={Ellipsis} label={spaceActions} />}
            />
            <MenuContent aria-label={spaceActions}>
              <MenuItem value="leave" onSelect={onLeave}>
                {t("ui.blocks.spaceMenu.leave")}
              </MenuItem>
            </MenuContent>
          </Menu>
        )}
      </span>
    </div>
  );
}

/** The phone sheet's foot, for a switcher's `currentSpaceFoot`. */
export function SpaceMenuFoot({ onLeave, onOpenSettings }: SpaceMenuFootProps) {
  const t = useTranslations();
  return (
    <>
      {onOpenSettings && (
        <MenuItem value="settings" onSelect={onOpenSettings}>
          <Icon icon={Settings} />
          {t("ui.blocks.spaceMenu.settings")}
        </MenuItem>
      )}
      {onLeave && (
        <MenuItem value="leave" onSelect={onLeave}>
          {t("ui.blocks.spaceMenu.leave")}
        </MenuItem>
      )}
    </>
  );
}
