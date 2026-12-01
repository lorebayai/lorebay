# Library Architecture

- **Status:** Proposed
- **Level:** System
- **Parent:** [Library](../product/library.md)
- **Related:** [Entry points](entry-points.md), [Storage](storage.md),
  [Data model](data-model.md),
  [Access control](../contracts/access-control.md),
  [MCP tools](../contracts/mcp-tools.md)

> The library holds the features every product shares. A product holds
> identity, teams, its entry points and its deployment, and reaches the
> library only through the library's public API and four interfaces.
>
> The library never commits or rolls back the transaction it is handed; it
> never issues or verifies a credential, and names nothing of one product.

## 1. Purpose

A product that wants spaces, tasks, checkpoints, files, Knowledge and the MCP
tools for agents should not have to run a second server beside itself and
repeat identity, teams and storage. The library gives it those features as
Rust crates it builds into its own process, on its own database and file
storage, inside its own transactions and with its own sign-in.

Lorebay is the first product built on the library. It uses the same public
API and the same four interfaces as any other product, so what Lorebay
proves about the boundary holds for a second product.

## 2. Scope

This doc covers what the library holds and what a product holds, the crates,
the public API, the four interfaces a product implements, how writes run and
commit, the settings, the tables, how every write stays correct with
concurrent writers, and how the library is tested on Postgres.

It does not cover:

- deleting a space: no product can delete one;
- an object storage backend, and how one is tested;
- a second product's integration, beyond what the interfaces require;
- how a product maps its own roles to the library's four;
- running one library state across several processes;
- publishing the crates to a registry.

## 3. Boundary

```mermaid
flowchart TD
    person["Person"]
    agent["Agent"]
    subgraph product["Product process"]
        entry["Product entry points<br/>sign-in, pages, own API"]
        impls["Interface implementations"]
        jobs["Process and job scheduling"]
        subgraph library["Library"]
            mcp["MCP layer"]
            ops["Operations"]
            rules["Permission and data rules"]
            data["Data layer"]
        end
    end
    db[("Database")]
    files[("File storage")]
    person -- "product credential" --> entry
    agent -- "product credential" --> mcp
    entry -- "verified caller" --> ops
    mcp -- "ask who is calling" --> impls
    mcp --> ops
    jobs -- "cleanup operations" --> ops
    ops --> rules
    rules -- "roles, names, transactions, URLs" --> impls
    rules --> data
    data --> db
    impls --> db
    impls --> files
```

### 3.1 What the library holds

- **Data:** tenants, their current and retained slugs, their people, spaces,
  tasks, checkpoints, the Scratchpad, files, Knowledge, requests and their keys.
- **Rules:** the four roles, owner, admin, contributor and viewer; what each
  may do; the agent's cap at contributor; and the space and task checks
  every operation runs.
- **Operations:** the domain operations on that data, one per row of the
  permission matrix the library owns, and the two cleanup operations for
  file content.
- **The MCP layer** and its tools, which call the operations.
- **Agent practices:** what an agent follows so that the records it writes
  through the tools make sense, with each practice's backstop, in
  [Agent practices](../contracts/agent-practices.md).
- **Thirteen tables**, listed in [section 12](#12-data).

### 3.2 What a product holds

- the source of people and how they sign in, the credentials it issues, its
  authorization server and the agents people authorize;
- who belongs to which space with which role, and how memberships change;
- who may create or rename a tenant, read tenant metadata or create a space,
  and who owns a space afterward;
- its own entry points: its API router with its response and error formats,
  its pages and its command-line tools;
- the file storage backend, and the file URLs it serves;
- its agent skill: each product writes and ships its own skill, which
  states the library's [agent practices](../contracts/agent-practices.md) and
  the product's own, against the tools' contract in
  [MCP tools](../contracts/mcp-tools.md) and the tool descriptions; the
  library ships no skill;
- the process, the scheduling of background jobs, and the deployment.

For Lorebay this is everything outside the library's folder, with Lorebay's
seven tables.

## 4. Crates

The library lives in the top-level folder `lib/`, as four crates, each
in its own subfolder and named `lorebay-lib-<subfolder>`:

| Crate | Folder | Holds | Depends on |
| --- | --- | --- | --- |
| `lorebay-lib-types` | `lib/types/` | The secret type, hash helper, cursor codec and Unix time conversion | No database, MCP or async crate |
| `lorebay-lib-core` | `lib/core/` | Operations, rules, interfaces, settings, result types, data layer, the storage interface | `lorebay-lib-types`, SeaORM |
| `lorebay-lib-migration` | `lib/migration/` | The library schema and its migrator | SeaORM migration |
| `lorebay-lib-mcp` | `lib/mcp/` | The MCP layer, its tools, the MCP authorization challenge and metadata | `lorebay-lib-core`, the MCP SDK, axum |

- **The library has four crates.** A client that needs only the secret type,
  such as a command-line tool, depends on `lorebay-lib-types` and builds no
  database or MCP layer. The MCP crate can call only the core's public
  operations, as a product's entry point does. The migration crate lets a
  product apply the schema separately from building the server or MCP layer.
  A single crate with layer-selecting features would use Cargo features for
  more than driver selection and let MCP code reach core internals.
- **The folder is `lib/` and the crates carry `lib-`.** The folder holds
  the shared library, not one feature of it. A product's workspace may hold
  its own `core` or `mcp` crate, and a name such as `lorebay-core` says
  nothing about which part of Lorebay it belongs to; `lorebay-lib-*` names
  the shared library and stays unique in any workspace that depends on it.
- **The library depends on nothing of a product.** Nothing in `lib/`
  depends on or links to another top-level folder of this repository,
  except the playbook: a doc may link to a fragment, and an `AGENTS.md` may
  import one. The root Cargo workspace settings and the toolchain are
  shared too. A check that `moon ci` runs enforces it.
- **The build tool finds the crates** through a glob in
  `.moon/workspace.yml`, `lib/*/moon.yml`, since `*/moon.yml` matches
  only top-level folders. With
  source-path IDs the projects are `lib/types`, `lib/core`, `lib/migration`
  and `lib/mcp`. They use the `library` layer, which cannot depend on an
  application.

### 4.1 Database backends and dependencies

- **The library picks no backend.** `lorebay-lib-core` has two features,
  `sqlite` and `postgres`, and no default. Each turns on the matching SeaORM
  driver. `lorebay-lib-mcp` forwards those features to core.
  `lorebay-lib-migration` has its own `sqlite` and `postgres` features without
  a default. Consumers select the driver they use. Lorebay selects `sqlite`.
- **Backend features select drivers.** The product supplies the runtime
  connections. Where a statement must differ between the backends, such as
  keyword search, the data layer picks the form from the connection's
  backend at run time, and one build with both features on serves both.
- **Entity generation has its own feature.** The migration crate's
  `entity-generation` feature turns on `postgres` and builds the development
  helpers and binary for Postgres schema generation. A product that selects
  only a driver builds neither helper nor binary.
- **Versions are declared once,** in the root `[workspace.dependencies]`,
  which declares SeaORM and its migration crate with no driver feature. Its
  entries carry only the features every crate that inherits them needs,
  and each crate adds its own, so a product's choices do not reach the
  library's dependencies.
- **The four crates share one version,** and the boundary check fails when
  they differ. A consumer in another repository pins all library crates it
  uses to the same commit, or to the same release tag once one exists, and
  sets `features = ["postgres"]` or `features = ["sqlite"]` on the crates
  that select a driver. See the
  [manifest example](../../README.md#usage). A second check that `moon ci`
  runs packages the four crates and builds each from its own package, as a
  product outside the repository would.
- **Four dependencies are public.** The public API exposes SeaORM connections
  and transactions, the SeaORM migration trait implemented by `Migrator`,
  `http` request headers, and the axum MCP router. Consumers use compatible
  releases of `sea-orm` and `sea-orm-migration` 2, `http` 1, and `axum` 0.8
  so Cargo can unify those dependencies.

## 5. Public API

The library makes public what a product needs to build its entry points
and its implementations, and nothing more:

- `lorebay-lib-types`: the secret type, whose debug output is redacted,
  `sha256_hex`, the cursor codec shared by list operations, and conversion
  from a caller-supplied `SystemTime` to Unix milliseconds.
- `lorebay-lib-core`:
  - the library state and its settings ([section 11](#11-settings));
  - the four interfaces and the types they exchange
    ([section 6](#6-interfaces));
  - the write entry ([section 7](#7-writes-and-transactions));
  - one function per operation, with its input, result and error types,
    and the steps before and after the write of the operations that call
    storage ([section 7.1](#71-run-one-write));
  - the two cleanup operations, and the read that checks a download against its
    record;
  - tenant creation and renaming, slug availability and resolution, and batch
    tenant reads by ID and slug ([section 8](#8-tenant-and-space-numbers));
  - the read that resolves a space key for a caller, inside the transaction
    it is handed: it checks the tenant, answers a missing space or one of
    another tenant as not found, and returns the space's ID and number
    ([section 7.1](#71-run-one-write)).
- `lorebay-lib-migration`: the library's `Migrator`, which products import
  directly to apply the library schema through `up_in_transaction`. The
  `entity-generation` feature adds disposable database helpers and schema
  validation for the generation binary
  ([section 12](#12-data)).
- `lorebay-lib-mcp`: one function that returns the router a product
  mounts at the root of its origin.

Entities, repositories and the role checks stay private. Products reach data
through the operations and reads above, apart from the read-only join contract
in [section 12](#12-data).

- **Results are shared, not duplicated.** The operations' result types,
  such as a task with its files or one page of spaces, live in
  `lorebay-lib-core` and serialize to the field names both entry points
  return. The MCP layer serializes them into tool results; a product may
  serialize them in its own responses, as Lorebay does, or map them to its
  own format. Keeping them in a product's router was rejected because the
  MCP layer may not depend on a product, and copying them into the MCP crate
  lets the two entry points drift.
- **Inputs validate themselves.** Input types, such as a task title or a
  checkpoint, check their own length and format when built. Task changes,
  statuses and page sizes have shared validation and field errors. Each entry
  point maps those errors to its protocol. Page sizes and input lengths are
  constants.
- **Public enums and settings can grow.** The error enums, the write
  labels, the settings and the interface set are non-exhaustive: a product
  builds the settings and the interface set with their builders and handles
  variants it does not know, so adding one is not a breaking change.
- **Errors carry codes, not HTTP.** Each area of operations has one error
  enum with no HTTP status and no response body. Each error has a stable
  code, such as `task.not_found`, which the MCP layer puts in the tool error
  and a product may reuse in its own. Library error text names no kind of
  credential; a product's entry point writes the text about its own
  credentials.
- **The hash helper is `sha256_hex`.** It names what it computes, for any
  input. Its output is part of the cursor format and must not change.

## 6. Interfaces

The library defines four interfaces, and the product implements each. All
four are trait objects held in the library state, so the state, the
operations and the MCP layer have one concrete type and no generic
parameter. Each method that waits returns a boxed future. An interface whose
implementations fail in unrelated ways reports failure as one opaque error.

### 6.1 Caller

**Turns a request's credential into a caller.** The MCP layer hands the
interface the request's headers, so the library never parses a credential,
and gets one of three answers: a caller, unauthorized, or an internal
failure.

A **caller** names:

- the person, by the product's ID;
- the agent, when an agent calls: its name, which is unique among the
  person's agents;
- the tenant of the call: a tenant ID ([section 8](#8-tenant-and-space-numbers)).

Every implementation:

- checks the credential on every request, so an agent sign-in
  revoked, a member removed and a person deleted take effect on the next
  request; how long a person stays signed in is the product's rule;
- gives one person's agents distinct names;
- is asked outside any transaction, before the operation starts.

The library issues and verifies no credential. A product's own entry point
verifies its callers in its own way, builds the caller type and calls the
operations; only the MCP layer asks this interface.

### 6.2 Space roles

**A person's role in a space, and the person's memberships in a tenant.**
The product keeps memberships wherever it likes: in the library's database,
in its own, or in a directory it asks. The library sees them only through
two methods; no query or table crosses the interface, and the only
database type is the transaction the operation handle carries.

| Method | Takes | Answers |
| --- | --- | --- |
| Role | The operation handle, the person, the space | One of the four roles, or none |
| Memberships | The operation handle, the person, the tenant, the last space number already listed, a limit | Up to the limit of the person's memberships in the tenant with a higher space number, in increasing space number: each a space ID, its number and the role |

- **The operation handle** is the library's own type. It says whether the
  call belongs to a read or a write, and carries the operation's write or
  read transaction, per
  [section 7.2](#72-interfaces-inside-an-operation). An implementation that
  keeps memberships in the library's database reads through it and never
  takes another connection; one that keeps them elsewhere ignores it.
- **The library caps an agent's role** at contributor itself.
- **On a write the implementation may lock** what it reads and hold the
  lock until the commit, through the handle's transaction. Content operations
  ask for the role before locking content rows; person-removal ordering
  follows [section 13](#13-concurrent-writers).
- **Memberships come in space-number order.** The library gives every space
  its number within its tenant ([section 8](#8-tenant-and-space-numbers)). A
  number never changes, so the product can keep it with each membership and
  answer in that order. Listing one page of spaces takes two steps: the
  library asks for one more membership than the page size, after the cursor's
  number, then loads those spaces in one statement and drops any that is
  missing or belongs to another tenant. One more membership than the page
  tells whether another page follows; the next cursor is the number of the
  last membership on the page. A page therefore reads at most one page of
  memberships and one page of spaces, however many spaces the person is in. A
  dropped membership makes a page short, never wrong.
- **Every implementation** answers memberships only inside the tenant, in
  strictly increasing space number, and never more than the limit. It
  answers a role and the memberships from the same record, so a space
  listed with a role gives the same role when the person opens it.

**The cost is accepted.** A single statement that joins the memberships
with the spaces would read one page in one step, but it would make every
product keep its memberships in the library's database. Two steps cost one
more round trip per page, and each membership must carry its space's
number. Lorebay keeps it in a `space_number` column on its membership rows,
unique together with the person's ID and set when the row is inserted; both
creating a space and adding a member already know the number. Fetching
roles for
batches of the library's spaces instead was rejected: a person in few of
many spaces would make one page scan them all.

### 6.3 Database

**The transaction of each read and of each write.** The interface has five
methods:

| Method | Does |
| --- | --- |
| Begin read | Opens a transaction for one read |
| End read | Receives the transaction of a read and ends it |
| Begin write | Opens a transaction for one write |
| Commit write | Receives the transaction and the write record, or none when the write changed nothing; may add rows of its own, and commits |
| Abandon write | Receives the transaction of a failed write and rolls it back |

- **The product opens, commits and rolls back.** The library writes inside
  the transaction it is handed and never commits or rolls back that
  transaction.
- **On SQLite the product enables foreign key checks** on every
  connection it hands to the library. Task deletion relies on the cascade
  to its checkpoints and on clearing the source task from requests.
- **The operation supplies the write label, its caller and its space.** The
  write entry passes the write record to the commit hook; the
  cleanup operations' write records have no caller. A repeated
  report of a completed upload changes nothing and passes no write record,
  so a product never records it as a second change. A product can use the
  write record to add its own rows, such as an audit record, for writes
  from either entry point.
- **A write transaction serializes with every write it could conflict
  with.** On SQLite it takes the write lock before its first statement, the
  immediate mode of the
  [SeaORM rules](../../../playbook/topics/seaorm.md#transactions). On
  Postgres the default isolation suffices, because the library locks the
  rows it reads and then writes.
- **A read sees one state.** A read of several statements, such as a task
  with its checkpoints and files, or a role check and the content it guards,
  runs in one read transaction, as the
  [SeaORM rules](../../../playbook/topics/seaorm.md#transactions) require.
  On SQLite it is a deferred transaction; on Postgres it is a repeatable-read
  transaction, so every statement sees the snapshot of the first. A write
  never commits between two statements of one read.

### 6.4 File storage

**Issues upload and download URLs, reports a file's size, deletes, and
lists.** The library generates each location as a UUIDv7 in the canonical
text form of the [Data model](data-model.md#3-conventions). A backend can
use it as a single path segment or object key.

| Method | Does |
| --- | --- |
| Upload URL | Issues a URL, its method and the headers the upload must carry, expiring when the library says |
| Download URL | Issues a URL that serves the file with the content type and disposition the library chose, expiring when the library says |
| Size | Reports a file's size, or that no file is there |
| Delete | Deletes a file; a missing file is not an error |
| List | Returns a bounded page of locations and last-modified times, with a durable continuation token or none at the end |

Every implementation:

- accepts one upload per location and refuses a second, so a file is
  written once;
- refuses an upload without the headers the tool descriptions promise;
- expires its URLs;
- lists only the library's files: the orphaned-file round deletes every
  listed file old enough that no record holds; a refused registration
  holds none ([section 9](#9-files)).

- **List cursors survive a dropped call and a new state.** `FileStorage::list`
  takes `FilePage` with a positive limit and an optional backend cursor, and
  returns `StoredFilePage` with at most that many files. A continuation token
  advances past the returned page, even when files from earlier pages have
  been deleted. A completed scan returns no token. Files added behind a
  cursor may wait for the next scan. A page must bound traversal work as
  well as its result size. The local directory resumes Linux directory seek
  cookies, tied to the directory's device and inode. It consumes at most the
  page limit in directory entries and stats only valid locations in that
  page, so a scan is linear. After four seconds of page work it returns the
  processed prefix and its cookie, leaving time for reference checks and a
  checkpoint within the cleanup budget. A single stalled storage request
  can still exhaust that budget. A replaced directory starts a new walk.

At startup the product gives its storage backend the same upload size limit
it supplies to the library. The backend enforces it when receiving uploads,
and the library checks it again when recording completion. The library
passes URL lifetimes and download presentation with each request to the
backend. The backend removes its own leftovers and lists finished files.

**The storage is a trait object.** A generic parameter was rejected: it
would spread through every operation, the state, the MCP layer and the
product's router. A boxed future per storage call costs nothing next to
the network or disk work behind it.

## 7. Writes and transactions

### 7.1 Run one write

The library state has two write entries. `run_write` opens a transaction
through the database interface, runs one operation through
`run_write_in_transaction`, commits with its
record and deletes freed files. The MCP layer and existing product entry
points use it:

```mermaid
sequenceDiagram
    EntryPoint->>Storage: Before step: storage reads
    EntryPoint->>WriteEntry: Run one write
    WriteEntry->>Database: Begin write
    Database-->>WriteEntry: Transaction
    WriteEntry->>Operation: Inside: permission check, then writes
    Operation-->>WriteEntry: Result, write record, files to delete
    alt Write succeeds
        WriteEntry->>Database: Commit write, with the write record
        Database->>Database: Product rows, then commit
        WriteEntry->>Storage: After commit: delete files
    else Write fails
        WriteEntry->>Database: Abandon write
    end
    WriteEntry-->>EntryPoint: Result
    EntryPoint->>Storage: After step: issue URLs
```

- **Every write operation has one shape.** It takes the write the entry
  hands it, names its own caller and space for the write record, and
  returns its result. The entry takes no caller of its own, and `run_write`
  runs exactly one library operation, so a product can compose file
  registration or completion with its own rows.
- **Inside, the permission check comes first.** The first statement of
  every write is the check of [section 8](#8-tenant-and-space-numbers) and
  the role. Creating a space, whose rule is the product's, starts otherwise.
- **After-commit work is handed back.** The inside part returns its result
  together with the files to delete. The entry deletes them only after the
  product's commit succeeds, and drops them after a rollback or a failed
  commit. A deletion that fails is logged and leaves the result unchanged.
  An after-commit deletion that fails or never runs leaves a file no record
  holds, which the orphaned-file round removes.
- **Storage calls run outside the transaction.** An operation that calls
  storage gives the entry point a step before the write, a step after the
  commit, or both: registration returns a value that issues the upload URL
  once the write has committed; completion reads the size in a step before
  the write, decides under the task and file locks, and resolves its
  answer after the commit ([section 9](#9-files)).

  | Operation | Before | Inside | After |
  | --- | --- | --- | --- |
  | Register a file | | Check the task, take the number, insert the registration | Issue the upload URL |
  | Report an upload complete | Check the registration, answer one already refused, and read the stored size | Lock the task and file, recheck the registration, and record completion or the refusal of an oversized file | Delete a refused file |
  | Issue a download URL | Check the space, read the completed record | | Issue the download URL |
  | Delete a task or a file | | Check, then delete the rows | Delete the files |
  | Remove abandoned registrations | | Delete eligible rows, queue their locations and advance the checkpoint | Delete queued files and acknowledge them |
  | Remove orphaned files | List a file page | Check references, queue old unreferenced locations and advance the checkpoint | Delete queued files and acknowledge them |

- **A product hands a transaction to the entry exactly once.**
  `run_write_in_transaction(transaction, write)` runs one or more operations
  in its closure. The first operation may act on existing data. Every later
  operation may act only on a tenant or inside a space that this entry call
  created through a library operation. Creating or renaming a tenant, and an
  unscoped operation such as abandoned-registration cleanup, must be the first
  operation. Creating a space may follow creation of its tenant, so one call
  can create a tenant and its optional first space.
  Unscoped cleanup writes use separate write entries; products do not compose
  them through the handed entry.
- **Resolution enforces the boundary before any lock.** The write keeps the
  IDs of the tenants and spaces its create operations inserted. The plain
  reads that resolve a tenant, space or task check those sets before asking
  the product for a role or locking a row. A later operation outside it
  returns an internal error; a not-found answer from resolution keeps
  precedence. The set lookup adds no statement. `run_write` still permits
  exactly one operation and adds no statement of its own.
- **The product owns the whole transaction.** The handed entry neither
  opens, commits nor rolls back it. On any operation error the product rolls
  back. A product uses `Write::transaction()` for its own rows. An error
  caught inside the closure still leaves the write incomplete
  and cannot produce a successful outcome. Product locks come before the
  first library operation. Afterwards, product rows it writes must be rows
  it created or rows no library writer locks.
- **One entry call is a caller precondition.** A second call with the same
  transaction starts a new in-memory boundary, so the library cannot enforce
  the rule across calls. If misuse creates a cycle on Postgres, deadlock
  detection aborts one transaction with `40P01`; the product rolls it back.
  No transaction-local database setting or additional statement enforces
  this precondition.
- **A handed SQLite transaction starts in immediate mode.** The product
  opens it with `begin_with_options` and `SqliteTransactionMode::Immediate`,
  taking the writer lock before any read. Inside the closure it calls only
  library operations accepting the `Write`: no `run_write`, `run_read` or other call
  that opens its own transaction. Such a call waits for the held connection
  in a one-connection pool. A deferred transaction can instead fail with
  `SQLITE_BUSY` or `SQLITE_BUSY_SNAPSHOT` when it upgrades its read snapshot.
- **The outcome separates database work from file deletion.** `WriteOutcome`
  holds the closure's value, an ordered `OperationWriteRecord` for each
  operation that records a change, and `PendingFileDeletions`. Each record
  owns its caller and space; `as_record` borrows it in the existing commit
  record format. A repeated completed-upload report contributes no record.
  The product handles all records with its own rows at commit, and only
  after a successful commit calls `delete_committed_files`. A rollback, a
  failed commit or dropping the pending deletions removes no content. A
  missed deletion or storage failure leaves content for orphan cleanup.
  Upload URLs and completion outcomes are likewise resolved only after
  commit ([section 9](#9-files)).
- **A product may compose its own rows with one operation** through
  `run_write`, as it does when it creates a space with its owner's
  membership ([section 8](#8-tenant-and-space-numbers)).
- **A product's writes that write no library table** run in transactions
  it opens itself. Lorebay's sign-in, agent sign-in and membership
  writes keep theirs. Routing them through the entry was rejected: the entry
  exists so that what a product adds holds for every library write, tool
  calls included, and a product's own write is already in its hands.
- **A product's own write in a space resolves the space through the
  library.** Inside its own transaction it calls the library's read that
  resolves a space key for the caller ([section 5](#5-public-api)), which
  checks the tenant and answers not found as every library operation does,
  then checks the caller's role itself and uses the returned space ID for
  its own rows, such as a new membership.

### 7.2 Interfaces inside an operation

An interface called during an operation gets the operation's transaction or
is called outside it, never another connection:

| Interface | Called | Gets |
| --- | --- | --- |
| Caller | Before the operation | The request's headers |
| Space roles | In the permission check, and when listing spaces | The operation handle: the write's or the read's transaction |
| Database | To begin and end a read, and to begin, commit or abandon a write | |
| File storage | Before or after the transaction | |

- **An implementation uses the connection it is handed.** In a product
  whose database has one connection, as Lorebay's has, an implementation
  that took another while a transaction is open would wait until it timed
  out.
- **Names are looked up in batches:** one call for the people of a page,
  never one per row.

### 7.3 Crashes

A write's rows and a product's rows commit together or not at all. Between
the commit and the after-commit work:

- a crash after registering a file leaves a registration nobody can
  complete, which the abandoned-registration operation removes;
- a crash after deleting a task or a file leaves its content, which the
  orphaned-file operation removes;
- a crash during cleanup leaves its committed pending deletions for the
  [next call](#74-cleanup-operations);
- a crash after an oversize refusal and before its deletion leaves the
  file with its refused registration, which no longer holds it; the
  orphaned-file operation removes the file, and every later report answers that
  the registration was refused.

Both operations are safe to run again.

### 7.4 Cleanup operations

- **The product owns the schedule.** It calls
  `remove_abandoned_agent_files(&LibraryState)` and
  `remove_orphaned_files(&LibraryState)`, each returning `CleanupResult`.
  It calls again immediately while `work_left` is true, then waits for its
  next interval. Lorebay uses `file_cleanup_interval_seconds` for both jobs.
  Cleanup operations use the database interface themselves; a product does
  not wrap them in `run_write`.
- **Each call has a 20-second budget, including contention and storage.**
  It examines at most 100 candidates or listed files, or processes a pending
  deletion batch of that size. The limits are production constants. When
  the deadline cancels an await, the result conservatively reports work
  left. An exact full candidate batch can also need an empty final call.
  Interface implementations must yield during asynchronous work so the
  deadline can be polled.
- **Progress belongs to the database.** `space_cleanup` keeps each scan's
  fixed cutoff and cursor; `space_cleanup_file` keeps committed pending
  deletions. A new `LibraryState` using the same database and storage resumes
  that work. A finished scan clears its cutoff and cursor so the next
  interval starts a new scan. Abandoned rows are visited by increasing ID;
  orphan scans use the storage backend's continuation token.
- **Each database transition is atomic.** Selecting and deleting abandoned
  registrations, queuing their locations and advancing the checkpoint share
  one write transaction. An orphan page checks references, queues only old
  unreferenced locations and advances its checkpoint in one transaction.
  Cancellation before commit drops the transaction and rolls it back.
- **Storage stays outside write transactions.** Each successful deletion is
  acknowledged in its own write before another storage await, so the next
  call resumes after the acknowledged prefix. A cancellation between a
  storage delete and its acknowledgement can repeat that one location;
  missing files succeed and locations are never reused. `removed` counts
  successful storage calls, including a retry of an already absent file.
- **A refused deletion cannot block later work.** Its location and cause
  are logged, and its pending row is acknowledged without incrementing
  `removed`. A regular file listed by storage is retried by a later orphan
  scan once old enough; a refusal during an orphan scan is retried in the
  next scan. Unlisted obstructions, such as directories at file locations,
  require operator intervention and are reported in the warning log. Database
  failures still abort the call and retain unacknowledged work.
- **Write records describe content changes.** Initialization, reads and
  checkpoint/queue bookkeeping pass no write record. Removing registrations
  and acknowledging a successful storage deletion record the matching
  cleanup operation with no caller. Each internal write is the first and
  only operation in its transaction and uses the same `Write` record path.
- **Calls of the same kind in one state serialize.** Each kind has its own
  asynchronous mutex, including its storage calls. An orphan scan does not
  hold back abandoned cleanup. Waiting consumes the same 20-second budget.
  These mutexes coordinate the product's shared state, not several processes.

## 8. Tenant and space numbers

- **The library holds tenants.** A tenant row keeps the product-supplied ID,
  name, current slug, creator's person ID, creation time and next space number.
  A space refers to it by foreign key. Tenant operations and slug resolution
  follow [Tenants](../contracts/tenants.md); products authorize them.
  Lorebay creates its fixed tenant at startup from its `tenant_slug` setting,
  recording the first user in username order as creator. It refuses an empty
  users file. A changed setting renames that same tenant.
- **The caller carries its tenant**, from the caller interface or the
  product's entry point. Every space-number query filters on both the tenant
  and number. Operations reached through a task check its space's tenant
  before asking for the role. Membership listing passes the same tenant to
  the product and returns only its spaces.
- **Each tenant allocates its own space numbers from 1.** One atomic update
  increments the tenant row's counter and returns the number before the
  increment. `(tenant_id, number)` is unique.
  A rollback rolls back the counter too. Keys such as `SPACE-1` resolve only
  inside the caller's tenant.
- **Creating a space is a step a product composes.** The product authorizes
  creation, supplies the creator's role for the result and adds the membership
  in the same transaction. The library takes the tenant from the caller and
  allocates the number. Lorebay uses the owner role for result and membership.

## 9. Files

- **The size limit is checked after the upload.** When an upload is
  reported complete, the library reads the file's size before the write
  transaction. Inside the transaction it locks the task and file and
  checks that the registration is neither completed nor refused. A backend
  can also enforce the limit at upload. The completion check covers
  backends that defer it and a limit lowered after the upload.
- **An oversize refusal is a committed write, and final.** If the observed
  size exceeds the limit, the library marks the registration refused and
  commits, then deletes the file, and answers `agent_file.too_large` whether
  or not the deletion succeeds. Every later report of that registration
  answers `agent_file.refused`, so no file at its location can ever complete,
  and the client registers a new file at a new location. Rolling the
  refusal back instead would leave the registration open, and a deletion
  delayed past a new upload to the same location could remove a file a
  later report had completed.
- **A refused registration keeps its row but not its content.** The
  orphaned-file round treats its content as having no record, so content whose
  deletion failed is still removed. The abandoned-registration round leaves
  the row, so a late report keeps answering `agent_file.refused`; the row
  goes when its task is deleted.
- **A download URL may outlive its content.** A URL issued before its
  content was deleted may work until it expires or the file is gone.
  Lorebay serves its own file URLs and checks the record on every download,
  through the library's read.

## 10. MCP layer

- **The MCP layer is the library's entry point for agents.** Each tool maps
  to one library operation and adds no logic of its own, beyond converting
  arguments and results.
- **The MCP layer serves the [request card](../contracts/mcp-tools.md#7-request-card).**
  Its HTML, styles and script are embedded in the MCP crate. The card asks
  the host to read current request state through the existing tool. The
  operation reads the card's space context where it reads or writes the
  request. A product passes its card identity to `router_with_display_name`.
  The `router` entry point uses the MCP server name from the settings.
- **The library serves the `401` and the protected resource metadata.** A
  call whose caller interface answers unauthorized gets a `401` whose
  challenge names the protected resource metadata, and the library serves
  that document, built from the settings, at the path the MCP authorization
  spec derives from the MCP path. A harness discovers where to authorize
  from these two alone, so leaving them to each product would let one get
  them wrong; serving them needs only settings. The authorization server,
  its metadata and its endpoints are the product's.
- **The product mounts one router** at the root of its origin, holding the
  MCP path and the metadata path.

## 11. Settings

The product supplies the library's settings when it builds the library
state:

| Setting | Used for |
| --- | --- |
| The MCP entry's public address and path | Allowed origins, the challenge and the metadata |
| The MCP server's name and version | The server information agents see |
| Where to authorize | The authorization server the metadata names |
| The file size limit | Startup policy for receiving uploads and the check at completion |
| The upload and download URL lifetimes | The URLs storage issues |
| The types a browser may open inline | Download URLs |
| The age after which an incomplete registration is abandoned | The abandoned-registration round |
| The age after which a file without a record is orphaned | The orphaned-file round |

- **The tenant comes with the call**, from the caller; space numbers come
  from that tenant's counter.
- **The library checks its settings** when the state is built: both
  cleanup ages must exceed the upload URL lifetime, or a round could remove
  an upload still in flight.
- **Fixed, not configurable:** the permission matrix, task statuses, key
  formats, tool names and arguments, and that a file is written once.
  Page sizes and input lengths are constants, not settings.

## 12. Data

The library has thirteen tables: `space_tenant`, `space_tenant_slug`,
`space_person`, `space`, `space_task`, `space_task_result`, `space_checkpoint`,
`space_agent_file`, `space_knowledge`,
`space_knowledge_version`, `space_person_request`, `space_cleanup` and
`space_cleanup_file`. No library table refers to a product's table.

- **People belong to tenants.** `space_person` keeps the product's stable
  person ID, username, name, first-addition time and nullable removal time.
  The product's credentials stay outside the library. Space content still
  stores product person IDs without foreign keys: removal changes no task,
  history, file or request attribution.
- **Each person change uses a handed transaction.** The product calls the
  entry once for that person's add, rename or removal and adds its own
  effects before committing. Removal locks the person before any affected
  product row. A failed operation or product effect rolls back both.
  Products check that the person is active when verifying each caller;
  the library issues no credential.
- **The tenant ID** of a space refers to `space_tenant`; retained slugs
  refer to the same tenant through `space_tenant_slug`.
- **Two groups of migrations share one database.** The library's migrator
  records its history in its own table, `space_migration`, and a product's
  migrator keeps SeaORM's default table. The product opens a startup
  transaction under its own lock, calls the library's
  `Migrator::up_in_transaction`, and applies its own migrations afterward.
  The library never commits the supplied transaction. The product commits
  both groups and both histories together or rolls back all of them on any
  failure, before serving, on SQLite and Postgres.
- **A product's table may refer to a library table,** as Lorebay's
  memberships refer to `space`. The foreign key is declared in the
  product's migration.
- **Products may join `space_person` read-only** on `id`, `tenant_id`,
  `username` and `removed_at`; these columns are part of the public contract,
  and changing them is breaking.
- **Each group generates its own entities.** Each migration crate has its own
  entity generation entry. Both generate from Postgres, using an empty
  database supplied in `DATABASE_URL` or starting a disposable Postgres 18.7
  container when it is unset. The library applies only its migrations; a
  product applies both groups and selects only its own tables. SQLite uses
  the same entity files. Columns are TEXT or 64-bit INTEGER; IDs are UUID
  text and timestamps are millisecond integers. Multi-column unique indexes
  have fixed names. CI regenerates and compares the files, rejects any other
  application column type, and checks every library table is `space` or starts
  with `space_`, including the `space_migration` history table. Generating library entities
  alongside Lorebay's would duplicate
  the library's models and require hand-editing generated code to remove the
  duplicates. Generated relations stay within their group. A product joins
  its rows to a space through the space ID the library returns. The
  [SeaORM rules](../../../playbook/topics/seaorm.md#entities) describe the
  generation commands.

### 12.1 Person names

The library reads names from its tenant-scoped person records, in the
operation's transaction. Products feed people through add, rename and remove
operations in handed transactions;
[People](../contracts/people.md) defines those operations and reads.

Names are read in batches for a page of tasks, requests or history. Reads
include removed people so their historical work keeps its attribution.
Person filters resolve a username within the caller's tenant and return no
matches for an unknown username.

## 13. Concurrent writers

Every library write stays correct on SQLite and on Postgres by the locking
rule of the [SeaORM rules](../../../playbook/topics/seaorm.md#transactions):
on SQLite the product's write transaction holds the write lock from its
first statement, so writes run one at a time; on Postgres a write locks
each row it reads and then writes, in the read. Code that runs on both does
both.

- **Library rows are locked in one order:** tenant, person, task, request,
  knowledge entry, space and file. Content writes take product role locks
  before their library locks. Person removal locks the person before the
  product rows its cleanup deletes; product paths that lock their own rows
  first must not lock the person afterwards. Products adding person gates to
  credential or membership paths take those gates before their own row locks.
  Tenant slug claims follow the tenant lock and precede any space work.
  A rename claims the new slug before retiring the old one;
  a refused current slug returns immediately, without taking a second slug
  lock. No operation holds a retired slug while claiming a current one.
  No operation locks an earlier kind after a later one.
- **Only the first operation can contend on existing data.** A handed
  transaction follows [section 7.1](#71-run-one-write): its later operations
  touch only a tenant or data inside a space it created. Other transactions
  cannot see or lock that data, so a later operation cannot close a wait-for
  cycle. Holding the first operation's locks until the product commits can
  delay another writer without reversing this order.
- **A counter is taken in one statement** that adds one to the space's
  counter for content, or the tenant's counter for spaces, and returns the
  value. Concurrent takers queue on that row and none reuses a number.
- **A state and holder check follows the lock.** A write that needs a task in a
  given state or held by its caller, or a request to be `pending`, checks after
  locking that row.
- **A request decision locks its source task first.** It reads the source task
  ID without a lock, locks that task, then locks and rechecks the request.
  Submission also takes the task first; a decision resumes the task only when
  its waiting request ID still matches.

| Write | Locks, in order | Stays correct because |
| --- | --- | --- |
| Create a tenant | New tenant, then slug claim | The slug primary key and conditional claim admit only one current owner |
| Rename a tenant | Tenant, then new slug claim, then old slug | A current slug cannot be taken; a retired mapping can be claimed atomically |
| Add, rename or remove a person | Existing person with `FOR NO KEY UPDATE`, then any product removal rows | Person changes serialize; removal permits foreign-key key-share checks and retains names and the first-addition time |
| Create a space | Tenant counter | Concurrent creations in a tenant get distinct numbers; tenants have independent counters |
| Change a space | Space, by its update | Each change sets only its own fields |
| Create a task, started or planned | Space counter | Concurrent creations take distinct, consecutive numbers |
| Claim a task | Task | State and holder are checked again under the lock; competing planned claims see the winning holder |
| Release a task | Task | The work marker is checked under the lock, so deleted or cleared work cannot permit a release |
| Change a task | Task | Holder, transition, reason, end time and result version are checked or computed from the locked row; a result row takes `result_version + 1` and updates the task in the same transaction |
| Append a checkpoint | Task | Holder and state are checked under the lock; the checkpoint time exceeds both latest checkpoint and last activity |
| Delete a checkpoint | None | Only held or finished tasks can have recorded work, so their party cannot change through release or cross-party claim; a deleted checkpoint time is never reused |
| Delete a task | Task | A registration or checkpoint waiting on the task finds it gone; the files deleted are those of the rows deleted |
| Register a file | Task, then space counter | Holder and state are checked under the lock; registration sets the work marker |
| Report an upload complete | Task, then file | A second report of a completed registration returns the existing result and records no change. The first report to refuse an oversized file commits the refusal; a report that read the size before then finds the refusal under the lock and answers `agent_file.refused`, so one deletion is queued. The task's last activity becomes the later of its current value and the completion. |
| Delete a file | None | One statement deletes the row only if complete and returns its location |
| Remove abandoned registrations | Each candidate file | Candidates are locked and rechecked before deletion; pending locations and the scan checkpoint commit together |
| Remove orphaned files | Its cleanup mutex | A record commits before any URL for its location exists, and locations are never reused, so an old unreferenced file cannot gain a reference; the checkpoint and pending deletions commit together |
| Change, delete or roll back Knowledge directly | Entry; space counter for creation | The replaced version is checked on the locked row before applying anything; the next version comes from that row and the unique name guards creation |
| Submit a request | Task, when it names one; then space counter | The source cannot disappear; an optional wait is stored under that task lock in the same commit |
| Revise a request | Request, then target entry when present | The requesting party and pending status are checked under the request lock; replacement fields, current target version and name, revision number and copied writer attribution update together |
| Approve or reject a request | Source task, when present; then request, then entry for approval; space counter for creation | The seen revision is checked on the locked request; approval compares the locked entry with the snapshot or requires a free create name. Refusals write nothing; only a successful decision resumes its matching waiting task |

The oversize refusal uses the size read before taking the locks, and is
final once it commits. A deletion delayed after that commit can remove only
the refused file, or a file uploaded again to the same location, which no
report can complete. A replacement is a new registration at a new
location, so the delayed deletion never reaches a completed file's
content.

The Knowledge and request writes follow the same rules.

## 14. Rules for library code

- **The library names nothing of one product.** No identifier in the
  library names a database engine, a storage backend or its temporary
  files, a product's source of people or record of memberships, or a kind of
  credential, and no code branches for one product. Three exceptions name
  a database backend. They are the `sqlite` and `postgres` features, the
  code that picks a statement's form by the connection's backend, and the
  disposable databases used by the entity generation tooling
  ([section 4.1](#41-database-backends-and-dependencies)).
- **Lorebay uses the same interfaces as any other product.** It has no
  shortcut into the library's internals.
- **A second product must be able to run the library** on Postgres, with
  object storage, inside its own transactions and with its own identity,
  without a change to the library.

## 15. Tests on Postgres

The library's direct scenarios run on Postgres, with one SQLite exception
for the handed-transaction precondition. What only Postgres can show, such
as two writers racing, and what no Lorebay entry point can reach (a write the product abandons, another
tenant's space) is tested against
Postgres through the public API of `lorebay-lib-core`, with test
implementations of the interfaces the tested operations call.

**Tenant and space creation have named Postgres races.** Two tenant creates
claim one slug: one commits, the other is refused with a free suggestion and
leaves no tenant row. Two spaces created in one tenant both commit with
distinct numbers, and each reads back by its tenant-scoped key.

**Concurrent claims of one planned task** is a named library scenario: two
agents claim the same `planned` task at once; exactly one wins, and the other
gets `task.held` naming the winner. Other task lifecycle scenarios drive the
product through HTTP and MCP.

**Product-owned transactions** have named library scenarios: rolling back
two successful operations leaves neither; rolling back after a failed second
operation leaves neither; each changed operation returns its own record;
freed file content survives until post-commit deletion and survives a
rollback; omitted deletion is recovered by orphan cleanup; and two handed
transactions race in their first operations in one existing space and
finish with distinct numbers. A later operation on an existing space is
refused; a task-scope refusal happens before a task lock while a competing
writer finishes after rollback. These scenarios need a product-held transaction that no product
surface exposes. Repeated completed-upload reports still return no record.

**Cleanup cancellation, overlap and continuation** are named Postgres
scenarios for both operations, including slow and refused deletions and
independent progress while the other kind is blocked.

The tests follow the
[testing rules](../../../playbook/topics/testing.md#black-box) as they stand:

- **One fixed loopback address.** Postgres listens on a loopback address
  and port that the test helper names in code. It is not Postgres's default
  port, so a developer's own Postgres does not answer the tests. No test
  reads an environment variable.
- **Each Postgres test creates its own database** and drops it, so tests
  stand alone and run in parallel.
- **No Postgres fails the tests.** The helper fails with a message that
  says how to start one; no test is skipped.
- **Pull request CI** starts Postgres as a service container of the
  workflow, its image pinned by full version, and the root
  `CONTRIBUTING.md` names the same image for developers.
- **One SQLite scenario checks a product-owned immediate transaction.**
  Two connections use one temporary SQLite file. The handed transaction
  creates a space and a task in it and returns both records in order. A
  `run_write` on the other connection waits at its immediate begin, then
  creates a task in an existing space after the product commits. Both
  commits are read back. Its fixtures and doubles live only in `tests/`.
- **The test build turns on `postgres` and `sqlite`**, through
  dev-dependencies; production consumers still choose their driver.

## 16. References

- [MCP authorization, 2026-07-28](https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization):
  a protected MCP server answers `401` with a challenge that names its
  protected resource metadata.
- [RFC 9728](https://datatracker.ietf.org/doc/html/rfc9728): OAuth 2.0
  Protected Resource Metadata, including the well-known path derived from
  the resource's path.
- [PostgreSQL: explicit locking](https://www.postgresql.org/docs/current/explicit-locking.html):
  row locks taken by `FOR UPDATE`, wait-for cycles and deadlock detection.

- [Rustix directory cookies](https://docs.rs/rustix/1.1.6/rustix/fs/struct.RawDirEntry.html#method.next_entry_cookie):
  the local backend resumes bounded directory pages with the next-entry seek cookie.
