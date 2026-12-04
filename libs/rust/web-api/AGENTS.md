## Web API conventions

- Web API operations on shared content call the same public Core functions
  as MCP.
- Space creation calls `lorebay_core::create_space_as_owner`; member
  operations call Core's public functions.
