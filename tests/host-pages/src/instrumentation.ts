export async function register() {
  if (process.env.NEXT_RUNTIME !== "nodejs") return;
  const { getFixtureConfig } = await import("./server/config");
  getFixtureConfig();
  const { register: shared } =
    await import("@lorebay/web/next/instrumentation");
  await shared();
}
