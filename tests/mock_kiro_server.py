#!/usr/bin/env python3
"""Mock Kiro API server for end-to-end integration tests."""

import json
import sys
from http.server import HTTPServer, BaseHTTPRequestHandler


SCENARIOS = {
    "simple_text": [
        '{"content":"Hello"}',
        '{"content":" "}',
        '{"content":"world"}',
        '{"content":"!"}',
        '{"usage":42,"inputTokens":10,"outputTokens":32,"cacheReadInputTokens":8,"cacheCreationInputTokens":2}',
    ],
    "tool_call": [
        '{"content":"Let me check"}',
        '{"name":"get_weather","input":"","toolUseId":"tool_abc"}',
        '{"input":"{\\"city\\":\\"Paris\\"}"}',
        '{"stop":true}',
        '{"usage":15}',
    ],
    "with_thinking": [
        '{"content":"<thinking>"}',
        '{"content":"Let me reason"}',
        '{"content":"</thinking>"}',
        '{"content":"The answer is 42"}',
        '{"usage":20}',
    ],
    "with_cache": [
        '{"content":"Cached response"}',
        '{"usage":100,"inputTokens":80,"outputTokens":20,"cacheReadInputTokens":60,"cacheCreationInputTokens":0}',
    ],
}


class MockKiroHandler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.0"

    def log_message(self, fmt, *args):
        pass

    def do_GET(self):
        if self.path.startswith("/ListAvailableModels"):
            body = json.dumps({
                "models": [
                    {"modelId": "claude-sonnet-4.5"},
                    {"modelId": "claude-haiku-4.5"},
                    {"modelId": "claude-sonnet-4"},
                    {"modelId": "claude-3.7-sonnet"},
                    {"modelId": "auto"},
                ]
            }).encode()
            self._respond(200, body, "application/json")
            return
        self.send_error(404)

    def do_POST(self):
        if self.path == "/refreshToken":
            self._respond(200, json.dumps({
                "accessToken": "mock-access-token",
                "expiresIn": 3600,
            }).encode(), "application/json")
            return

        if self.path == "/token":
            self._respond(200, json.dumps({
                "access_token": "mock-sso-token",
                "expires_in": 3600,
                "token_type": "Bearer",
            }).encode(), "application/json")
            return

        if self.path == "/generateAssistantResponse":
            self._handle_generate()
            return

        self.send_error(404)

    def _respond(self, status, body, content_type):
        self.send_response(status)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def _handle_generate(self):
        content_length = int(self.headers.get("Content-Length", 0))
        raw_body = self.rfile.read(content_length)
        try:
            payload = json.loads(raw_body)
        except json.JSONDecodeError:
            self.send_error(400)
            return

        scenario = self.headers.get("X-Test-Scenario")
        if not scenario:
            ctx = (
                payload.get("conversationState", {})
                .get("currentMessage", {})
                .get("userInputMessage", {})
                .get("userInputMessageContext", {})
            )
            content = (
                payload.get("conversationState", {})
                .get("currentMessage", {})
                .get("userInputMessage", {})
                .get("content", "")
            )
            if ctx.get("tools"):
                scenario = "tool_call"
            elif "<thinking_mode>" in content or "thinking" in content.lower():
                scenario = "with_thinking"
            else:
                scenario = "simple_text"

        events = SCENARIOS.get(scenario, SCENARIOS["simple_text"])
        body = "".join(events).encode()
        self._respond(200, body, "application/vnd.amazon.eventstream")


def main():
    port = int(sys.argv[1]) if len(sys.argv) > 1 else 9999
    server = HTTPServer(("127.0.0.1", port), MockKiroHandler)
    print(f"Mock Kiro listening on 127.0.0.1:{port}", flush=True)
    server.serve_forever()


if __name__ == "__main__":
    main()
