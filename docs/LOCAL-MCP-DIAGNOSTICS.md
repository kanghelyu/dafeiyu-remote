# Local diagnostics MCP candidate

This private candidate adds one opt-in CLI entry point: `dfy mcp serve`. It uses only the process stdin/stdout newline-delimited JSON transport. It does not start at app launch, install a background service, open a listener, or access machine state.

The candidate implements only the tested legacy MCP initialization revision `2025-11-25`. It accepts an object-valued `experimental` client capability as ignored metadata and discards it without inspecting its contents, storing, logging, or echoing it. It rejects a non-object value and the stateless `2026-07-28` lifecycle. This is a narrow tested slice, not a claim of full MCP conformance or cross-platform acceptance. See the [2025-11-25 lifecycle specification](https://modelcontextprotocol.io/specification/2025-11-25/basic/lifecycle).

After the 2025-11-25 `initialize` request and `notifications/initialized`, the server advertises exactly one read-only, no-argument tool: `get_diagnostics`. It returns exactly these code-owned values: `product` (`Dafeiyu`), `version` (compile-time product version), `transport` (`stdio`), and `access` (`diagnostics_only`). Nonempty arguments and unknown methods/tools are rejected.

The server never reads or returns paths, machine identifiers, peer or session data, screenshots, clipboard contents, input events, shell output, network state, storage, credentials, or access configuration.

This is a desktop CLI candidate only. The separate `dfy-mcp-qa` helper remains a synthetic QA companion; it is not this product command. Android's app has no stdio entry point and is not part of this candidate.
