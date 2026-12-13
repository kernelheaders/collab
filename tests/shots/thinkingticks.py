# thinkingticks.py PORTFILE: a fake Responses service on 127.0.0.1 that
# streams a reasoning summary, one delta each 100 ms for 20 s, then its
# answer. It writes its port to PORTFILE once it listens. No request
# leaves this machine.
import http.server
import json
import os
import sys
import time

USAGE = {"input_tokens": 41200, "input_tokens_details": {"cached_tokens": 38900}, "output_tokens": 812, "output_tokens_details": {"reasoning_tokens": 300}}
SUMMARY = "**Reading the test runner**\n\nThe runner starts each case in a fresh repository. " * 10


def event(e):
    return ("data: " + json.dumps(e) + "\n\n").encode()


class Fake(http.server.BaseHTTPRequestHandler):
    def do_POST(self):
        self.rfile.read(int(self.headers.get("content-length", 0)))
        self.send_response(200)
        self.send_header("content-type", "text/event-stream")
        self.end_headers()
        self.wfile.write(event({"type": "response.output_item.added", "item": {"type": "reasoning", "summary": []}}))
        self.wfile.write(event({"type": "response.reasoning_summary_part.added"}))
        pieces = [SUMMARY[i : i + 4] for i in range(0, len(SUMMARY), 4)][:200]
        for piece in pieces:
            self.wfile.write(event({"type": "response.reasoning_summary_text.delta", "delta": piece}))
            self.wfile.flush()
            time.sleep(0.1)
        summary = "".join(pieces)
        self.wfile.write(event({"type": "response.output_item.done", "item": {"type": "reasoning", "summary": [{"type": "summary_text", "text": summary}]}}))
        text = "The tests pass."
        self.wfile.write(event({"type": "response.output_text.delta", "delta": text}))
        self.wfile.write(event({"type": "response.output_item.done", "item": {"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": text}]}}))
        self.wfile.write(event({"type": "response.completed", "response": {"usage": USAGE}}))

    def log_message(self, *args):
        pass


server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Fake)
with open(sys.argv[1] + ".new", "w") as f:
    f.write(str(server.server_address[1]))
os.rename(sys.argv[1] + ".new", sys.argv[1])
server.serve_forever()
