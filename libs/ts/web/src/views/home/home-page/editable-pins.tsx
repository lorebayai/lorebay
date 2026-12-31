import { useTranslations } from "#translator";
import { SortableList } from "@lorebay/ui/sortable-list";

export function EditablePins({
  pins,
  onReorder,
}: {
  pins: readonly { id: string; title: string }[];
  onReorder: (pinIds: readonly string[]) => void;
}) {
  const t = useTranslations();
  const pinZones = [
    {
      id: "home-pins",
      label: t("web.home.edit.pinnedItems"),
      emptyLabel: t("web.home.edit.nothingPinned"),
    },
  ];
  return (
    <SortableList
      label={t("web.home.edit.pinOrderLabel")}
      zoneHeadingLevel={2}
      zones={pinZones}
      items={pins.map(({ id, title }) => ({
        id,
        label: title,
        zone: "home-pins",
      }))}
      onReorder={(items) => {
        onReorder(items.map(({ id }) => id));
      }}
    />
  );
}
