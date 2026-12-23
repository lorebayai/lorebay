import { englishTranslator } from "./translator";
import { space, world } from "@lorebay/ui/story-data";
import { ageText } from "../views/spaces/requests/request";
import { countPeopleRequestVerbs } from "../views/spaces/requests/waiting-on-people/waiting-on-people-view";
import type { OverviewWidget } from "../views/spaces/spaces/space-overview/overview-widgets";
import { requiredFixture } from "./required-fixture";
import { listGoalFixtures } from "./space-goals";
import { overviewDay, widgets } from "./space-overview-data";
import { listTaskFixtures } from "./space-tasks";
import { requestInventory } from "./space-waiting";
import { crewAddress, spaceActor } from "./spaces-shared";

const crew = requiredFixture(space("crew"), "Crew launch");

const questions = requestInventory(listTaskFixtures("default")).flatMap(
  ({ request }) =>
    request.kind === "Question" &&
    request.target.spaceId === crew.id &&
    request.assignedTo
      ? [{ ...request, who: request.assignedTo }]
      : [],
);

const sampleGoals = ["all-health", "waiting-group"].flatMap((state) =>
  listGoalFixtures(state, false),
);
const goalByHealth = [
  ["off", "G-8"],
  ["blocked", "G-18"],
  ["risk", "G-4"],
  ["missing", "G-10"],
  ["on", "G-16"],
  ["noagent", "G-301"],
  ["proposed", "G-15"],
] as const;
type GoalCounts = Partial<Record<(typeof goalByHealth)[number][0], number>>;

export function waitingFigure(ages: readonly number[]): OverviewWidget {
  const [title, , , icon] = widgets.waiting;
  const requests = ages.map((minutes, index) => {
    const question = requiredFixture(
      questions[index % questions.length],
      "Crew launch question",
    );
    return {
      ...question,
      id: `${question.id}-${String(index + 1)}`,
      age: ageText(englishTranslator, minutes),
      minutes,
    };
  });
  return {
    title,
    icon,
    empty: requests.length === 0,
    content: {
      type: "waiting",
      reader: world.me.name,
      ownCount: 0,
      waitCount: requests.length,
      verbCounts: countPeopleRequestVerbs(requests).map(({ verb, count }) => ({
        label: "to " + verb,
        count,
      })),
      blockingCount: requests.filter(({ blocking }) => blocking).length,
      oldestWait: ages.length
        ? ageText(englishTranslator, Math.max(...ages))
        : undefined,
      others: requests.map(({ id, asker, question, who, age, minutes }) => ({
        id,
        preview: false,
        agent: asker,
        q: question,
        who,
        age,
        minutes,
      })),
      actors: Object.fromEntries(
        requests.map(({ asker }) => [asker, spaceActor(asker)]),
      ),
      shortcuts: false,
      hasReceipt: false,
    },
  };
}

export function goalsFigure(counts: GoalCounts): OverviewWidget {
  const [title, , , icon] = widgets.goals;
  return {
    title,
    icon,
    empty: false,
    content: {
      type: "goals",
      day: overviewDay,
      spaces: [{ id: crew.id, name: crew.name, href: crewAddress }],
      goals: goalByHealth.flatMap(([state, key]) => {
        const goal = requiredFixture(
          sampleGoals.find((item) => item.key === key),
          key,
        );
        return Array.from({ length: counts[state] ?? 0 }, (_, index) => {
          const copy = index ? String(index + 1) : undefined;
          return {
            key: copy ? `${key}-${copy}` : key,
            name: copy ? `${goal.title} ${copy}` : goal.title,
            space: crew.id,
            state,
            owner: goal.owner,
            passed: goal.checks.filter((check) => check.state === "passed")
              .length,
            total: goal.checks.length,
          };
        });
      }),
    },
  };
}
