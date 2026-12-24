# Rust 與 Lean 對應表

Lean 證的是模型。Rust 原始碼到模型的對應靠人工對照、測試與 `scripts/replay.sh`，沒有機械化的等價證明。

|Rust|Lean 定義|前提|定理|測試|未證邊界|
|---|---|---|---|---|---|
|schedule::capacity、contract_below|capacity、contractBelow、midpoint|first≥2|grow_threshold、shrink_hysteresis、no_resize_pingpong、width_dvd|schedule::tests、thresholds_are_exact_for_every_policy|u128 checked 運算與 Nat 的對應|
|address::slot|任意函數 h，slot = h x % width|無|address、covers_lift|address::tests、prefix_consistency|雜湊品質、逐列獨立性|
|Level::doubled|Row.lift|w0>0|shows_lift|逐格比對兩個 oracle|記憶體配置|
|Level::increment、decrement|Row.bump|無|shows_bump|同上|同上|
|Level::folded|Row.fold|level≠0|frozen_projection、shows_fold|同上，含反覆擴縮|同上|
|SublimeCms::insert、remove_known|step、run|LegalOps|reachable、row_ge_true、estimate_ge_true|窮舉、churn、contract|錯誤路徑；Rust 先折回再減一，模型先減一再折回，兩者在合法流中相等只有推導與測試（D26）|
|多列共用 N 與寬度|每列各跑一份 run|無|rows_agree|逐列比對|無|
|inserted 上限|State.inserted|LegalOps|counter_le_epoch_inserts|epoch_budget_is_enforced_and_reset|u64::MAX 拒絕分支只有測試|
|最後一筆刪除、clear|State.empty|total≤1|reset_zero、empty_reads_zero；第 0 層改用減一（D25）見 last_delete_zeroes|thresholds_are_exact_for_every_policy、dropping_the_last_item_forgets_tails、wrong_deletions_leave_nothing_in_an_empty_sketch|配置失敗；誤刪後的歸零只有測試|
|Mode::InsertOnly|runInsertOnly|只新增|insert_only_history_empty、insert_only_live_eq|insert_only_drops_superseded_levels|無|
|bits::get、put、low_mask|get、put、lowMask（BitVec 64 × 字組函數，同樣的 shift 與 mask）|0<len≤64|bit_put、get_put_same、get_put_other、read_written、delimiter_mask|vale::bits::tests 全部位置與長度|Rust 的 usize 索引與陣列邊界|
|bits::insert、remove|insertBits、removeBits|0<len<64|pool_shift_preserves、pool_unshift_preserves|shifts_match_a_bit_list|同上|
|trits::digits、fragments、decode|trits、value、encode、readHigh|high>0|digits_terminate、value_trits、trits_value、max_fragments、decode_encode、unique_delimiter、segment_disjoint、read_high_pool|every_stub_length_and_boundary_value、malformed_chunks_are_rejected|SHORTEST、FOUR 兩張表（只有測試）、畸形輸入的拒絕|
|Layout::rank、select、segment|select、flags、offset|無|rank_before、select_rank|rank_and_select_match_a_scan|以 popcount 與 SWAR 計算 rank、select 的捷徑|
|trits::pack、set_tail|inlineWords、tailWords、store|c(s+1)≤448|read_pack、read_low、fragments_inline、read_inline、read_tail、inline_tail_equiv、inline_words_mode、tail_words_mode、padding_zero、stub_join|random_chunks_in_every_layout；scripts/replay.sh 逐字組比對全部 1452 種布局|無|
|trits::carry、borrow|increment、decrement|stub 全 1 或全 0|trits_increment、trits_decrement、increment_length、pool_replace|local_steps_match_repacking、fuzz codec|就地修改與重新打包的字組相等只有測試與 fuzz，未組成單一定理|
|arena::Arena|Arena、look、insert、remove、Ok|無|arena_unique、arena_remove|behaves_like_a_map_and_reuses_slots|Vec 配置|
|Level::doubled、folded、repacked|Level.build、PRow.lift、fold、retune|無|denote_build、migrate_eq、retune_observational_eq、refines_lift、refines_fold|rebuilding_preserves_counters|Reader、Builder 的批次處理|
|Level::prepare、commit|Level.set、PRow.bump、updateRows|無|denote_set、refines_bump、error_preserves_state|allocation_failures_are_atomic|commit 不失敗靠型別與測試|
|SublimeCms（整體）|pstep、prun|LegalOps，布局、尾模式、retune 任選|packed_step_refines、packed_run_refines、packed_ge_true|replay、soak、fuzz transitions|Rust 原始碼與模型的等價|
|tune::choose|Choice（任意值）|無|結論對任何選擇成立|vale::tune::tests|選中的布局有多好、何時調校，只有測試。D20 與 D23 改了兩者，證明不需更動。一次更新至多重建一次（D23）只有測試|
|SublimeCms::validate|無|無|擴縮不改變投影見 frozen_projection|validate_detects_corruption、soak、fuzz transitions|精確列和（D21）沒有定理，只有推導與測試|

`level_ok` 另需每個前綴的 N < 2^64，由 inserted 上限保證。誤差期望值與信賴度不在證明範圍。

## 可執行對照

`./scripts/replay.sh` 讓 Rust 測試寫出操作紀錄，再由 `lake exe replay` 以同一份已證明的 `step` 與 `store` 重算，兩邊輸出逐 byte 比較。內容為 60 條小紀錄每步全量比對、兩條 6000 步的長紀錄在寬度改變時比對，以及每種布局一個 chunk 的八個字組。雜湊函數在 Lean 端另寫，屬於共同規格，不在定理範圍。

M7、M8 沒有更動 Lean 與對應的 Rust 介面。M7 期間修正了 `Level::step` 在配置失敗時的暫存釋放，邏輯狀態不受影響，`error_preserves_state` 的對應不變。

審查修正（D21、D22）、調校時機的修正（D23）與 seed 修正（D24，只改 bench 與 rustdoc，鍵映射不變）同樣沒有更動 Lean。歸零路徑的修正（D25）新增一條定理 `last_delete_zeroes`：模型仍把最後一筆刪除定義為 `State.empty`，該定理說明在第 0 層減一會得到同一個列狀態。它談的是邏輯計數器，chunk 的編碼與新建相同只有測試。`estimate` 改為逐列計址，取的格與最小值不變，仍對應 `estimate_ge_true`。

誤刪後縮容的修正（D26）沒有更動 Lean。模型的前提是合法流，此時折回後該 key 的格必定大於零，減一與折回的先後不影響結果。`WrongDeletion` 只出現在前提已被違反之後，不在定理範圍。
