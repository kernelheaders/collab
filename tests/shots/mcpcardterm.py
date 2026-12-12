"""mcpcard.py's fake MCP server, for the terminal screen's shot."""
import os, runpy

runpy.run_path(os.path.join(os.path.dirname(os.path.abspath(__file__)), "mcpcard.py"), run_name="__main__")
