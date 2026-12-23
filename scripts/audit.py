from pathlib import Path
import re, subprocess
root = Path(__file__).resolve().parents[1] / "lean"
for path in [root/"Sublime.lean", *(root/"Sublime").rglob("*.lean")]:
    if re.search(r"\b(sorry|admit|axiom|native_decide)\b", path.read_text()):
        raise SystemExit(f"review proof escape in {path}")
subprocess.run(["lake","build"],cwd=root,check=True)
audit = subprocess.check_output(["lake","env","lean","Audit.lean"],cwd=root,text=True)
print(audit,end="")
want = set(re.findall(r"^#print axioms (\S+)$",(root/"Audit.lean").read_text(),re.M))
required = {"Sublime."+n for n in """
address grow_query min_safe add_safe sub_safe fold_delta fold_safe stub_roundtrip trit_roundtrip rank_step
width_dvd grow_threshold shrink_hysteresis no_resize_pingpong
covers_lift descendants_split frozen_projection shows_lift shows_bump shows_fold log_one_sided
reachable row_ge_true estimate_ge_true counter_le_epoch_inserts level_ok reset_zero last_delete_zeroes empty_reads_zero
rows_agree insert_only_history_empty insert_only_live_eq
digits_terminate value_trits trits_value max_fragments unique_delimiter decode_encode select_rank segment_disjoint read_high_pool rank_before stub_join read_pack
bit_put get_put_same get_put_other read_written padding_zero delimiter_mask
read_low fragments_inline read_inline read_tail inline_tail_equiv inline_words_mode tail_words_mode arena_unique arena_remove
denote_build migrate_eq denote_set retune_observational_eq refines_lift refines_bump refines_fold packed_step_refines packed_run_refines packed_ge_true error_preserves_state
pool_shift_preserves pool_unshift_preserves trits_increment trits_decrement increment_length pool_replace
""".split()}
seen=set()
for line in audit.splitlines():
    hit=re.fullmatch(r"'([^']+)' (?:does not depend on any axioms|depends on axioms: \[([^\]]*)\])",line)
    if not hit or (hit[2] and set(hit[2].split(", ")) - {"propext","Quot.sound","Classical.choice"}):
        raise SystemExit(f"unexpected audit output {line}")
    seen.add(hit[1])
if seen != want or not required <= seen:
    raise SystemExit("missing audited declarations")
