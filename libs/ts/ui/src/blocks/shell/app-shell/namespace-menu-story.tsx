import { ChevronDown, Settings } from "lucide-react";
import { Icon } from "../../../icon";
import {
  Menu,
  MenuContent,
  MenuItem,
  MenuTrigger,
  type MenuProps,
} from "../../../primitives/menu";
import { SlotPlaceholder } from "../../../primitives/slot-placeholder";
import { Tile } from "../../../primitives/tile";
import styles from "./app-shell-stories.module.css";

export function NamespaceMenuStory({
  name,
  initial,
  presentation,
}: {
  name: string;
  initial: string;
  presentation?: MenuProps["presentation"];
}) {
  const phone = presentation === "sheet";

  return (
    <Menu presentation={presentation}>
      <MenuTrigger
        aria-label={`${initial} ${name} menu`}
        className={styles.namespaceTrigger}
        data-namespace-menu-trigger=""
        data-phone={phone || undefined}
      >
        <Tile
          letter={initial}
          tone="inverse"
          variant="label"
          size={phone ? "phone" : "md"}
        />
        {phone && (
          <>
            {/* Keeps the visible text "R Name", which the trigger's label starts with. */}{" "}
            <span className={styles.namespaceLabel}>{name}</span>
            <Icon icon={ChevronDown} size="sm" />
          </>
        )}
      </MenuTrigger>
      <MenuContent aria-label={name} side={phone ? "bottom" : "right"}>
        <MenuItem value="settings">
          <Icon icon={Settings} size="sm" />
          {name} settings
        </MenuItem>
        <SlotPlaceholder name="namespaceMenuEnd" layout="block" />
      </MenuContent>
    </Menu>
  );
}
