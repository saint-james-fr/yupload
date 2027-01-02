#!/usr/bin/env python3
"""Drives `yupload-headless` through MCP against the fake YouTube: nothing reaches Google.

    python3 scripts/headless-smoke.py src-tauri/target/debug/yupload-headless

Needs Node.js, FFmpeg in PATH and a debug build of the program.
"""
import json
import os
import pathlib
import signal
import subprocess
import sys
import tempfile
import time
import urllib.request

REPO = pathlib.Path(__file__).resolve().parent.parent
BINARY = str(pathlib.Path(sys.argv[1]).resolve())
work = pathlib.Path(tempfile.mkdtemp(prefix="yupload-smoke-"))
data = ["--data-dir", str(work / "data")]


def ffmpeg(*args):
    subprocess.run(["ffmpeg", "-loglevel", "error", *args], check=True)


class Server:
    """The program, spoken to as an MCP client does."""

    def __init__(self, env, *options):
        self.process = subprocess.Popen(
            [BINARY, "mcp", *data, *options], cwd=work, env=env, text=True,
            stdin=subprocess.PIPE, stdout=subprocess.PIPE,
        )
        self.count = 0
        self.request("initialize", {
            "protocolVersion": "2025-06-18", "capabilities": {},
            "clientInfo": {"name": "smoke", "version": "1"},
        })
        self.send({"method": "notifications/initialized"})

    def send(self, message):
        self.process.stdin.write(json.dumps({"jsonrpc": "2.0", **message}) + "\n")
        self.process.stdin.flush()

    def request(self, method, params):
        self.count += 1
        self.send({"id": self.count, "method": method, "params": params})
        while True:
            # A line that is not JSON would break the protocol, and fails here.
            reply = json.loads(self.process.stdout.readline())
            if reply.get("id") == self.count:
                return reply["result"]

    def tool(self, name, **arguments):
        result = self.request("tools/call", {"name": name, "arguments": arguments})
        text = result["content"][0]["text"]
        return {"refused": text} if result.get("isError") else json.loads(text)

    def leave(self):
        self.process.stdin.close()
        assert self.process.wait(120) == 0

    def terminate(self, number):
        """A service manager asks to stop while the client is still there."""
        self.process.send_signal(number)
        assert self.process.wait(120) == 0

    def prepare(self, files):
        batch = self.tool("create_batch", files=files)
        batch_id = batch["batch_id"]
        self.tool("update_batch", batch_id=batch_id, image={"image_path": str(work / "cover.png")})
        return batch_id


for number, title in ((1, "One"), (2, "Two")):
    ffmpeg("-f", "lavfi", "-i", "sine=duration=3", "-metadata", "artist=Ada",
           "-metadata", f"title={title}", str(work / f"{number}.wav"))
ffmpeg("-f", "lavfi", "-i", "color=c=orange:s=800x800", "-frames:v", "1", str(work / "cover.png"))
files = [str(work / "1.wav"), str(work / "2.wav")]

fake = subprocess.Popen(
    ["node", str(REPO / "scripts/fake-youtube.mjs")], stdout=subprocess.PIPE, text=True,
    env={**os.environ, "FAKE_ONLY": "1", "FAKE_DELAY_MS": "200"},
)
try:
    port = fake.stdout.readline().strip().rsplit(":", 1)[1]
    env = {**os.environ, "YUPLOAD_FAKE_YOUTUBE_PORT": port, "YOUTUBE_CLIENT_ID": "fake"}
    env.pop("DISPLAY", None)
    # Its own temporary folder, to see what is left in it.
    (work / "tmp").mkdir()
    env["TMPDIR"] = str(work / "tmp")

    # Sign in: this script is the browser.
    sign_in = subprocess.Popen(
        [BINARY, "connect", "youtube", *data], cwd=work, env=env, text=True, stderr=subprocess.PIPE,
    )
    for line in sign_in.stderr:
        if line.startswith("http"):
            urllib.request.urlopen(line.strip()).read()
        if "Connected" in line:
            break
    assert sign_in.wait(30) == 0

    server = Server(env)
    assert server.tool("get_context")["youtube_connected"]
    batch_id = server.prepare(files)
    assert "--publishing" in server.tool("start_batch", batch_id=batch_id)["refused"]
    server.leave()

    # The client leaves as soon as the batch is queued: it must still be published.
    server = Server(env, "--publishing", "private")
    assert server.tool("start_batch", batch_id=server.prepare(files))["state"] == "queued"
    server.leave()
    history = json.loads((work / "data/yupload.store").read_text())["upload_history"]
    assert [entry["title"] for entry in history] == ["Ada - One", "Ada - Two"], history

    # Asked to stop in the middle of a batch: it is finished first, and leaves no video behind.
    server = Server(env, "--publishing", "private")
    assert server.tool("start_batch", batch_id=server.prepare(files))["state"] == "queued"
    server.terminate(signal.SIGTERM)
    history = json.loads((work / "data/yupload.store").read_text())["upload_history"]
    assert len(history) == 4, history
    left = [p for p in pathlib.Path(env["TMPDIR"]).rglob("*.mp4")]
    assert not left, left

    server = Server(env, "--publishing", "allowed")
    batch_id = server.prepare(files)
    server.tool("start_batch", batch_id=batch_id)
    for _ in range(300):
        batch = server.tool("get_batch", batch_id=batch_id)
        if batch["state"] == "done":
            break
        time.sleep(0.2)
    assert batch["error"] is None and all(track["url"] for track in batch["tracks"]), batch
    assert all(entry["processingStatus"] == "processed" for entry in server.tool("sync_history"))
    server.leave()
    print("headless smoke test passed")
finally:
    fake.kill()
