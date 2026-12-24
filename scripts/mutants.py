"""Plants one bug at a time in a private copy and expects the tests to notice.

Each entry is (file, old text, new text). A surviving mutant is a gap in the
tests. One that runs out of time has not been caught by a test, so it is listed
as such and also fails the run: raise LIMIT on a busy machine, or look into it.
Copies live in a temporary directory; the project is never modified.
"""
import concurrent.futures, os, pathlib, shutil, signal, subprocess, sys, tempfile

ROOT = pathlib.Path(__file__).resolve().parents[1]
LIMIT = int(os.environ.get("LIMIT", 240))  # seconds per mutant, build included
MUTANTS = [
    ("src/schedule.rs", "(previous + before) / 2", "(previous + before).div_ceil(2) + 1"),
    ("src/schedule.rs", ".map_or(NEVER, |t| t.min(NEVER))", ".unwrap_or(NEVER)"),
    ("src/sketch.rs", "u128::from(total) > self.grow_above", "u128::from(total) >= self.grow_above"),
    ("src/sketch.rs", "u128::from(total) < self.contract_below", "u128::from(total) <= self.contract_below"),
    ("src/sketch.rs", "        if !self.active.all_positive(slots) {\n            return Err(Error::Underflow);\n        }\n", ""),
    ("src/sketch.rs", "        self.inserted = 0;\n", ""),
    ("src/sketch.rs", "        self.history.pop();\n", ""),
    ("src/vale/bits.rs", "if shift + len > 64 {\n        value |=", "if shift + len > 65 {\n        value |="),
    ("src/vale/bits.rs", "        words[word + 1] += 1;\n", ""),
    ("src/vale/bits.rs", "        words[word + 1] -= 1;\n", ""),
    ("src/vale/layout.rs", "found &= low_mask(62);", "found &= low_mask(64);"),
    ("src/vale/layout.rs", "found &= u64::MAX << (self.pool % 64);", ""),
    ("src/vale/layout.rs", "fragments: (MODE_BIT - pool) / 2", "fragments: (MODE_BIT - pool) / 2 - 1"),
    ("src/vale/trits.rs", "    if value == 0 {\n        return Err(Error::Invariant);\n    }\n    let mut at", "    let mut at"),
    ("src/vale/trits.rs", "if value <= u64::MAX >> layout.stub_bits() {", "if value <= u64::MAX >> (layout.stub_bits() - 1) {"),
    ("src/vale/trits.rs", "end - start >= digits(top) && decode", "end - start > digits(top) && decode"),
    ("src/vale/trits.rs", "layout.used(&chunk.0) + len > layout.fragments()", "layout.used(&chunk.0) + len > layout.fragments() + 1"),
    ("src/vale/trits.rs", "1 if fragment + 1 == end =>", "1 if fragment + 1 == end && fragment == start =>"),
    ("src/vale/layout.rs", "            start = position(word, found) + 1;\n            found &= found - 1;", "            start = position(word, found) + 1;"),
    ("src/vale/bits.rs", "let kept = words[word] & below;", "let kept = 0 * below;"),
    ("src/vale/trits.rs", "high != 0 && high >= POWERS[shortest]", "high != 0 && high > POWERS[shortest]"),
    ("src/vale/trits.rs", "> layout.fragments() {\n        return None;", "> layout.fragments() + 1 {\n        return None;"),
    ("src/vale/arena.rs", "                self.free.push(index);\n", ""),
    ("src/vale/arena.rs", "let missing = slots - self.free.len();", "let missing = 0 * slots;"),
    ("src/vale/mod.rs", "bits::assign(&mut chunk.0, layout.overflow_at(local), high != 0);\n                if let", "if let"),
    ("src/vale/mod.rs", "4 * demand <= 3 * self.layout.fragments()", "demand <= self.layout.fragments()"),
    ("src/vale/mod.rs", "        if spills > 0 {\n            self.arena.reserve(spills)?;\n        }\n", ""),
    ("src/vale/mod.rs", "                    merged -= 1;\n", ""),
    ("src/vale/mod.rs", "if hit == 0 || merged == 0 {", "if merged == 0 {"),
    ("src/vale/mod.rs", "if hit == 0 || merged == 0 {", "if hit == 0 {"),
    ("src/vale/mod.rs", ".ok_or(Error::WrongDeletion)?;", ".ok_or(Error::Underflow)?;"),
    ("src/vale/mod.rs", "        self.values[self.pending..].fill(0);\n", ""),
    ("src/vale/mod.rs", "Step::Down => self.fragments -= planned.fragments as u64,", "Step::Down => {}"),
    ("src/vale/tune.rs", "if chunk != self.chunk {", "if chunk > self.chunk + 1 {"),
    ("src/vale/tune.rs", "self.due = Self::cooldown(level) << self.patience.saturating_sub(1);", "self.due = Self::cooldown(level);"),
    ("src/vale/tune.rs", "Tuner::cooldown(level).div_ceil(level.width() as u64)", "0"),
    ("src/vale/tune.rs", "| Trigger::Manual => 0,", "| Trigger::Manual => 9,"),
    ("src/vale/tune.rs", "tails / 2 >= self.tails", "tails > self.tails"),
    ("src/vale/tune.rs", "let urgent = self.urgent(level);", "let urgent = false;"),
    ("src/vale/tune.rs", ".max(self.age.saturating_add(2))", ""),
    ("src/vale/tune.rs", ".max(self.age.saturating_add(2))", ".max(self.age.saturating_add(1024))"),
    ("src/vale/tune.rs", "Trigger::Expansion | Trigger::TailPressure => {", "Trigger::Expansion | Trigger::Contraction | Trigger::TailPressure => {"),
    ("src/vale/tune.rs", "} else if self.resized.is_some() {", "} else if self.resized.is_some() && !urgent {"),
    ("src/sketch.rs", "note_level(&self.active, Trigger::Contraction)", "note_level(&self.active, Trigger::Expansion)"),
    ("src/vale/tune.rs", "        self.tails = 0;\n", ""),
    ("src/vale/tune.rs", "chain([Layout::DEFAULT])", "take(1)"),
    ("src/sketch.rs", "        self.history = Vec::new();\n", "        self.history.clear();\n"),
    ("src/address.rs", "(row as u64 + 1)", "(row as u64)"),
    ("src/vale/mod.rs", "                scratch.changes.clear();\n                return Err(error);", "                return Err(error);"),
    ("src/validate.rs", "ensure(sum == self.row_sum())", "ensure(sum >= self.row_sum())"),
    ("src/validate.rs", "sum = 2 * (sum + top - seen);", "sum = sum + top - seen;"),
    ("src/validate.rs", "ensure(cells.iter().all(|&cell| cell <= self.inserted))", "Ok(())"),
    ("src/vale/tune.rs", "            (_, Trigger::Manual) => self.patience,\n", ""),
    ("src/sketch.rs", "for row in 0..self.config.depth {", "for row in 0..1 {"),
    ("src/sketch.rs", "self.level == 0 && self.active.layout() == Layout::DEFAULT", "false"),
    ("src/sketch.rs", "self.level == 0 && self.active.layout() == Layout::DEFAULT", "self.level == 0"),
    ("src/sketch.rs", "self.level == 0 && self.active.layout() == Layout::DEFAULT", "self.active.layout() == Layout::DEFAULT"),
    ("src/sketch.rs", "            self.active.forget_tails();\n", ""),
]


def run(job):
    index, mutant = job
    work = BASE / str(index)
    work.mkdir()
    for part in ("src", "tests", "harness"):
        shutil.copytree(ROOT / part, work / part)
    for part in ("Cargo.toml", "Cargo.lock", "CRATE.md"):
        if (ROOT / part).exists():
            shutil.copy(ROOT / part, work / part)
    name, old = "baseline", ""
    if mutant:
        name, old, new = mutant
        target = work / name
        text = target.read_text()
        if text.count(old) != 1:
            return index, "STALE", f"{name}: {old!r} occurs {text.count(old)} times"
        target.write_text(text.replace(old, new))
    env = dict(os.environ, CARGO_TARGET_DIR=str(work / "target"), CARGO_BUILD_JOBS="1",
               CARGO_PROFILE_TEST_OPT_LEVEL="1", CARGO_PROFILE_TEST_DEBUG="0")
    command = ["cargo", "test", "--offline", "--locked", "--lib", "--test", "contract", "--test", "memory", "-q", "--", "--test-threads=1"]
    child = subprocess.Popen(command, cwd=work, env=env, text=True, start_new_session=True,
                             stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    try:
        stdout, stderr = child.communicate(timeout=LIMIT)
    except subprocess.TimeoutExpired:
        # The test itself is a child of cargo and would go on forever.
        os.killpg(child.pid, signal.SIGKILL)
        child.communicate()
        return index, "TIMEOUT", f"{name}: {old!r} took more than {LIMIT} s"
    finally:
        shutil.rmtree(work / "target", ignore_errors=True)
    if child.returncode == 0:
        return index, "SURVIVED", f"{name}: {old!r}"
    built = "error: could not compile" not in stderr
    failed = sorted({l.split()[0] for l in stdout.splitlines() if l.startswith("    ") and "::" in l})
    return index, "caught" if built else "NOBUILD", failed[0] if failed else stderr[-300:]


with tempfile.TemporaryDirectory(prefix="mutants-") as base:
    BASE = pathlib.Path(base)
    workers = int(os.environ.get("JOBS", 0)) or max(1, (os.cpu_count() or 2) * 2 // 3)
    with concurrent.futures.ThreadPoolExecutor(workers) as pool:
        results = list(pool.map(run, enumerate([None] + MUTANTS)))
# Index 0 is the unmodified project. Unless it passes, nothing else counts.
baseline = results.pop(0)
if baseline[1] != "SURVIVED":
    sys.exit(f"tests fail without any mutation: {baseline[2]}")
for index, verdict, note in results:
    print(f"{index:2} {verdict:8} {note}")
bad = [r for r in results if r[1] != "caught"]
late = sum(r[1] == "TIMEOUT" for r in results)
print(f"{len(results) - len(bad)}/{len(results)} mutants caught, {late} timed out")
sys.exit(bool(bad))
