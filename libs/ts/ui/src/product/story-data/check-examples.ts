import { space, world } from "./world";

export const checkGoal = {
  name: space("crew")?.name ?? world.org.name,
  due: "Due December 10",
  status: "On track",
  checks: [
    { id: "print", label: "Print contract is signed", mark: "done" },
    { id: "mail", label: "Launch mail is written", mark: "done" },
    { id: "faq", label: "FAQ is public", mark: "done" },
    { id: "page", label: "Refund policy is ready", mark: "waiting" },
    { id: "signup", label: "142 of 200 people signed up", mark: "open" },
    { id: "press", label: "Press note is out", mark: "open" },
  ],
  refusal: "Your answer didn't go through. Try again.",
} as const;
