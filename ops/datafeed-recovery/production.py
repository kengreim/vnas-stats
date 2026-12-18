#!/usr/bin/env python3
"""Operator-driven handoff for one standalone Coolify fetcher and processor."""
import argparse
import fcntl
import gzip
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
CHECKPOINT = (HERE / "checkpoint.sql").read_text()
WORKERS = ("fetcher", "processor")
state = {}


def require(condition, reason):
    if not condition:
        raise SystemExit(reason)


def docker(*args):
    return subprocess.check_output(["docker", *args], text=True).strip()


def inspect(container):
    return json.loads(docker("container", "inspect", "--", container))[0]


def policy(info):
    p = info["HostConfig"]["RestartPolicy"]
    retries = p["MaximumRetryCount"]
    return p["Name"] + (f":{retries}" if retries else "")


def save(phase):
    state["phase"] = phase
    tmp = path.with_suffix(".tmp")
    with tmp.open("w") as out:
        json.dump(state, out, indent=2)
        out.flush()
        os.fsync(out.fileno())
    tmp.replace(path)
    print("Saved", phase, "in", path, flush=True)


def sql(statement, *, variables=None, archive=None):
    cmd = ["docker", "exec", "-i", state["db"], "sh", "-ec",
           'export PGPASSWORD="${PGPASSWORD:-${POSTGRES_PASSWORD:-}}"; exec psql "$@"',
           "sh", "-XqAtw", "-v", "ON_ERROR_STOP=1", "-v", "VERBOSITY=terse",
           "-U", state["user"], "-d", state["database"]]
    for k, v in (variables or {}).items():
        cmd += ["-v", f"{k}={v}"]
    # Finish reading and checking gzip before opening a transaction. The private
    # temporary file disappears on close, including on failed imports.
    with tempfile.TemporaryFile(dir=path.parent) as script:
        script.write(b"SET TIME ZONE 'UTC'; SET lock_timeout='10s'; SET statement_timeout='5min';\n")
        if archive:
            script.write(b"BEGIN; CREATE TEMP TABLE incoming (LIKE public.datafeed_queue INCLUDING INDEXES);\n"
                         b"COPY incoming(id,updated_at,payload,created_at) FROM STDIN;\n")
            with archive.open("rb") as raw:
                checksum = hashlib.sha256()
                for chunk in iter(lambda: raw.read(1048576), b""):
                    checksum.update(chunk)
                require(checksum.hexdigest() == variables["digest"], "Archive SHA-256 mismatch")
                raw.seek(0)
                with gzip.GzipFile(fileobj=raw) as feeds:
                    for line in feeds:
                        require(re.match(rb"^[0-9a-f-]{36}\t", line) and line.count(b"\t") == 3
                                and line.endswith(b"\n") and b"\r" not in line and b"\0" not in line,
                                "Invalid COPY record")
                        script.write(line)
            script.write(b"\\.\n")
        script.write(statement.encode())
        script.seek(0)
        return json.loads(subprocess.check_output(cmd, stdin=script))


def workers():
    return {key: inspect(state[key]) for key in WORKERS}


def health():
    response = docker("exec", state["fetcher"], "wget", "-qO-", "http://127.0.0.1:3000/health")
    require(response.endswith("In-memory queue length: 0"), "Fetcher has pending retries")


def queue():
    return sql("""SELECT json_build_object('rows',count(*),'first',min(created_at),
        'age',extract(epoch FROM now()-max(created_at))) FROM public.datafeed_queue;""")


def init(args):
    require(not state, "Existing run. Use status.")
    for key in (*WORKERS, "db"):
        info = inspect(getattr(args, key))
        require(info["State"]["Status"] == "running", f"{key} must be running")
        if key in WORKERS:
            require(Path(info["Path"]).name == "datafeed_" + key, f"Wrong entrypoint for {key}")
            require(not (info["Config"]["Labels"] or {}).get("com.docker.swarm.service.id"),
                    "Swarm is unsupported")
            state[key + "_policy"] = policy(info)
        state[key] = info["Id"]
        print(key, info["Name"], info["Id"][:12], policy(info))
    state.update(database=args.database, user=args.user)
    health()
    # Check permissions before changing any restart policy. Use the same
    # queue lock and staging table permissions the merge will need later.
    sql("""BEGIN;
        CREATE TEMP TABLE incoming (LIKE public.datafeed_queue INCLUDING INDEXES);
        LOCK TABLE public.datafeed_queue IN EXCLUSIVE MODE;
        INSERT INTO public.datafeed_queue SELECT * FROM incoming WHERE false;
        SELECT to_json(true);
        ROLLBACK;""")
    print(queue(), sql(CHECKPOINT))
    save("ready")


def hold():
    # After an interruption in this step, use the same saved policies.
    if state["phase"] == "ready":
        health()
        require(all(i["State"]["Status"] == "running" and policy(i) == state[k + "_policy"]
                    for k, i in workers().items()), "Containers changed since init")
        save("holding")
    docker("update", "--restart=no", state["processor"], state["fetcher"])
    require(all(policy(i) == "no" for i in workers().values()), "Restart policy change failed")
    for key in WORKERS:
        if key == "fetcher":
            if inspect(state[key])["State"]["Running"]:
                health()
        else:
            for _ in range(60):
                if queue()["rows"] == 0:
                    break
                time.sleep(1)
            else:
                sys.exit("Queue did not drain. Keep capture running and investigate.")
        if inspect(state[key])["State"]["Running"]:
            docker("stop", "--timeout", "60", state[key])
        result = inspect(state[key])["State"]
        require(result["Status"] == "exited" and result["ExitCode"] == 0,
                f"{key} did not exit cleanly. Investigate before maintenance.")
    state["processor_stop"] = result["FinishedAt"]
    state["checkpoint"] = sql(CHECKPOINT)
    require(state["checkpoint"]["last_poll"] and state["checkpoint"]["last_version"],
            "No processed history")
    check_hold()
    print(state["checkpoint"])
    save("held")


def check_hold():
    current = workers()
    proc = current["processor"]["State"]
    require(all(policy(i) == "no" for i in current.values()) and proc["Status"] == "exited"
            and proc["FinishedAt"] == state["processor_stop"], "Processor or restart policy changed")
    require(sql(CHECKPOINT) == state["checkpoint"], "Processed history changed. Do not replay.")
    if state["phase"] in ("holding", "held"):
        require(current["fetcher"]["State"]["Status"] == "exited" and queue()["rows"] == 0,
                "Unexpected fetcher or queue activity")


def resume_fetcher():
    check_hold()
    save("collecting")
    if not inspect(state["fetcher"])["State"]["Running"]:
        docker("start", state["fetcher"])
    for _ in range(90):
        q = queue()
        if q["rows"] >= 2 and 0 <= q["age"] <= 45:
            health()
            check_hold()
            state["first_poll"] = q["first"]
            print(q)
            save("overlap")
            return
        time.sleep(1)
    sys.exit("No fresh production enqueues. Leave capture running and retry resume-fetcher.")


def replay(args):
    check_hold()
    health()
    review = args.action == "review"
    if review:
        require(re.fullmatch("[a-f0-9]{64}", args.sha256) and args.gap > 0, "Check digest and gap")
        state.update(digest=args.sha256, gap=args.gap)
    variables = dict(checkpoint=json.dumps(state["checkpoint"]), first_poll=state["first_poll"],
                     gap=state["gap"], digest=state["digest"],
                     expected="review" if review else state["fingerprint"])
    result = sql(f"CREATE TEMP VIEW current_checkpoint AS {CHECKPOINT};\n"
                 + (HERE / "replay.sql").read_text() + ("ROLLBACK;" if review else "COMMIT;"),
                 variables=variables, archive=args.archive)
    state["manifest"] = result.pop("manifest")
    state["fingerprint"] = result.pop("fingerprint")
    print("Rolled back" if review else "Committed", result)
    save("reviewed" if review else "applied")


def check_manifest(processed):
    # Feed just the identifiers and timestamps via stdin, independent of the
    # capture file and of the shell's argv length limit.
    manifest = json.dumps(state["manifest"])
    require("'" not in manifest, "Invalid manifest")
    if processed:
        matches = """SELECT m.queue_id id,m.enqueued_at created_at,p.updated_at
            FROM public.datafeed_messages m JOIN public.datafeed_payloads p ON p.id=m.payload_id"""
    else:
        matches = "SELECT id,created_at,updated_at FROM public.datafeed_queue"
    result = sql(f"""WITH expected AS (
        SELECT * FROM jsonb_to_recordset('{manifest}') AS e(id uuid,created_at timestamptz,updated_at timestamptz)
    ), actual AS ({matches})
    SELECT json_build_object('expected',(SELECT count(*) FROM expected),
        'matches',count(*),'unique',count(DISTINCT id)) FROM expected JOIN actual USING(id,created_at,updated_at);""")
    print(result)
    require(result["expected"] == result["matches"] == result["unique"], "Missing or duplicate entries")


def start_processor():
    if state["phase"] == "applied":
        check_hold()
        health()
        check_manifest(False)
        save("starting")
    if not inspect(state["processor"])["State"]["Running"]:
        check_hold()
        docker("start", state["processor"])
    save("draining")


def verify():
    require(all(i["State"]["Status"] == "running" for i in workers().values()), "Worker down")
    health()
    check_manifest(True)
    require(sql("""SELECT to_json(EXISTS(SELECT FROM public.datafeed_messages
        WHERE enqueued_at=:'first'::timestamptz) AND
        (SELECT max(enqueued_at) > now()-interval '60 seconds' FROM public.datafeed_messages)
        AND NOT EXISTS(SELECT FROM public.datafeed_queue WHERE created_at<now()-interval '45 seconds'));""",
        variables={"first": state["first_poll"]}) is True, "Waiting for the production backlog")
    for key in WORKERS:
        docker("update", "--restart=" + state[key + "_policy"], state[key])
        require(policy(inspect(state[key])) == state[key + "_policy"], "Failed to restore " + key)
        print(key, "restored", state[key + "_policy"])
    save("verified")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="action", required=True)
    setup = commands.add_parser("init")
    for key in (*WORKERS, "db", "user", "database"):
        setup.add_argument("--" + key, required=True)
    for name in ("hold", "check", "resume-fetcher", "start-processor", "verify", "status"):
        commands.add_parser(name)
    review = commands.add_parser("review")
    review.add_argument("--sha256", required=True)
    review.add_argument("--gap", type=int, default=45, help="maximum gap in seconds")
    for sub in (review, commands.add_parser("apply")):
        sub.add_argument("archive", type=Path)
    args = parser.parse_args()
    run = os.environ.get("RUN", "")
    require(re.fullmatch("[a-z0-9][a-z0-9-]{0,39}", run), "Set RUN to a lowercase run name")
    global path
    path = Path.home() / ".local/state/vnas-recovery" / run / "production.json"
    path.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
    with (path.parent / "lock").open("w") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        if path.exists():
            state.update(json.loads(path.read_text()))
        if args.action == "init":
            return init(args)
        require(state, "Initialize the run first")
        if args.action == "status":
            print(state["phase"], path)
            for key, info in workers().items():
                print(key, info["Name"], info["State"]["Status"], policy(info),
                      "original", state[key + "_policy"])
            print("Queue", queue(), "History", sql(CHECKPOINT))
            return
        phases, action = {
            "hold": (["ready", "holding"], hold),
            "check": (["held"], check_hold),
            "resume-fetcher": (["held", "collecting"], resume_fetcher),
            "review": (["overlap", "reviewed"], lambda: replay(args)),
            "apply": (["reviewed", "applied"], lambda: replay(args)),
            "start-processor": (["applied", "starting"], start_processor),
            "verify": (["draining", "verified"], verify)
        }[args.action]
        require(state["phase"] in phases, f"Cannot {args.action} during {state['phase']}")
        action()
        print(args.action, "OK")


if __name__ == "__main__":
    os.umask(0o077)
    try:
        main()
    except (OSError, subprocess.CalledProcessError, ValueError, EOFError) as exc:
        sys.exit(f"Stopped ({type(exc).__name__}). Check status before continuing.")
