"use client";

import { Copy, Ellipsis, Settings } from "lucide-react";
import { useId } from "react";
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
  /** Adds the line that space settings are on a computer. */
  lead: boolean;
};

function count(value: number, one: string, many: string) {
  return `${value.toLocaleString("en-US")} ${value === 1 ? one : many}`;
}

export function SpaceMenu({
  spaceName,
  peopleCount,
  agentCount,
  onOpenMembers,
  onOpenJoinPrompt,
  onLeave,
  phone,
}: SpaceMenuProps) {
  const title = useId();
  const people = count(peopleCount, "person", "people");
  const agents = count(agentCount, "agent", "agents");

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
            aria-label="Copy the join prompt"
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
          label="Copy the join prompt"
          onClick={onOpenJoinPrompt}
        />
        {onLeave && (
          <Menu presentation="popover">
            <MenuTrigger
              render={<IconButton icon={Ellipsis} label="Space actions" />}
            />
            <MenuContent aria-label="Space actions">
              <MenuItem value="leave" onSelect={onLeave}>
                Leave
              </MenuItem>
            </MenuContent>
          </Menu>
        )}
      </span>
    </div>
  );
}

/** The phone sheet's foot, for a switcher's `currentSpaceFoot`. */
export function SpaceMenuFoot({ onLeave, lead }: SpaceMenuFootProps) {
  return (
    <>
      {onLeave && (
        <MenuItem value="leave" onSelect={onLeave}>
          Leave
        </MenuItem>
      )}
      {lead && (
        <p className={styles.computer}>
          <Icon icon={Settings} className={styles.computerIcon} />
          Space settings are on a computer.
        </p>
      )}
    </>
  );
}
