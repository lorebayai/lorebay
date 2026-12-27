export async function register(): Promise<void> {
  if (process.env.NEXT_RUNTIME !== "nodejs") return;

  const [{ host }, { checkHost }, { checkConfig, failStartup }] =
    await Promise.all([
      import("@host"),
      import("../host"),
      import("../server/config"),
    ]);
  try {
    checkConfig(host.environment);
    checkHost(host);
  } catch (error) {
    failStartup(error);
  }
}
