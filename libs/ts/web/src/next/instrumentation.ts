export async function register(): Promise<void> {
  if (process.env.NEXT_RUNTIME !== "nodejs") return;

  const { getConfig } = await import("../server/config");
  getConfig();
  const [{ host }, { checkHost }] = await Promise.all([
    import("@host"),
    import("../host"),
  ]);
  checkHost(host);
}
