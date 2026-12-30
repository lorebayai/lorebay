# Deployment

Install Lorebay on a server host and maintain its HTTPS entry point. Each
installation method has its own guide; shared tools live in `common/`.

## Usage

Follow the [native installation guide](native/README.md) for systemd services
behind nginx on a supported Linux host, or the [Docker Compose guide](docker/README.md)
for the container deployment.

A person approves what an agent asks only on the web, so the server needs its
web process, with the space pages or the Inbox on. Without them an agent's ask
is refused.

`hash-password` reads a password from standard input, removes one final line
ending and prints an Argon2id PHC hash; it starts no server and accepts no
password argument. The users file is a YAML list or JSON array; each hash is
the command's complete output. Usernames must be unique and use 1 to 63
lowercase ASCII letters, digits or hyphens, starting and ending with a letter
or digit. Reserved namespace names such as `inbox` are refused, and so is a new
username with the shape of an ID (a UUID); one that already has an account keeps
working. A username must not collide with any current or retained namespace
slug, including the default org slug `team`. A name in the users file always
means the same person, so give a new person a new name.
All hashes in a file must share Argon2 parameters. Restart after editing the file. The configuration's `server_admins` names at least one of these usernames as a Server admin; each start makes them org admins.
Changing a hash does not end existing sign-ins or agent sign-ins; to end them,
remove the username, restart, add it back and restart.

```yaml
- username: alice
  password_hash: '$argon2id$v=19$m=19456,t=2,p=1$...'
```

Both guides keep a SQLite database in the data directory, which must be on a
local filesystem. A crash of `lorebayd` can't lose saved writes or corrupt it,
but a sudden power loss can lose the latest saved writes. Back up the data
directory while Lorebay is stopped. Keep `lorebay.sqlite3` and any accompanying
`lorebay.sqlite3-wal` together. See [SQLite's WAL documentation](https://sqlite.org/wal.html#the_wal_file).

### Restore a database

1. Stop all Lorebay processes that use the installation. On native installs,
   run `systemctl stop lorebay-web lorebay`. On Compose, run
   `docker compose --env-file /srv/lorebay.env -f deploy/docker/compose.yml stop`.
2. Set the current SQLite files aside together, including any `-wal` and
   `-shm` files. Restore `lorebay.sqlite3` and its matching WAL, if any, from
   the backup. Preserve the current blob store, including its restore marks,
   and keep the key files needed to read it. If you must restore the whole
   directory, keep a separate copy of any surviving blobs, marks, and keys.
   Set the restored SQLite files' owner to `lorebay` on a native install or
   UID `65532` on Compose, and make them writable by that user.
3. Run the hold command for your installation against the restored database.
   Do this even if you restored the entire data directory. Keep the services
   stopped until the command prints a hold ID.

   **Native:** `cd /opt/lorebay && runuser -u lorebay -- /opt/lorebay/lorebayd restore hold --config /etc/lorebay/lorebayd.json`

   **Compose:** `docker compose --env-file /srv/lorebay.env -f deploy/docker/compose.yml run --rm --no-deps lorebayd restore hold --config /etc/lorebay/lorebayd.json`

4. Start services in the hold: health passes and other requests return
   `503 server.restored`; `restore status` inspects the hold. It persists across
   restarts; this build has no release command. Before releasing a restored
   database, copy operator act records and message marks from the replaced
   database whenever it survives; if lost, run no message started before the restore again.

### Maintenance

The shared [nginx policy](common/nginx.conf.in),
[certificate replacement script](common/replace-certificate.py) and
[Python helpers](common/helpers.py) serve the installation and certificate
tools. The certificate script supports native nginx and container modes;
its commands are in each guide.

Run static Python syntax and nginx configuration checks for all subfolders
from the repository root with Docker, OpenSSL and Python 3.11 or later:

```bash
moon run deploy:check
```

Rotate the token-signing key as the service user so it can read the key file
and leave no root-owned SQLite files. After adding a master key to the key
file, restart every server before rotating because running servers read that
file only once:

```bash
runuser -u lorebay -- /opt/lorebay/lorebayd rotate-signing-key --config /etc/lorebay/lorebayd.json
docker compose --env-file /srv/lorebay.env -f deploy/docker/compose.yml exec lorebayd \
  /usr/local/bin/lorebayd rotate-signing-key --config /etc/lorebay/lorebayd.json
```
