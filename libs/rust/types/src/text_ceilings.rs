/// Characters the database accepts in a one-line text; raising it needs a migration.
pub const LINE_CEILING: u32 = 1_000;
/// Characters the database accepts in a long text; raising it needs a migration.
pub const TEXT_CEILING: u32 = 500_000;
/// Characters the database accepts in a name or path; raising it needs a migration.
// Unique indexes hold some of these, and Postgres refuses a B-tree entry over 2,704 bytes.
pub const INDEXED_LINE_CEILING: u32 = 500;
/// Bytes the database accepts in a link; raising it needs a migration.
// A unique index holds link addresses, and Postgres refuses a B-tree entry over 2,704 bytes.
pub const LINK_CEILING: u32 = 2_500;
