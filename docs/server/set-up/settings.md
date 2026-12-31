# Change a setting

**Applies to:** Self-hosted only.

Edit your server settings file (`lorebayd.json`) or set the matching
`LOREBAY__` environment variable (nested keys use `__`), then restart
`lorebayd`. It refuses to start and names every unknown key or invalid value.

For every key, its default, its allowed range, the loading order and the
variables the renderer and the web process read, see
[All settings](../../reference/server-owners/configuration.md).
