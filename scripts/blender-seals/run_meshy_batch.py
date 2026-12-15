"""
Smart resumable Meshy CLI async batch orchestrator for all 26 Spellwake portrait seals.
1. Recovers any already-submitted task_ids from ~/.config/meshy/operations/spellwake-seal-v1-<id>.json
   (never double-spends credits!).
2. Submits remaining seals via `meshy image-to-3d create --async` immediately (or queues gracefully if
   Meshy enforces a per-account concurrent task cap).
3. Polls active tasks cleanly every 18s and downloads finished GLBs directly to work/meshy-seal-raw/<id>.glb.
4. Once all 26 raw Meshy GLBs are on disk, automatically runs Blender 5.3 optimize_meshy_all26.py
   to produce all 26 web-ready unmodified Meshy stock GLBs with flat centered PortraitAperture planes!
"""

import os
import sys
import json
import time
import shutil
import subprocess

REPO_ROOT = os.environ.get(
    "SPELLWAKE_REPO_ROOT",
    os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "..")),
)
INPUT_DIR = os.path.join(REPO_ROOT, "work", "meshy-seal-inputs")
RAW_OUT_DIR = os.path.join(REPO_ROOT, "work", "meshy-seal-raw")
OPS_DIR = os.environ.get(
    "MESHY_OPS_DIR",
    os.path.join(os.path.expanduser("~"), ".config", "meshy", "operations"),
)
EXISTING_ADEPT = os.environ.get("MESHY_EXISTING_ADEPT_GLB", "")
MESHY_CMD = os.environ.get("MESHY_CMD") or shutil.which("meshy") or "meshy"
BLENDER_EXE = os.environ.get(
    "BLENDER_EXE",
    r"C:\Program Files\Blender Foundation\Blender 5.3\blender.exe",
)
OPTIMIZE_SCRIPT = os.path.join(REPO_ROOT, "scripts", "blender-seals", "optimize_meshy_all26.py")

os.makedirs(RAW_OUT_DIR, exist_ok=True)

adept_dest = os.path.join(RAW_OUT_DIR, "patreon-adept.glb")
if not os.path.exists(adept_dest) and os.path.exists(EXISTING_ADEPT):
    shutil.copy2(EXISTING_ADEPT, adept_dest)

SEAL_IDS = [
    "ranked-bronze-4", "ranked-bronze-3", "ranked-bronze-2", "ranked-bronze-1",
    "ranked-silver-4", "ranked-silver-3", "ranked-silver-2", "ranked-silver-1",
    "ranked-gold-4", "ranked-gold-3", "ranked-gold-2", "ranked-gold-1",
    "ranked-platinum-4", "ranked-platinum-3", "ranked-platinum-2", "ranked-platinum-1",
    "ranked-diamond-4", "ranked-diamond-3", "ranked-diamond-2", "ranked-diamond-1",
    "ranked-mythic",
    "patreon-initiate", "patreon-adept", "patreon-mage", "patreon-archmage", "patreon-benefactor",
]

ENV = os.environ.copy()
ENV["MESHY_CLI_NO_BROWSER"] = "1"
ENV["MESHY_CLI_NO_UPDATE_NOTIFIER"] = "1"


def run_meshy(args):
    proc = subprocess.run([MESHY_CMD] + args, capture_output=True, text=True, env=ENV)
    out = (proc.stdout or "").strip()
    data = None
    if out:
        try:
            data = json.loads(out)
        except Exception:
            pass
    return proc.returncode, data, out, (proc.stderr or "").strip()


def load_existing_task_id(sid):
    jpath = os.path.join(OPS_DIR, f"spellwake-seal-v1-{sid}.json")
    if os.path.exists(jpath):
        try:
            with open(jpath, "r", encoding="utf-8") as f:
                d = json.load(f)
            if d.get("task_id"):
                return d["task_id"]
            # If a previous attempt was rejected (e.g. 429 NoMorePendingTasks), clear the local
            # rejected journal file so retrying once queue slots free actually hits the API!
            if d.get("state") in ("rejected", "failed") and not d.get("task_id"):
                os.remove(jpath)
        except Exception:
            pass
    return None


def clear_rejected_journal(sid):
    jpath = os.path.join(OPS_DIR, f"spellwake-seal-v1-{sid}.json")
    if os.path.exists(jpath):
        try:
            with open(jpath, "r", encoding="utf-8") as f:
                d = json.load(f)
            if not d.get("task_id"):
                os.remove(jpath)
        except Exception:
            pass


def submit_async(sid):
    clear_rejected_journal(sid)
    in_png = os.path.join(INPUT_DIR, f"{sid}-blank.png")
    rc, data, out, err = run_meshy([
        "image-to-3d", "create",
        "--image-url", in_png,
        "--model-type", "standard",
        "--should-texture", "true",
        "--enable-pbr", "true",
        "--texture-resolution", "2k",
        "--target-formats", "glb",
        "--async",
        "--operation-id", f"spellwake-seal-v1-{sid}",
        "--no-update-check",
        "--format", "json",
    ])
    if isinstance(data, dict) and data.get("ok"):
        res = data.get("result") or {}
        task_obj = res.get("task") or {}
        tid = task_obj.get("task_id") or res.get("task_id") or load_existing_task_id(sid)
        if tid:
            print(f"[submit] {sid:22s} -> {tid}", flush=True)
            return tid, None
    err_msg = (data.get("error", {}).get("message") if isinstance(data, dict) and isinstance(data.get("error"), dict) else None) or err or out
    return None, str(err_msg)[:240]


def main():
    done = set()
    active = {}        # sid -> task_id
    pending_submit = []
    failed = {}

    for sid in SEAL_IDS:
        out_glb = os.path.join(RAW_OUT_DIR, f"{sid}.glb")
        if os.path.exists(out_glb) and os.path.getsize(out_glb) > 100_000:
            done.add(sid)
            continue
        existing_tid = load_existing_task_id(sid)
        if existing_tid:
            active[sid] = existing_tid
            print(f"[resume] {sid:22s} -> {existing_tid}", flush=True)
        else:
            pending_submit.append(sid)

    print(f"[init] done={len(done)} active={len(active)} to_submit={len(pending_submit)}", flush=True)

    # Try submitting all pending seals async; if Meshy enforces a concurrency cap (HTTP 429 / TooManyPending),
    # stop submitting for this cycle and try again as soon as active tasks finish!
    def try_submit_pending():
        nonlocal pending_submit
        still_waiting = []
        hit_cap = False
        for sid in pending_submit:
            if hit_cap:
                still_waiting.append(sid)
                continue
            tid, err = submit_async(sid)
            if tid:
                active[sid] = tid
                time.sleep(0.4)
            else:
                clear_rejected_journal(sid)
                low = (err or "").lower()
                if any(k in low for k in ("limit", "too many", "rate", "concurrent", "429", "queue")):
                    print(f"[cap] Meshy queue/concurrency cap reached at {len(active)} active ({err}); will submit remaining as slots free.", flush=True)
                    hit_cap = True
                    still_waiting.append(sid)
                else:
                    print(f"[submit-err] {sid}: {err}", flush=True)
                    still_waiting.append(sid)
                    hit_cap = True
        pending_submit = still_waiting

    try_submit_pending()

    cycle = 0
    while active or pending_submit:
        cycle += 1
        in_prog = 0
        pend = 0
        min_queue = None
        completed_this_cycle = []

        for sid, tid in list(active.items()):
            rc, data, out, err = run_meshy([
                "image-to-3d", "get", tid,
                "--no-update-check",
                "--format", "json",
            ])
            if not data or not data.get("ok"):
                continue
            task = data.get("result", {}).get("task", {})
            st = task.get("status")
            prog = task.get("progress", 0)
            prec = task.get("preceding_tasks")

            if st == "SUCCEEDED":
                out_glb = os.path.join(RAW_OUT_DIR, f"{sid}.glb")
                d_rc, _, _, d_err = run_meshy([
                    "image-to-3d", "get", tid,
                    "--no-update-check",
                    "--format", "json",
                    "-o", out_glb,
                ])
                if d_rc == 0 and os.path.exists(out_glb) and os.path.getsize(out_glb) > 50_000:
                    mb = os.path.getsize(out_glb) / (1024 * 1024)
                    print(f"[DOWNLOADED] {sid:22s} ({mb:.2f} MB) | total done={len(done)+1}/26", flush=True)
                    done.add(sid)
                    completed_this_cycle.append(sid)
                else:
                    print(f"[dl-retry] {sid}: {d_err[:200]}", flush=True)
            elif st in ("FAILED", "CANCELED", "EXPIRED"):
                print(f"[TASK-FAILED] {sid} ({tid}): {st} {task.get('task_error')}", flush=True)
                failed[sid] = (tid, st, task.get("task_error"))
                completed_this_cycle.append(sid)
            elif st == "IN_PROGRESS":
                in_prog += 1
            else:
                pend += 1
                if prec is not None:
                    min_queue = prec if min_queue is None else min(min_queue, prec)

        for sid in completed_this_cycle:
            active.pop(sid, None)

        if pending_submit and (completed_this_cycle or cycle % 4 == 0):
            try_submit_pending()

        print(
            f"[cycle {cycle:02d}] done={len(done)}/26 | in_progress={in_prog} | pending={pend} (min_ahead={min_queue}) | waiting_submit={len(pending_submit)} | failed={len(failed)}",
            flush=True,
        )

        if active or pending_submit:
            time.sleep(20)

    print(f"[batch-complete] done={len(done)}/26 | failed={len(failed)}", flush=True)
    if failed:
        print("[failed-details]", failed, flush=True)

    # Automatically run Blender 5.3 post-processor on all downloaded seals!
    print("[post-process] Running Blender 5.3 optimize_meshy_all26.py...", flush=True)
    p = subprocess.run([BLENDER_EXE, "--background", "--python", OPTIMIZE_SCRIPT], check=False)
    print(f"[post-process] Finished with rc={p.returncode}", flush=True)
    if failed or p.returncode != 0:
        sys.exit(1)


if __name__ == "__main__":
    main()
