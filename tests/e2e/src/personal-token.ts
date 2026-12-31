import { expect } from "@playwright/test";

import type { Session } from "./fixtures";
import { SignInPage } from "./pages/sign-in";
import { loginOf, type Person } from "./target";

/** Creates a script credential through the CLI and its browser confirmation. */
export async function makePersonalToken(
  session: Session,
  web: string,
  person: Person,
  name: string,
): Promise<Readonly<Record<string, string>>> {
  const creating = await session.cli.spawnWithBrowser(
    "token",
    "create",
    name,
    "--can",
    "read-write",
  );
  try {
    await session.page.goto(creating.url);
    await session.page
      .getByRole("button", { name: "Confirm", exact: true })
      .click();
    const needsSignIn = await Promise.race([
      session.page
        .getByLabel("Password", { exact: true })
        .waitFor()
        .then(() => true),
      session.page
        .getByRole("heading", {
          name: "Confirmed. Go back to the Lorebay CLI.",
          exact: true,
        })
        .waitFor()
        .then(() => false),
    ]);
    if (needsSignIn) {
      await new SignInPage(session.page, web).submit(
        loginOf(person),
        person.password,
      );
      await session.page
        .getByRole("button", { name: "Confirm", exact: true })
        .click();
    }
    const created = await creating.wait();
    expect(created.exitCode).toBe(0);
    const lines = created.stdout.split("\n");
    const token = lines
      .find((line) => line.startsWith("LOREBAY_TOKEN="))
      ?.slice("LOREBAY_TOKEN=".length);
    const server = lines
      .find((line) => line.startsWith("LOREBAY_SERVER="))
      ?.slice("LOREBAY_SERVER=".length);
    if (!token || !server)
      throw new Error("token create did not print its script environment");
    return { LOREBAY_TOKEN: token, LOREBAY_SERVER: server };
  } finally {
    creating.kill();
  }
}
