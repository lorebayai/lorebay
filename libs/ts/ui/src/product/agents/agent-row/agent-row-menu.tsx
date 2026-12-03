import { Copy, Ellipsis, X } from "lucide-react";
import { Icon } from "../../../icon";
import { IconButton } from "../../../primitives/icon-button";
import {
  Menu,
  MenuContent,
  MenuItem,
  MenuSeparator,
  MenuTrigger,
} from "../../../primitives/menu";
import styles from "./agent-row.module.css";

export type AgentRowActions = {
  onCopyStop: () => void;
  onCopyRename: () => void;
  onDisconnect: () => void;
};

export function AgentRowMenu({
  name,
  actions,
}: {
  name: string;
  actions: AgentRowActions;
}) {
  return (
    <Menu>
      <MenuTrigger
        className={styles.more}
        render={<IconButton icon={Ellipsis} label={`More for ${name}`} />}
      />
      <MenuContent align="end">
        <MenuItem onSelect={actions.onCopyStop}>
          <Icon icon={Copy} /> Copy a stop prompt
        </MenuItem>
        <MenuItem onSelect={actions.onCopyRename}>
          <Icon icon={Copy} /> Copy a rename prompt
        </MenuItem>
        <MenuSeparator />
        <MenuItem variant="danger" onSelect={actions.onDisconnect}>
          <Icon icon={X} /> Disconnect {name}…
        </MenuItem>
      </MenuContent>
    </Menu>
  );
}
