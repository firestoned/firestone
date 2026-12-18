# Firestone Copilot Instructions

See [CLAUDE.md](../CLAUDE.md) for the architecture and the commands, and [`.claude/rules`](../.claude/rules) for style, testing and dependencies.

## Scope
- Firestone turns resource schemas into OpenAPI, AsyncAPI, clients, web UIs, validation packages and servers. Keep work centered on what is generated and on the `firestone generate` commands.
- The addressbook example is documentation and test material, not the product.
- Do not remove or rename options without a deprecation.
- Nothing specific to a business belongs in templates: keep generators configurable through the schema.

## Related projects
- The Python CLIs that firestone generates import `firestone_lib`. A change to what they import has to be released there first.
