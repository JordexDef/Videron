"""Local ACP adapter for Videron's tests. No model or external service."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import time

SESSION = "fixture-session"
HIDDEN = getattr(subprocess, "CREATE_NO_WINDOW", 0)


def send(stream=sys.stdout.buffer, **fields):
    stream.write(json.dumps({"jsonrpc": "2.0", **fields}).encode() + b"\n")
    stream.flush()


def receive(method=None):
    msg = json.loads(sys.stdin.buffer.readline())
    assert msg["jsonrpc"] == "2.0"
    if method:
        assert msg["method"] == method
    return msg


def update(kind, session=SESSION, **data):
    send(method="session/update",
         params={"sessionId": session, "update": {"sessionUpdate": kind, **data}})


def chunk(text, session=SESSION):
    update("agent_message_chunk", session, content={"type": "text", "text": text})


def exercise_mcp(server, env):
    # Only the screenshots harness provides a disposable profile. Never open
    # a real workspace or invoke commands supplied by the model or the note.
    profile = Path(os.environ["VIDERON_LIBRARY_FIXTURE"])
    assert profile.is_absolute() and profile.name.startswith("vd-library-test-")
    command = Path(server["command"])
    assert command.is_absolute() and command.name.lower().startswith("videron")
    assert server["args"] == ["--agent-mcp-paired"]
    keys = {"VIDERON_AGENT_CLIENT", "VIDERON_AGENT_KEY"}
    assert keys <= set(env) <= keys | {"VIDERON_AGENT_ACCESS"}
    with subprocess.Popen([command, "--agent-mcp-paired"], env={**os.environ, **env},
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          creationflags=HIDDEN) as client:
        def rpc(num, method, params):
            send(client.stdin, id=num, method=method, params=params)
            wire = client.stdout.readline()
            assert b"PRIVATE_SENTINEL" not in wire
            msg = json.loads(wire)
            assert msg["id"] == num
            return msg["result"]

        def tool(num, name, **args):
            reply = rpc(num, "tools/call", {"name": name, "arguments": args})
            assert not reply["isError"]
            return json.loads(reply["content"][0]["text"])

        rpc(1, "initialize", {"protocolVersion": "2025-06-18"})
        idea = tool(2, "read_idea")
        assert "text" in idea and idea["access"] in ("read", "tasks")
        if "VIDERON_AGENT_ACCESS" in env:
            assert env["VIDERON_AGENT_ACCESS"] == idea["access"]
            tools = {t["name"] for t in rpc(3, "tools/list", {})["tools"]}
            expected = {"read_idea", "list_tasks"}
            if idea["access"] == "tasks":
                expected.update(["create_tasks", "update_task"])
            assert tools == expected
        if idea["access"] == "tasks":
            scope = idea["scope"]
            result = tool(4, "create_tasks", scope=scope, tasks=[
                {"key": "route", "title": "Проверить маршрут", "weight": 1,
                 "description": "Сопоставить время в пути и расписание поездов."},
                {"key": "hotel", "title": "Выбрать отель", "weight": 3,
                 "description": "Сравнить варианты рядом с вокзалом."},
            ])
            assert result["total"] == 2
            states = {t["key"]: t["status"] for t in result["tasks"]}
            if states == {"route": "pending", "hotel": "pending"}:
                tool(5, "update_task", scope=scope, key="route", status="working",
                     result="На пересадку остаётся 45 минут.")
                tool(6, "update_task", scope=scope, key="hotel", status="done",
                     result="Выбран отель в пяти минутах от вокзала.")
            elif states == {"route": "done", "hotel": "done"}:
                # The user finished the route in the panel. Start a revision
                # of the other task so locking also tests a running action.
                tool(7, "update_task", scope=scope, key="hotel", status="working")
            else:
                assert states == {"route": "working", "hotel": "done"}
        client.stdin.close()
        assert client.wait(timeout=5) == 0
    return idea["access"]


def hang(role):
    # Hold a cross-platform lease until forcibly stopped. Neither the parent
    # nor its child should outlive the run even if they ignore stdin entirely.
    with open(role + ".lease", "x+b") as lock:
        lock.write(b"*")
        lock.seek(0)
        if os.name == "nt":
            import msvcrt
            msvcrt.locking(lock.fileno(), msvcrt.LK_NBLCK, 1)
        else:
            import fcntl
            fcntl.flock(lock, fcntl.LOCK_EX)
        Path(role + ".ready").touch()
        time.sleep(20)


def adapter(mode):
    if mode == "child":
        return hang("child")
    init = receive("initialize")
    assert init["params"]["protocolVersion"] == 1
    caps = {"loadSession": True}
    if mode == "resume":
        caps["sessionCapabilities"] = {"resume": {}}
    send(id=init["id"], result={"protocolVersion": 1, "agentCapabilities": caps})

    setup = receive()
    params = setup["params"]
    assert Path(params["cwd"]).is_absolute() and os.path.samefile(".", params["cwd"])
    server, = params["mcpServers"]
    assert server["name"] == "videron"
    env = {e["name"]: e["value"] for e in server["env"]}
    key = env["VIDERON_AGENT_KEY"]
    assert key and key not in sys.argv and key not in os.environ.values()
    method = setup["method"]
    if method == "session/new":
        assert "sessionId" not in params
        send(id=setup["id"], result={"sessionId": SESSION})
    else:
        assert method == ("session/resume" if mode == "resume" else "session/load")
        assert params["sessionId"] == SESSION
        send(id=setup["id"], result={})

    if mode == "hang":
        subprocess.Popen([sys.executable, "-I", "-B", __file__, "--mode", "child"],
                         stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                         stderr=subprocess.DEVNULL, creationflags=HIDDEN)
        return hang("adapter")

    prompt = receive("session/prompt")
    assert prompt["params"]["sessionId"] == SESSION
    text = prompt["params"]["prompt"][0]["text"]
    assert text and key not in text and "fixture idea" not in " ".join(sys.argv)
    if mode in ("integrated", "working"):
        access = exercise_mcp(server, env)
        chunk(f"{method} · MCP {access}\n")
        if mode == "working":
            # Keep the map visible until the Stop button is actually pressed.
            assert receive("session/cancel")["params"]["sessionId"] == SESSION
            return
    else:
        assert "fixture idea" in text
        chunk("wrong-session", "other")
        update("agent_thought_chunk", content={"type": "text", "text": "not-visible"})
        chunk(f"{method} · ")
        send(id="fs", method="fs/read_text_file",
             params={"sessionId": SESSION, "path": "unavailable"})
        denied = receive()
        assert denied["id"] == "fs" and denied["error"]["code"] == -32601
    if mode == "redact":
        chunk("test key " + key[:12])
        chunk(key[12:22])
        chunk(key[22:] + ".")
        update("tool_call", toolCallId="redaction", title="Tool " + key)

    if mode in ("permission", "integrated", "redact", "stop"):
        title = "Проверить маршрут поездки"
        if mode == "redact":
            title += " " + key
        send(id="ask", method="session/request_permission", params={
            "sessionId": SESSION, "toolCall": {"toolCallId": "route", "title": title},
            "options": [
                {"optionId": "yes", "kind": "allow_once", "name": "Разрешить один раз"},
                {"optionId": "no", "kind": "reject_once", "name": "Отклонить"},
                {"optionId": "always", "kind": "allow_always", "name": "Всегда разрешать"},
            ],
        })
        reply = receive()
        assert reply["id"] == "ask"
        outcome = reply["result"]["outcome"]
        if mode == "stop":
            assert outcome == {"outcome": "cancelled"}
            assert receive("session/cancel")["params"]["sessionId"] == SESSION
            Path("cancelled").touch()
            return
        if outcome["outcome"] == "selected":
            chunk({"yes": "Разрешено", "no": "Отклонено"}[outcome["optionId"]])
        else:
            assert outcome == {"outcome": "cancelled"}
            chunk("Отменено")

    if mode == "redact":
        send(id=prompt["id"], error={"code": -32000, "message": "provider error " + key})
    else:
        send(id=prompt["id"], result={"stopReason": "end_turn"})


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--mode", choices=["success", "resume", "permission", "integrated", "working",
                                           "stop", "redact", "hang", "child"], required=True)
    adapter(parser.parse_args().mode)
