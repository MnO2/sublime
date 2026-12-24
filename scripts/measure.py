#!/usr/bin/env python3
"""Runs the measurements of docs/05 and writes results/<run>/.

  python3 scripts/measure.py [--run NAME] [--quick]    everything but Criterion
  python3 scripts/measure.py --run NAME --micro        adds micro.csv
  python3 scripts/measure.py --run NAME --repeat PART  replaces accuracy.csv, budget.csv or skew.csv
  python3 scripts/measure.py --run NAME --report       rewrites report.md

Counts, errors and sizes are deterministic. Times are not. They are CPU time of
the measuring thread, taken in five processes that visit the candidates in
different orders. bench/src/clock.rs judges from the share of CPU time and a
fixed calibration loop, not from the result, whether a run was disturbed, and
repeats it a few times if so. Rows that stayed disturbed have quiet=0.
"""
import argparse, collections, csv, datetime, hashlib, json, math, os, pathlib, platform
import random, shutil, statistics, subprocess, sys, tempfile

ROOT = pathlib.Path(__file__).resolve().parents[1]
BENCH = ROOT / "bench"
BIN = BENCH / "target/release/sublime-bench"
EXAMPLES = BENCH / "target/release/examples"
SHAPES = ["fixed,0", "sqrt,4096", "linear,1024"]
DELETING = {"fifo", "random-delete", "regrow", "oscillate"}
WORKLOADS = ["zipf0.0", "zipf0.8", "zipf1.2", "zipf1.6", "zipf2.4", "zipf3.2", "same", "unique",
             "rotate", "phases", "clustered", "fifo", "random-delete", "regrow", "oscillate"]
MICRO = ["codec", "tail", "sketch", "prehash"]


def text(*command):
    try:
        return subprocess.run(command, capture_output=True, text=True, check=True).stdout.strip()
    except (OSError, subprocess.CalledProcessError) as error:
        return f"unavailable: {error}"


def build(profile_args=()):
    subprocess.run(["cargo", "build", "--locked", "--offline", "--release", "--bins", "--examples", "-q",
                    *profile_args], cwd=BENCH, check=True)


def product_hash():
    return hash_files([*(ROOT / "src").rglob("*.rs"), ROOT / "Cargo.toml"])


def source_hash():
    return hash_files([*(ROOT / "src").rglob("*.rs"), *(BENCH / "src").rglob("*"), *(BENCH / "examples").rglob("*"),
                       ROOT / "Cargo.toml", BENCH / "Cargo.toml", BENCH / "Cargo.lock"])


def hash_files(files):
    digest = hashlib.sha256()
    for path in sorted(p for p in files if p.is_file()):
        digest.update(str(path.relative_to(ROOT)).encode() + b"\0" + path.read_bytes())
    return digest.hexdigest()


def manifest(plan):
    return {
        "started": datetime.datetime.now().astimezone().isoformat(timespec="seconds"),
        "source_sha256": source_hash(),
        "product_sha256": product_hash(),
        "version": "sublime-sketch 0.1.0",
        "rustc": text("rustc", "-Vv").splitlines(),
        "flags": {"profile": "release, opt-level 3, debug 1, no LTO", "RUSTFLAGS": os.environ.get("RUSTFLAGS", "")},
        "os": platform.platform(),
        "cpu": text("sysctl", "-n", "machdep.cpu.brand_string") if sys.platform == "darwin" else platform.processor(),
        "logical_cpus": os.cpu_count(),
        "memory_bytes": text("sysctl", "-n", "hw.memsize") if sys.platform == "darwin" else "",
        "allocator": "system, wrapped by a counting layer",
        "clock": "thread CPU time for ns per operation, wall clock for percentiles and maxima",
        "power": text("pmset", "-g", "batt").splitlines()[:1] if sys.platform == "darwin" else [],
        "low_power_mode": [l.strip() for l in text("pmset", "-g").splitlines() if "lowpowermode" in l],
        "data": "synthetic streams from src/testing/workload.rs; no external data set was available",
        "not_run": ["Kosarak, WebDocs and CAIDA (not on this machine, not downloaded)",
                    "SALSA, Pyramid, Coding and Tailored sketches (no reviewed external results)",
                    "x86_64 with BMI2 (no such machine)"],
        "plan": plan,
        "steps": [],
    }


def processes(plan, part):
    """Step names and arguments for a part whose results do not depend on timing."""
    if part == "accuracy":
        return [(f"accuracy {n}", [part, n, seeds, plan["threads"]]) for n, seeds in plan["matrix"]]
    arguments = plan[part] if isinstance(plan[part], list) else [plan[part]]
    return [(part, [part, *arguments, plan["threads"]])]


def save(out, info):
    (out / "manifest.json").write_text(json.dumps(info, indent=1, ensure_ascii=False) + "\n")


def run(out, name, command, target, header=None):
    """Runs one part, appends its CSV output to `target` and describes the run."""
    before = os.getloadavg()[0]
    result = subprocess.run([str(c) for c in command], capture_output=True, text=True)
    with open(out / target, "a") as f:
        if header and f.tell() == 0:
            f.write(header + "\n")
        f.write(result.stdout)
    print(f"{name}: exit {result.returncode}, load {before:.0f}", flush=True)
    return {"name": name, "exit": result.returncode, "load_before": round(before, 1),
            "load_after": round(os.getloadavg()[0], 1), "error": result.stderr[-2000:]}


def step(out, info, *arguments):
    """Runs one part and records it at once, so that an interrupted run can be read."""
    info["steps"].append(run(out, *arguments))
    save(out, info)


def repeat(out, info, part):
    """Replaces one CSV and its steps. If anything fails, both stay as they were."""
    fresh, steps = out / f"{part}.new.csv", []
    fresh.unlink(missing_ok=True)
    try:
        for name, arguments in processes(info["plan"], part):
            done = run(out, name, [BIN, *arguments], fresh.name, text(BIN, "header").splitlines()[0])
            if done["exit"]:
                raise SystemExit(f"{name} failed, nothing was replaced: {done['error']}")
            done["repeated"] = {"source_sha256": source_hash(),
                                "at": datetime.datetime.now().astimezone().isoformat(timespec="seconds")}
            steps.append(done)
        fresh.replace(out / f"{part}.csv")
    finally:
        fresh.unlink(missing_ok=True)
    info["steps"] = [s for s in info["steps"] if s["name"].split()[0] != part] + steps
    save(out, info)


def memory(out, info, header, n):
    """One process per run, so that the largest resident size is its own."""
    rows, failed = [], []
    for name in WORKLOADS:
        for shape in range(3):
            for mode in ["turnstile"] + ([] if name in DELETING else ["insert-only"]):
                with tempfile.TemporaryFile("w+") as f:
                    child = subprocess.Popen([BIN, "memory", name, str(n), str(shape), mode], stdout=f)
                    _, status, usage = os.wait4(child.pid, 0)
                    child.returncode = os.waitstatus_to_exitcode(status)
                    f.seek(0)
                    line = f.read().strip()
                if status:
                    failed.append(f"{name} {shape} {mode}")
                scale = 1 if sys.platform == "darwin" else 1024
                rows.append(f"{line},{usage.ru_maxrss * scale}")
    (out / "memory.csv").write_text(header + ",process_max_rss\n" + "\n".join(rows) + "\n")
    info["steps"].append({"name": "memory", "exit": int(bool(failed)), "error": "; ".join(failed)})


def micro(out, info):
    """Five processes, each group in a different order every time."""
    rows = ["process,position,benchmark,median_ns,low_ns,high_ns,load"]
    for process in range(5):
        groups = MICRO[:]
        random.Random(process).shuffle(groups)
        for position, group in enumerate(groups):
            home = pathlib.Path(tempfile.mkdtemp())
            result = subprocess.run([EXAMPLES / "micro", "--bench", group + "/"], cwd=home, capture_output=True,
                                    text=True, env=dict(os.environ, CRITERION_HOME=str(home / "c")))
            if result.returncode:
                raise SystemExit(result.stderr)
            for path in sorted((home / "c").rglob("new/estimates.json")):
                median = json.loads(path.read_text())["median"]
                name = json.loads((path.parent / "benchmark.json").read_text())["full_id"]
                interval = median["confidence_interval"]
                rows.append(f"{process},{position},{name},{median['point_estimate']:.3f},"
                            f"{interval['lower_bound']:.3f},{interval['upper_bound']:.3f},{os.getloadavg()[0]:.1f}")
            shutil.rmtree(home)
        (out / "micro.csv").write_text("\n".join(rows) + "\n")
        print(f"micro process {process + 1}/5", flush=True)
    info["steps"].append({"name": "micro", "exit": 0})
    save(out, info)


def load(path):
    if not path.exists():
        return []
    with open(path) as f:
        return list(csv.DictReader(f))


def interval(values):
    """Median over processes with the half width of a 95% t interval, or a plain number."""
    if len(values) < 2:
        return f"{values[0]:.1f}"
    t = {2: 12.706, 3: 4.303, 4: 3.182, 5: 2.776}.get(len(values), 1.96)
    half = t * statistics.stdev(values) / math.sqrt(len(values))
    return f"{statistics.median(values):.1f} ±{half:.1f}"


def table(head, rows):
    lines = ["|" + "|".join(head) + "|", "|" + "|".join(["---"] + ["---:"] * (len(head) - 1)) + "|"]
    return "\n".join(lines + ["|" + "|".join(str(c) for c in row) + "|" for row in rows]) + "\n"


def report(out):
    info = json.loads((out / "manifest.json").read_text())
    accuracy, budget = load(out / "accuracy.csv"), load(out / "budget.csv")
    latency, sizes = load(out / "latency.csv"), load(out / "memory.csv")
    parts = [f"# 量測報告　{out.name}\n",
             f"{info['started']}，{info['cpu']}，{info['os']}，{info['rustc'][0]}。"
             "資料全為合成。準確度與空間可重現；時間為 CPU 時間，仍可能受共用快取影響。\n"]
    group = collections.defaultdict(list)

    rows = [r for r in accuracy if r["experiment"] == "matrix"]
    same = sum(r["status"] == "equals-dense" for r in rows)
    parts.append("## 正確性\n")
    parts.append(f"矩陣共 {len(rows)} 組，低估 {sum(int(r['under']) for r in rows)} 件。"
                 f"其中 {same} 組另以同排程的 dense u64 逐 key 比對，估計全部相同。\n")

    parts.append("## 同一套邏輯計數器所需的空間\n")
    parts.append("每組 100 萬筆，depth 3。retained 為結束時的留存量，含歷史層、尾陣列與暫存。最大 retained 為過程中的最大留存量，"
                 "重建尖峰另含新舊表同時存在的瞬間，由計數配置器量得。單位 KiB。\n")
    parts.append(table(["負載", "成長", "模式", "retained", "其中歷史", "同排程 dense u64", "比例", "最大 retained", "重建尖峰", "尖峰／最大 retained"],
        [[r["workload"], f"{r['growth']} {r['first']}", r["mode"], f"{int(r['retained_bytes'])/1024:.1f}",
          f"{int(r['history_bytes'])/1024:.1f}", f"{int(r['scheduled_u64_bytes'])/1024:.1f}",
          f"{int(r['retained_bytes'])/int(r['scheduled_u64_bytes']):.2f}", f"{int(r['largest_retained'])/1024:.1f}",
          f"{int(r['peak_live_bytes'])/1024:.1f}",
          f"{int(r['peak_live_bytes'])/int(r['largest_retained']):.2f}"] for r in sizes]))

    parts.append("## 相同位元組的準確度\n")
    parts.append("dense u32 的寬度不限二次冪，剛好用完預算。左半的預算是 sublime 過程中的最大 retained，右半是結束時的 retained。"
                 "AAE 與 KiB 為各 seed 的中位數，勝場為 sublime 誤差較低的 seed 數。\n")
    for r in budget:
        if r["experiment"] in ("equal-bytes", "equal-peak"):
            group[r["workload"], f"{r['growth']} {r['first']}", r["seed"]].append(r)
    pairs = collections.defaultdict(list)
    for (workload, growth, _), (ours, end, peak) in group.items():
        assert (end["experiment"], peak["experiment"]) == ("equal-bytes", "equal-peak")
        pairs[workload, growth].append((float(ours["aae"]), *((float(d["aae"]), int(d["retained_bytes"])) for d in (peak, end))))
    rows = []
    for (workload, growth), values in pairs.items():
        ours = statistics.median(v[0] for v in values)
        cells = [workload, growth, f"{ours:.3f}"]
        for side in (1, 2):
            dense = statistics.median(v[side][0] for v in values)
            cells += [f"{statistics.median(v[side][1] for v in values)/1024:.1f}", f"{dense:.3f}",
                      f"{dense/ours:.2f}" if ours else ("1.00" if not dense else "∞"),
                      f"{sum(v[0] < v[side][0] for v in values)}/{len(values)}"]
        rows.append(cells)
    parts.append(table(["負載", "成長", "sublime AAE", "最大 KiB", "dense u32 AAE", "dense／sublime", "勝場",
                        "結束 KiB", "dense u32 AAE", "dense／sublime", "勝場"], rows))

    parts.append("## 相同誤差所需的空間\n")
    parts.append("只試二次冪寬度，列出誤差剛好跨過 sublime 的前後兩點，不內插。只列第一個 seed。單位 KiB。\n")
    around = collections.defaultdict(list)
    first = budget[0]["seed"] if budget else None
    for r in budget:
        if r["experiment"] == "equal-error" and r["seed"] == first:
            around[r["workload"], f"{r['growth']} {r['first']}"].append(r)
    rows = []
    for (workload, growth), dense in around.items():
        ours = next(r for r in budget if r["experiment"] == "equal-bytes" and r["impl"] == "sublime" and r["seed"] == first
                    and (r["workload"], f"{r['growth']} {r['first']}") == (workload, growth))
        cell = lambda r: f"{int(r['retained_bytes'])/1024:.0f}（AAE {float(r['aae']):.3f}）"
        rows.append([workload, growth, f"{int(ours['retained_bytes'])/1024:.1f}（AAE {float(ours['aae']):.3f}）",
                     cell(dense[0]) if len(dense) > 1 else "—", cell(dense[-1])])
    parts.append(table(["負載", "成長", "sublime", "dense u32 較小", "dense u32 較大"], rows))

    skew = load(out / "skew.csv")
    parts.append("## 偏態　論文實驗 2 的替代\n")
    if skew:
        parts.append(f"{int(skew[0]['n']):,} 筆、100,000 個 key 的 Zipf。sublime 為固定寬 16384×3。dense u32 的預算先取過程中的最大 retained，再取結束時的。\n")
        parts.append(table(["Zipf", "sublime AAE", "sublime 最大誤差", "最大 KiB", "dense AAE", "dense 最大誤差",
                            "結束 KiB", "dense AAE", "dense 最大誤差"],
            [[a["workload"][4:], f"{float(a['aae']):.4f}", a["max"],
              *(cell for d in (peak, end) for cell in (f"{int(d['retained_bytes'])/1024:.1f}", f"{float(d['aae']):.4f}", d["max"]))]
             for a, end, peak in zip(skew[::3], skew[1::3], skew[2::3])]))

    layouts = load(out / "layouts.csv")
    parts.append("## 固定與自適應布局　論文實驗 3 的替代\n")
    if layouts:
        parts.append("剛好 2^20 格、depth 1、固定寬。untouched 為自動行為，retuned 在中途手動呼叫一次 retune。時間為單次量測的 CPU 時間。\n")
        parts.append(table(["Zipf", "變體", "s", "c", "尾塊", "bits/格", "更新 ns", "查詢 ns"],
            [[r["workload"][4:], r["variant"], r["stub_bits"], r["counters_per_chunk"], r["tail_chunks"],
              r["bits_per_counter"], r["update_ns"], r["query_ns"]] for r in layouts if r["depth"] == "1"]))

    curve = load(out / "curve.csv")
    parts.append("## 成長與收縮　論文實驗 4、5 的替代\n")
    marks = {4096 * 4**k for k in range(12)} | {max((int(r["n"]) for r in curve), default=0)}
    last = {(r["workload"], r["width0"], r["growth"], r["n"]): r for r in curve if int(r["n"]) in marks}
    picks = [r for r in last.values() if r["growth"] != "fixed"]
    parts.append("取更新數為 4 的冪與結尾的快照，完整資料在 curve.csv。bytes/N 分列當前層與含歷史。\n")
    parts.append(table(["負載", "初始寬、成長", "更新數", "N", "寬", "AAE", "當前層 bytes/N", "含歷史 bytes/N"],
        [[r["workload"], f"{r['width0']}，{r['growth']} {r['first']}", r["n"], r["total"], r["width"], f"{float(r['aae']):.3f}",
          f"{int(r['active_bytes'])/int(r['total']):.3f}", f"{int(r['retained_bytes'])/int(r['total']):.3f}"] for r in picks]))

    long = load(out / "long.csv")
    parts.append("## 長流\n")
    if long:
        parts.append(f"{int(long[0]['n']):,} 筆、1,000,000 個 key、初始 1024×3。\n")
        parts.append(table(["負載", "成長", "最終寬", "AAE", "p99", "retained MiB", "狀態"],
            [[r["workload"], f"{r['growth']} {r['first']}", r["width"], f"{float(r['aae']):.2f}", r["p99"],
              f"{int(r['retained_bytes'])/2**20:.2f}", r["status"]] for r in long]))

    parts.append("## 延遲\n")
    quiet = sum(r["quiet"] == "1" for r in latency)
    parts.append("五個行程，順序各自打亂。ns/op 為執行緒 CPU 時間的行程間中位數，± 為 95% t 區間的半寬。單筆分位數與最大值用一般時鐘，"
                 "受 42 ns 刻度限制，也含作業系統排程；最大值取五個行程的最小值，最接近重建停頓本身。"
                 f"{len(latency)} 次量測中 {quiet} 次未受干擾，其餘重試後仍受干擾，照樣列入。\n")
    timed = collections.defaultdict(list)
    for r in latency:
        timed[r["workload"], f"{r['growth']} {r['first']}", r["impl"]].append(r)
    rows = []
    for (workload, growth, impl), values in sorted(timed.items()):
        column = lambda name: [float(v[name]) for v in values]
        rows.append([workload, growth, impl, interval(column("update_ns")), interval(column("query_frequent_ns")),
                     interval(column("query_distinct_ns")), interval(column("query_absent_ns")),
                     f"{statistics.median(column('p99_ns')):.0f}", f"{statistics.median(column('p999_ns')):.0f}",
                     f"{min(column('max_ns'))/1e6:.3f}"])
    parts.append(table(["負載", "成長", "實作", "更新", "查詢，依頻率", "查詢，逐 key", "查詢，缺席", "p99 ns", "p99.9 ns", "最大 ms"], rows))

    rows = load(out / "micro.csv")
    if rows:
        parts.append("## 微基準\n")
        parts.append("Criterion，暖機 3 秒、量測 5 秒、30 樣本，量 CPU 時間。五個行程的中位數與 95% t 區間半寬。\n")
        names = collections.defaultdict(list)
        for r in rows:
            names[r["benchmark"]].append(float(r["median_ns"]))
        parts.append(table(["項目", "ns"], [[name, interval(values)] for name, values in sorted(names.items())]))

    parts.append("## 未執行\n\n" + "\n".join(f"- {item}" for item in info["not_run"]) + "\n")
    (out / "report.md").write_text("\n".join(parts))
    print(out / "report.md")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--run", default=datetime.datetime.now().strftime("%Y%m%d-%H%M%S"))
    parser.add_argument("--quick", action="store_true", help="a tenth of the items, to test the script")
    parser.add_argument("--micro", action="store_true")
    parser.add_argument("--repeat", choices=["accuracy", "budget", "skew"], help="parts whose results do not depend on timing")
    parser.add_argument("--report", action="store_true")
    args = parser.parse_args()
    out = ROOT / "results" / args.run
    if args.report:
        return report(out)
    build()
    if args.micro:
        info = json.loads((out / "manifest.json").read_text())
        if info["source_sha256"] != source_hash():
            raise SystemExit("the sources changed since this run started")
        micro(out, info)
        return report(out)
    if args.repeat:
        info = json.loads((out / "manifest.json").read_text())
        if info["product_sha256"] != product_hash():
            raise SystemExit("the crate changed since this run started")
        repeat(out, info, args.repeat)
        return report(out)
    out.mkdir(parents=True)
    part = 10 if args.quick else 1
    threads = min(6, os.cpu_count() or 1)
    plan = {"matrix": [[100_000 // part, 5], [1_000_000 // part, 5]], "budget": [1_000_000 // part, 20 // part],
            "curve": 1_000_000 // part, "skew": 100_000_000 // part, "long": 100_000_000 // part,
            "latency": [5, 1_000_000 // part], "layouts": 10_000_000 // part, "threads": threads, "memory_limit": 4_000_000_000}
    info = manifest(plan)
    main_header, latency_header, memory_header = text(BIN, "header").splitlines()
    for untimed in ["accuracy", "budget", "skew"]:
        for name, arguments in processes(plan, untimed):
            step(out, info, name, [BIN, *arguments], f"{untimed}.csv", main_header)
    step(out, info, "curve", [BIN, "curve", plan["curve"], threads], "curve.csv", main_header)
    memory(out, info, memory_header, plan["matrix"][1][0])
    # Timed parts run alone.
    for process in range(plan["latency"][0]):
        step(out, info, f"latency {process}", [BIN, "latency", process, plan["latency"][1]], "latency.csv", latency_header)
    step(out, info, "layouts", [EXAMPLES / "layouts", plan["layouts"]], "layouts.csv")
    step(out, info, "long", [BIN, "long", plan["long"], plan["memory_limit"]], "long.csv", main_header)
    report(out)
    failed = [s["name"] for s in info["steps"] if s["exit"]]
    if failed:
        raise SystemExit(f"failed: {failed}")


if __name__ == "__main__":
    main()
