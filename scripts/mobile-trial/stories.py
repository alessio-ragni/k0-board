"""The stories of the trial: one whose turn it is, a question, a plan, a permission, two not begun."""
import json, os, subprocess, sys, time, urllib.request, uuid

trial = sys.argv[1]


def ask(method, path, body=None):
    data = None if method == "GET" else json.dumps(body or {}).encode()
    request = urllib.request.Request("http://127.0.0.1:4330" + path, data, {"content-type": "application/json"}, method=method)
    with urllib.request.urlopen(request, timeout=60) as answer:
        return json.load(answer)


def story(title, repo, about):
    return ask("POST", "/api/backlog/story", {"title": title, "body": "TLDR: " + about, "project_path": f"{trial}/repos/{repo}", "prompt": "hello"})


def started(title, repo, about, mode=None, words=None):
    session = ask("POST", f"/api/backlog/story/{story(title, repo, about)['id']}/start", {"auto_send": True})["story"]["session_id"]
    time.sleep(1)
    send = lambda op: ask("POST", f"/api/session/{session}/send", {"op": op})
    if mode:
        send({"op": "mode", "mode": mode})
    if words:
        send({"op": "say", "text": words})
    return session


ANSWER = """I looked at the three pages. **The header** is the same everywhere, `k0` is in it 🟢.

## What I did

1. The price page says what k0 costs, with a link to [the docs](https://example.com/docs).
2. K2-Native-Board has to come before this one.

| Page | Words |
|---|---|
| Prices | 220 |
| Home | 410 |

```sh
npm run build && npm run preview
```

## What's left for you

3. Say **go** and I publish the preview.
4. Or run `/k0-verify` first.
"""


def past(session):
    """What Claude Code would have left on disk, for the one whose turn it is."""
    line = lambda kind, content, **more: json.dumps({"type": kind, "uuid": str(uuid.uuid4()), "message": {"role": kind, "content": content}, **more})
    rows = [line("user", "Put the three prices on the page, and keep it short. The header stays as it is, the footer too, and "
                 "nothing goes live before I have seen it on the phone, on the tablet and on the big screen.", permissionMode="plan")]
    for n, (tool, to) in enumerate([("Read", {"file_path": "/site/pricing.html"}), ("Grep", {"pattern": "price"}), ("Edit", {"file_path": "/site/pricing.html"})]):
        rows.append(line("assistant", [{"type": "tool_use", "id": f"t{n}", "name": tool, "input": to}]))
        rows.append(line("user", [{"type": "tool_result", "tool_use_id": f"t{n}", "content": "ok"}]))
    rows.append(line("assistant", [{"type": "text", "text": ANSWER}]))
    folder = f"{trial}/home/.claude/projects/-shop"
    os.makedirs(folder, exist_ok=True)
    with open(f"{folder}/{session}.jsonl", "w") as file:
        file.write("\n".join(rows) + "\n")


def says_where_it_stands(waiting):
    """The file Claude Code keeps for each session at work, which the stand-in does not write."""
    folder = f"{trial}/home/.claude/sessions"
    os.makedirs(folder, exist_ok=True)
    for row in subprocess.run(["ps", "-axo", "pid=,lstart=,command="], capture_output=True, text=True).stdout.splitlines():
        for session, why in waiting.items():
            if "fake-claude" in row and session in row:
                pid, now = int(row.split()[0]), int(time.time() * 1000)
                said = {"pid": pid, "sessionId": session, "cwd": f"{trial}/repos/shop", "procStart": " ".join(row.split()[1:6]),
                        "startedAt": now, "updatedAt": now, "status": "waiting", "waitingFor": why}
                with open(f"{folder}/{pid}.json", "w") as file:
                    json.dump(said, file)


past(started("Try The Phone", "shop", "A trial."))
waiting = {
    started("Native Board", "shop", "The board is drawn by the app itself.", words="questions"): "input needed",
    started("Tab Bar Colours", "shop", "The tabs say which session needs you.", words="plan"): "plan",
    started("Refund Flow", "site", "A refund can be made from the order page.", "default", "permission"): "permission",
}
story("Blog Rss", "site", "The blog can be followed from a feed reader.")
story("Split Invoice Lines", "shop", "An invoice shows one line for each thing bought.")
time.sleep(1)
says_where_it_stands(waiting)
time.sleep(3)
