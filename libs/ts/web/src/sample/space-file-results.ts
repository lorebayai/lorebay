import type { LatestResultsProps } from "@lorebay/ui/latest-results";
import { space, world } from "@lorebay/ui/story-data";
import { requiredFixture } from "./required-fixture";
import { files, taskOf } from "./space-files-data";
import { fileHref } from "./space-files";

const crew = requiredFixture(space("crew"), "Crew launch");
const launchGoal = requiredFixture(
  world.goals.find(({ key, space }) => key === "G-1" && space === crew.id),
  "Crew launch goal",
);
export const fileOrderingResults: LatestResultsProps["results"] = files
  .slice(0, 5)
  .map((file, index) => {
    const oldest = index === 4;
    return {
      id: file.id,
      taskKey: file.task,
      title: file.title,
      href: fileHref(file.filename, file.task) + "?v=" + String(file.version),
      space: { id: crew.id, name: crew.name },
      goal: launchGoal.name,
      agent: { name: taskOf(file).agent },
      file: { name: file.filename, kind: file.kind, facts: "" },
      review: oldest ? "to-review" : "delivered",
      waitsOnId: oldest ? world.me.personal : undefined,
      age: `${String(index + 1)} days`,
      ageMinutes: (index + 1) * 1440,
      deliveredOn: `2026-11-${String(24 - index)}`,
    };
  });
