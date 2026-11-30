## Product docs conventions

- Product docs are at the System level. They state what Lorebay offers a
  team on top of the library, and what it leaves out.
- How `lorebayd` is built belongs in [architecture](../architecture/), and
  behavior a caller observes belongs in [contracts](../contracts/). A product
  doc names those topics in a sentence and links to their doc.
- [lorebay.md](lorebay.md) states what every server that builds the library
  in shares; [lorebayd.md](lorebayd.md) states what one `lorebayd`
  deployment carries.
- A feature Lorebay as a whole leaves out, such as a Lorebay-wide
  administrator, is listed under Scope in [lorebay.md](lorebay.md); one only
  `lorebayd` leaves out is listed under Scope in [lorebayd.md](lorebayd.md).
