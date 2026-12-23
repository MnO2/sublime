# 03　Lean 4.36.0 證明計畫

執行 python3 scripts/audit.py。現有模型只依賴 Std。每一站在 lean/REFINEMENT.md 建表，對應 Rust 函式、Lean 定義、前提、定理、測資、未證邊界。每項里程碑定理在 lean/Sublime.lean 匯入，於 lean/Audit.lean 加 #print axioms 並同步 scripts/audit.py 的 required。審查僅允許 propext、Quot.sound、Classical.choice，禁止跳證與額外公理。

## 現有 10 條

- address、grow_query 證 h mod (2w) 再 mod w 等於 h mod w，故複製後查同一格的值不變。
- min_safe、add_safe、sub_safe 是自然數局部序關係。尚未證明合法刪除不會低估其他 key。
- fold_delta、fold_safe 證兩個 child 加總再減 frozen parent 後可還原 signed delta。fold_safe 明確假設歷史投影支配真值，這個前提仍需從事件序列證出。
- stub_roundtrip、trit_roundtrip、rank_step 是歐幾里得分解與 bitmap 計數步驟。尚未證完整 packed codec。

## 證明主線

|階段|模型與目標|驗收資料|
|---|---|---|
|M1 Schedule|以 Nat 表示寬度、level、T，證 width_dvd、grow_threshold、shrink_hysteresis、no_resize_pingpong，將 row address 視為固定 h，不假設隨機|T−1,T,T+1 與收縮等號|
|M2 History|Event(key,sign,width)，使用 Int 加總和有限 key 序列。先證每次 lift、step、fold 對 02 的 footprint 語意保持一致，再證所有合法歷史單側性|兩模型逐格比對與反覆擴縮|
|M3 Codec|正數 hi 以 hi/3 遞減，證 digits_terminate、decode_encode、unique_delimiter、stub_join、max_fragments。另證 rank_before、select_rank、segment_disjoint|s=1..63、3^j±1、u64::MAX|
|M4 Packed|先 List Bool 再 BitVec 64 × 8。證 get_put_same、get_put_other、pool_shift_preserves、inline_tail_equiv、arena_unique、padding_zero|跨 63/64、末端與 pool 恰滿|
|M5 Tuning|定義 denote(Level) 為 row→slot→Nat，證 migrate_eq、retune_observational_eq、error_preserves_state。無需證成本搜尋全域最佳|強制 layout、尾模式、配置失敗|
|M6 EndToEnd|以 abstract reachable state 包裝，證 packed_step_refines、estimate_ge_true、reset_zero、insert_only_history_empty、counter_le_epoch_inserts|Rust test-only dump 與 Lean replay|

### 最重要的歷史歸納

1. 對非空歷史，把每一格寫成帶符號事件指標的和。事件初始寬是套用時的寬度。收縮時把所有 footprint 取與新寬度的 min，新增時新事件用擴容後寬度。用 power-of-two divisibility 證 covers_lift。
2. 證 frozen_projection。自上次從 P 展開後，舊事件同時覆蓋兩個 child，之後的事件在該對裡至多覆蓋一個。若中間曾更深擴縮，先用內層歸納折回。故 left+right−P 恰為父層投影，先在 Int 證，再證可轉 Nat。不能假設每個 child≥P。
3. 合法 prefix 為每個 key 在每個前綴的真實頻率非負。用 unmatched insert ID 列表建構每次刪除到先前同 key 新增的單射。證 earlier_footprint_dvd_later、delete_support_subset，每一配對在任意格淨貢獻非負。未匹配目標 key 皆落到其目前格，推出每列 target 下界。用非空列集 min 導出估值。N=0 時拋棄舊歷史，下一段重新歸納。
4. 另證每格 ≤ 這段歷史的新增總量。定理依賴每筆對單格最多貢獻一次。給出 u64 與 u128 中間運算的範圍，hash 的 wrapping 只影響位置。

## 誤差與空間聲明

[論文](https://arxiv.org/pdf/2603.14190v3) Theorem 4.1 的單列期望誤差來自分代加總 Σ ΔN_j/w_j。若 W=N^α/ε、0≤α<1，量級 O(ε N^(1−α))，線性寬度則為對數量級。固定查詢的 Markov 放大還要有逐列獨立性等假設。確定性 no-underestimate 和機率精度分開。固定測試 seed、對抗輸入、任意 churn 及工程階梯排程不自動繼承原常數或信心。5.1–5.3 的空間分析也不涵蓋 Rust arena、對齊、u64 tails 或暫存峰值。Count Sketch 的 Theorem 4.2 是單列無偏與變異敘述，不能當 CMS 結論。

M6 新增 lake exe replay，讀 config 與 signed unit operations，輸出 level、N、active 及歷史投影。小 trace 全量比對，長 trace 在幾何邊界比。證明模型與編譯後 Rust 仍有差距，無實際等價性證明時只能宣稱模型已證。
