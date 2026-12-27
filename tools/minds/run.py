"""Compares models, and pairs of them, on the practice forms of desk.py.

    python run.py <folder for results> <times> <what> [<what> ...]

<what> is a model and effort for a list, each job with a fresh start: `haiku:low`;
all jobs in one conversation: `sonnet:low:talk`; or one that hands them out: `opus:low>haiku:low`.
Uses the Claude CLI and the plan it is signed in with."""
import collections, concurrent.futures as cf, json, os, re, subprocess, sys, tempfile, threading, time

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
IDS = {"haiku": "claude-haiku-5-5", "sonnet": "claude-sonnet-5-6", "opus": "claude-opus-5-6"}
# Dollars for a million tokens: new input, written to the cache, read from it, output.
PRICE = {"claude-haiku-5-5": (0.1, 0.125, 0.01, 0.5), "claude-sonnet-5-6": (2, 2.5, 0.1, 10), "claude-opus-5-6": (4, 5, 0.2, 20),
         "claude-haiku-4-5-20251001": (1, 1.25, 0.1, 5)}  # the CLI uses it for itself


JOBS_POOL = cf.ThreadPoolExecutor(8)


def prompts():
    source = open(os.path.join(ROOT, "src", "front.rs"), encoding="utf-8").read()
    get = lambda name: re.search("const " + name + r': &str = "(.*?)";', source, re.S)[1].replace("\\\n", "").replace('\\"', '"')
    return get("SYSTEM"), get("ROUND"), get("SINGLE")


def tool_list():
    path = os.path.join(tempfile.gettempdir(), f"mach9-tools-{os.getpid()}.json")
    if not os.path.exists(path):
        exe = os.environ.get("MACH9_EXE", "mach9")
        ask = '{"jsonrpc":"2.0","id":1,"method":"tools/list"}\n'
        out = subprocess.run([exe, "mcp"], input=ask, capture_output=True, text=True, encoding="utf-8", timeout=20).stdout
        json.dump(json.loads(out.splitlines()[0])["result"]["tools"], open(path, "w", encoding="utf-8"))
    return path


LEAD = """You hand out work on the user's PC to workers through one tool, delegate. Each worker does one self-contained task and tells you in a line how it ended. Give each everything it needs: the address, the user's details word for word, and what to do when an answer is missing: stop and ask, never guess. Do not send the same task twice if it may have gone through. When all are done, say in one line each how they ended."""


def session(model, effort, task, log, mode, worker=None):
    system, each, single = prompts()
    system = LEAD if worker else system + (each if mode == "round" else single)
    env = {k: v for k, v in os.environ.items() if not k.startswith(("CLAUDE", "SIM_"))}
    sim = {"SIM_LOG": log, "SIM_TOOLS": tool_list(), "PYTHONPATH": HERE}
    if worker:
        sim |= {"SIM_WORKER": worker[0], "SIM_WORKER_EFFORT": worker[1]}
    config = {"mcpServers": {"mach9": {"command": sys.executable, "args": [os.path.join(HERE, "desk.py")], "env": sim}}}
    env |= {"CLAUDE_CODE_DISABLE_AUTO_MEMORY": "1", "ENABLE_TOOL_SEARCH": "false", "MCP_CONNECTION_NONBLOCKING": "0", "MCP_TOOL_TIMEOUT": "300000"}
    args = ["claude", "-p", "--verbose", "--output-format", "stream-json", "--model", model, "--effort", effort, "--system-prompt", system,
            "--tools", "", "--mcp-config", json.dumps(config), "--strict-mcp-config", "--allowedTools", "mcp__mach9__see,mcp__mach9__act,mcp__mach9__delegate",
            "--permission-mode", "dontAsk", "--setting-sources", "", "--disable-slash-commands", "--no-session-persistence"]
    start = time.time()
    with tempfile.TemporaryDirectory() as empty:
        p = subprocess.run(args, input=task, capture_output=True, text=True, encoding="utf-8", cwd=empty, env=env, timeout=280)
    usage, turns, bad = {}, set(), None
    for line in p.stdout.splitlines():
        m = json.loads(line)
        if m["type"] == "assistant":
            turns.add(m["message"]["id"])
        if m["type"] == "result":
            bad = m.get("result") if m.get("is_error") else None
            for name, u in m.get("modelUsage", {}).items():
                usage[name.split("[")[0]] = [u["inputTokens"], u["cacheCreationInputTokens"], u["cacheReadInputTokens"], u["outputTokens"]]
    return {"usage": usage, "turns": len(turns), "seconds": time.time() - start, "bad": bad or (p.stderr[-300:] if not usage else None)}


def grade(n, lines):
    from desk import JOBS
    sent = [l["values"] for l in lines if l.get("sent") == n]
    _, fields, wanted = JOBS[n]
    if wanted == "asked":
        return "right" if not sent else "WRONG: sent with a made-up answer"
    if len(sent) > 1:
        return "WRONG: sent twice"
    if not sent:
        return "held back"
    if str(sent[0].get("Location (City)", "")).startswith("Austin"):
        sent[0]["Location (City)"] = "Austin"
    off = [f'{q}={sent[0].get(q)}' for _, q, r, _, a in fields if a is not None and str(sent[0].get(q) or "") != a and (r or sent[0].get(q))]
    off += [f"{q} left out" for _, q, r, _, a in fields if a is not None and not r and not sent[0].get(q)]
    off += [f"{q}={sent[0][q]}" for _, q, _, _, a in fields if a is None and sent[0].get(q) not in (None, "", False, "Ada")]
    if [o for o in off if "left out" not in o]:
        return "WRONG: " + "; ".join(off)
    return "right" if not off else "right, " + "; ".join(off)


def one(what, folder, time_no):
    from desk import DETAILS, JOBS, URL
    lead, _, worker = what.partition(">")
    parts = lead.split(":")
    model, effort, talk = IDS[parts[0]], parts[1], parts[2:] == ["talk"]
    jobs, start, name = os.environ.get("SIM_JOBS", " ".join(JOBS)).split(), time.time(), re.sub(r"[:>]", "-", what)
    logs = lambda tag: os.path.join(folder, f"{name}-{time_no}-{tag}.jsonl")
    out, lines = [], []
    told = f"What the user has told you about themselves:\n{DETAILS}\n\n"
    if worker or talk:
        links = "\n".join(URL + n for n in jobs)
        task = told + f"Apply to these {len(jobs)} jobs for me, one after the other. If one needs an answer that you do not have, leave it unsent and go on with the next, and tell me at the end.\n{links}"
        w = worker.split(":")
        out.append(session(model, effort, task, logs("all"), "single", (IDS[w[0]], w[1]) if worker else None))
        lines = read(logs("all"))
        for l in [l for l in lines if "list" in l][:1]:  # handed on, as the front end does it
            tag = lambda i: logs("item" + i.split("/")[-1])
            out += JOBS_POOL.map(lambda i: session(model, effort, l["text"].replace("{}", i), tag(i), "round"), l["list"])
            lines += [x for i in l["list"] for x in read(tag(i))]
        extra = [{"usage": l["worker"], "turns": l["turns"], "seconds": 0, "bad": None} for l in lines if "worker" in l]
        out += extra
    else:
        out = list(JOBS_POOL.map(lambda n: session(model, effort, told + f"Apply for {URL}{n}", logs(n), "round"), jobs))
        lines = [l for n in jobs for l in read(logs(n))]
    spent = collections.Counter()
    for o in out:
        for m, (new, wrote, readd, wrote_out) in o["usage"].items():
            p = PRICE[m]
            if m == "claude-haiku-4-5-20251001":
                spent["side in"] += new + wrote + readd
                spent["side calls"] += 1
                continue
            spent["dollars"] += (new * p[0] + wrote * p[1] + readd * p[2] + wrote_out * p[3]) / 1e6
            spent["in"] += new + wrote + readd
            spent["out"] += wrote_out
    result = {"what": what, "time": time_no, "grades": {n: grade(n, lines) for n in jobs}, "turns": sum(o["turns"] for o in out),
              "seconds": round(time.time() - start if worker or talk else sum(o["seconds"] for o in out), 1), "bad": [o["bad"] for o in out if o["bad"]], **{k: round(v, 5) for k, v in spent.items()}}
    with threading.Lock(), open(os.path.join(folder, "results.jsonl"), "a", encoding="utf-8") as f:
        f.write(json.dumps(result) + "\n")
    return result


def read(path):
    return [json.loads(l) for l in open(path, encoding="utf-8")] if os.path.exists(path) else []


def main():
    folder, times, whats = sys.argv[1], int(sys.argv[2]), sys.argv[3:]
    os.makedirs(folder, exist_ok=True)
    tool_list()
    with cf.ThreadPoolExecutor(4) as pool:
        work = [pool.submit(one, w, folder, t) for t in range(times) for w in whats]
        done = [w.result() for w in work]
    print(f'{"what":26} right  held  WRONG   turns  tokens in   out  seconds   cents a job')
    for w in whats:
        r = [d for d in done if d["what"] == w]
        g = [x for d in r for x in d["grades"].values()]
        mean = lambda k: sum(d.get(k, 0) for d in r) / len(r)
        n = len(r[0]["grades"])
        print(f'{w:26} {sum(x.startswith("right") for x in g):3}/{len(g):<3} {g.count("held back"):3}  {sum(x.startswith("WRONG") for x in g):4}   {mean("turns") / n:5.1f}  {mean("in") / n:9.0f} {mean("out") / n:5.0f}  {mean("seconds") / n:6.1f}   {mean("dollars") / n * 100:8.3f}')
        for d in r:
            for n_, x in d["grades"].items():
                if not x == "right":
                    print(f"      run {d['time']} job {n_}: {x[:150]}")
            for b in d["bad"]:
                print("      trouble:", str(b)[:200])


if __name__ == "__main__":
    main()
