import { useTranslations } from "#translator";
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
  const t = useTranslations();
  return (
    <Menu>
      <MenuTrigger
        data-agent-action="more"
        className={styles.more}
        render={
          <IconButton
            icon={Ellipsis}
            label={t("ui.agents.agentRowMenu.more", {
              name: `\u2068${name}\u2069`,
            })}
          />
        }
      />
      <MenuContent align="end">
        <MenuItem onSelect={actions.onCopyStop}>
          <Icon icon={Copy} /> {t("ui.agents.agentRowMenu.stopPrompt")}
        </MenuItem>
        <MenuItem onSelect={actions.onCopyRename}>
          <Icon icon={Copy} /> {t("ui.agents.agentRowMenu.renamePrompt")}
        </MenuItem>
        <MenuSeparator />
        <MenuItem variant="danger" onSelect={actions.onDisconnect}>
          <Icon icon={X} />{" "}
          {t.rich("ui.agents.agentRowMenu.disconnect", {
            agent: name,
            name: (chunks) => <bdi>{chunks}</bdi>,
          })}
        </MenuItem>
      </MenuContent>
    </Menu>
  );
}
