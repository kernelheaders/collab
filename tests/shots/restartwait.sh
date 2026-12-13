# bob asks for a restart while ann's turn runs: the restart waits for it
sleep 5
exec sh "$SHOTS/mcp.sh" bob restart '{"reason":"the lexer fix is in"}'
