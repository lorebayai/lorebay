export async function register() {
  if (process.env.NEXT_RUNTIME !== "nodejs") return;
  const { getConfig } = await import("./server/config");
  getConfig();
  const { register: shared } =
    await import("@lorebay/web/next/instrumentation");
  await shared();
}
