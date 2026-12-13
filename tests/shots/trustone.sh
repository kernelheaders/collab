# One MCP server in the repository's .mcp.json (run with PREPARE=1 MEMBERS=bob)
printf '{"mcpServers":{"docs":{"command":"npx","args":["docs-server"]}}}\n' > .mcp.json
