# 07　設計決策與開放問題

每項記錄規格缺口或矛盾、反例、取捨，以及對應的證明與測試。oracle 不因取捨而放寬。

|編號|問題|決定與理由|驗證|
|---|---|---|---|
|D1|02 §2 的 T_j 在哨兵附近是否至少相差 2|否。first=2^64−1 時 T_0=2^64−1、T_1=2^64，只差 1。證明改用嚴格遞增，擴一層仍必定足夠，因 N+1=T_0+1≤T_1。|Lean `rising_min`、`grow_threshold`；Rust `single_step_and_no_ping_pong`|
|D2|02 §2 建議以「每筆刪除配對先前新增」的單射證明單側性|改用較短的論證。同 key 事件的 footprint 寬度隨時間不減，所以某格收到的該 key 事件恰為一段時間前綴，貢獻等於那一刻的真實次數，合法流必非負。結論相同，前提未增加。|Lean `single_key_nonneg`、`log_one_sided`|
|D3|最後一筆合法刪除後，事件統計是否保留|不保留。01 寫明「恢復初始空狀態」，採字面意義：與新建的 sketch 完全相同。需要累計值的呼叫者可在歸零前讀 stats。|`thresholds_are_exact_for_every_policy` 比對歸零後與新建狀態|
|D4|誤刪造成折回投影為負|縮容回 Underflow，狀態不變。這是能偵測到的誤刪之一，不保證偵測全部。validate 對誤刪後的狀態可能回 Invariant。|`illegal_deletions_stay_contained`|
|D5|歸零與 clear 需要配置初始層，可能失敗|先建新層再提交，失敗回 Allocation 且狀態不變。active 已是初始寬與初始布局時就地清零，不配置。|`allocation_failures_are_atomic`|
|D6|02 §3「尾模式維持到重包」未說明同一層內何時回收|借位使某格 extension 變短時才檢查，且需求降到 pool 的四分之三以下才回 inline。四分之一的差距避免在邊界反覆配置。|`oscillation_at_capacity_does_not_move_the_chunk`、`tails_are_created_released_and_reused`；Lean 對任意選擇成立|
|D7|02 §4 的 cσ²/(P−cμ)² 對偏態資料過度悲觀。反例：1024×3 格、1000/(1+U) 分布，前 8 名集中在 c≈80，實得 2496 bytes，窮舉最佳為 2112|保留規格的 8 組，另加至多 6 組「3 個標準差內放得下」的較密布局一起實測。最後仍以實測成本決定。|`finds_layouts_close_to_the_optimum` 與窮舉差距 ≤15%|
|D8|「平均有效編碼需求下降超過 2 bits」如何不掃描就得知|兩個 O(1) 訊號擇一：fragments 總數平均每格減少超過 1 個（2 bits），或刪除後 N 降到上次調校的四分之一以下。|`deletions_trigger_tuning`|
|D9|尾塊長期超過 1% 但沒有更好布局時，固定冷卻會不斷全掃|連續徒勞的自動調校把間隔加倍，上限 32 倍。寬度改變或成功後還原。|`fruitless_attempts_back_off`|
|D10|調校理由要記錄，但 01 的 Stats 欄位已固定|最近一次的理由與結果放在 `Debug` 輸出的 last_tuning，不增加公開型別。|`tuning.rs`|
|D11|estimate 沒有錯誤回傳，內部毀損時怎麼辦|無法解碼的列視為 u64::MAX，不參與最小值，維持單側方向。正常 API 到不了此狀態，validate 會回報。|`check_detects_corruption`|
|D12|Flat 模式（02 §3 選用）|不做。固定 s 的無 bitmap 塊只在值域極窄時省空間，調校已能選 c=96、s=1..3，而多一種模式會擴大每條路徑的驗證範圍。|無|
|D13|02 §3 的「進借位先整塊重包，再以 profile 決定是否局部位移」|採用局部位移。M4 Pro、200 萬次操作：偏態負載的新增由 681 降到 98 ns、刪除由 1171 降到 121 ns，其餘負載持平或略快。重包路徑保留給尾陣列轉換、升降層與調校。|`local_steps_match_repacking` 與 fuzz codec 逐位元等於重新打包；Lean Shift 6 條|
|D14|以倒數乘法取代 slot ÷ c|不採用。實測差距不到 1 ns，不值得多一份證明義務。|剖析紀錄，未留在程式中|
|D15|未測 ISA 的處理|以 Miri 在 s390x（大端序）與 i686（32 位元 usize）跑核心測試。只證明語意，不代表效能，也不代替實機。|`scripts/miri.sh`|
|D16|05 要求 Criterion 放 dev-dependencies，但那會讓根 lock 多出 43 個套件|放在獨立的 `bench/` workspace 的 dev-dependencies。根 crate 的相依樹維持只有自己，MSRV 也不受開發工具影響。fuzz/ 同理。|`scripts/release_check.sh`|
|D17|Cargo 對 bench target 會設 cfg(test)，引用內部模組時會帶入單元測試|微基準做成 example，以 `--bench` 參數執行正式量測。|`bench/examples/micro.rs`|
|D18|05 要求以一般時鐘報告延遲，但量測時這台機器同時在跑別的專案，負載平均 37–80。首輪結果的 95% 區間半寬常大於數值本身，已作廢|ns/op 改用執行緒 CPU 時間，另以 CPU 佔比與固定校準迴圈判斷是否受干擾，受干擾就重試。判斷不看量測結果，仍受干擾的列照樣列入並標記。單筆分位數與最大值仍用一般時鐘。|`bench/src/clock.rs`；latency.csv 的 cpu_share、slowdown、quiet 欄|
|D19|調校貼合當下的數值，不留餘裕。計數器同步長大時，整層會在兩次調校之間溢到尾陣列。反例：phases、Sqrt first=4096、16384×3 格，當前層穩態約 50 KiB，短暫達 445 KiB|第一版不改。縮短冷卻會提高更新成本，預留餘裕會放大穩態空間，兩者都需要另做取捨實驗。估計不受影響。crate 文件註明此行為，使用者可看 stats().tail_chunks 並自行呼叫 retune。這是當時最大的弱點：以過程中最大留存量配對時，unique、phases、zipf0.0 因此失去空間優勢。已由 D20 改善。|docs/08 的空間一節|
|D20|02 §4 規定自動調校至少間隔 max(1024,d·w) 筆，又規定選當下最省的布局。兩者合起來正是 D19 膨脹的成因|改兩處。一、計數增加時，選布局用「每格再加 max(1024,d·w)/w」的數值，即下個冷卻期的平均增量，手動與刪除觸發不預留。二、尾塊超過 3% 且比上次嘗試多一倍時，間隔可縮為 max(1024,d·w/8)，其餘觸發維持原間隔。攤還成本仍為常數，連續徒勞的次數受倍增條件限制。偏離 02 之處只有這個較短的間隔。原型比較過並放棄：只預留（尖峰不降）、所有觸發一律縮短冷卻（Linear 更新最多慢 2.7 倍）、按目前數值比例預留（較複雜，沒有更好）。1/8 與 3% 改成 1/4–1/16、2–6%，尖峰相差不到 5%。代價：clustered 的 Linear 留存量多 11–15%；Linear 遇上均勻或全新的 key 時，更新時間依流長度為舊版的 0.47–1.77 倍，幾何平均 1.04。擴縮與調校擠在同一次更新的缺陷，以及縮容後仍預留空間的不一致，已由 D23 修正。|`synchronized_growth_stays_small`（舊版最壞達一般 u64 表的 1.19 倍，門檻 0.4）、`growing_counters_get_room_for_one_cooldown`、`only_spreading_tails_shorten_the_cooldown`；docs/08「提早調校的影響」|
|D21|02 §5 只要求 validate 檢查每列和至少 N。反例：任一格多 1 都查不出來，實測 Fixed 的 16 格與 Linear 的 128 格全部漏掉|改為要求精確值。02 的「不可要求 row sum=N」講的是擴容後的當前層，那裡仍不成立，但應有的和算得出來。Turnstile：全部折回第 0 層後，每列和恰為 N，因為每筆成功更新只讓投影的一格變動 1，擴縮則不改變投影。InsertOnly 沒有歷史可扣，改由 N 與層數推出：每次擴容恰在 N=T_j 時把列和加倍。誤刪也不影響前者：探測 18 萬列全部成立，但沒有留成斷言。限制：同一列內一格多 1、另一格少 1 仍查不出來，rustdoc 已寫明。|`validate_detects_corruption`、三個突變、soak 與 fuzz transitions 反覆呼叫 validate。擴縮不改變投影有 Lean `frozen_projection`，列和等式本身沒有 Lean 定理|
|D22|D9 的退避是否計入手動 `retune()`|不計。反例：16384×3 格、100 萬筆，多呼叫 6 次徒勞的 `retune()` 後刪去 95%，自動調校不再觸發，留在 56256 bytes，正常應降到 32832。手動徒勞不改變退避程度，但仍重新起算一個間隔，因為剛掃過全表。手動成功照舊歸零。|`requested_attempts_leave_the_back_off_alone`、`requested_attempts_do_not_delay_automatic_ones`|
|D23|D20 留下兩個問題。一、擴縮時若調校已到期，兩次重建會擠進同一次更新，使該次更新慢 2.2–2.3 倍。二、縮容後的調校仍預留成長空間，與「刪除不預留」不一致。只改原因標籤不夠：折回後若留有尾塊，緊急條件會先以 TailPressure 為由預留|一、調校最早在擴縮的下一次更新執行。工作總量不變，只是分成兩次：3×4096 格含擴容的那次更新由 882 降為 351 µs，含縮容的由 470 降為 193 µs。代價是剛擴容、尚未調校的表會多留一次更新，最大留存量因此偶爾變大（432 種設定中 22 種多 2% 以上，最多 27%），含重建的尖峰在 docs/08 的 78 種組合中都不變。原本打算至少晚 1024 筆，放棄。反例：Linear first=1000、1024×3 格，總數在 499 與 1001 之間來回 20 次、共約兩萬筆，每次擴縮都把調校再往後推，結果一次也沒有調校。二、觸發原因 LevelBuilt 分成 Expansion 與 Contraction，後者不預留，並且先於尾塊判斷。這一項的淨效果很小，採用是為了規則一致。掃描 432 種設定（寬 256/1024/4096、depth 1/3/5/8、六種成長、三種 key 分布），流量降到三分之一或十分之一再回升，只比較有無這一項：縮容後的留存量 25 種少 2% 以上（最多 16%）、1 種多 12%；回升期間的最大留存量 21 種少 2% 以上、15 種多 2% 以上，其中 8 種多超過 10%，最壞一種由 71 變成 204 KB，下一次調校後收回。掃描程式是一次性的，沒有留在專案中。|`an_update_rebuilds_at_most_once`、`contraction_leaves_no_room_for_growth`（修正前都失敗）、`frequent_level_changes_do_not_postpone_tuning`（1024 筆的做法失敗）、`growing_counters_get_room_for_one_cooldown`、五個突變|
|D24|05 要求 seed 0..4 與 0..19 的重複實驗，但 02 §1 的映射是 key+seed 再混合，相鄰 seed 只把 key 平移一格。反例：unique、4096×3 格、20 萬筆，seed 7 與 8 對齊後的 99000 個估計有 98961 個相同；clustered 的 seed 0–19 雜湊的是同一組 64 個 key。這 20 次不是獨立實驗|不改映射，它是與 harness、Lean 對照端共同的規格，換掉不會改善單一 sketch。改在 bench：0..N 只當編號，實際 seed 取 `Rng::new(編號).next()`，串流與 sketch 共用。`Config::seed` 的 rustdoc 註明此限制，請使用者選隨機 seed。CSV 記錄實際 seed，任何一列都能單獨重現。`measure.py --repeat` 增加 accuracy，只重跑與計時無關的部分。|`repetitions_do_not_share_hashes`（用 0..N 時失敗）；docs/08「相同記憶體的準確度」的更正|
|D25|02 §2 規定刪到 N=0 時直接重設，第一版照做，每次都清整張表。反例：總數在 0 與 1 之間來回的流，每次刪除都付 O(d·w)，寬 2^20、depth 3 時約 26 µs，表內留一筆時只要 35 ns|寬度與布局仍為初始值時，最後一筆改用一般的減一，再重設統計、歷史與調校狀態，成本 O(d)。依據是第 0 層每列和恰為 N（D21），所以 N=1 時每列只有一格是 1，減一後全為零，誤刪過也一樣。寬度或布局已改變時仍重建初始表：上次清空後必定做過至少同樣大小的重建，所以攤還成本不變。歸零後仍與新建完全相同（D3 不變）。`clear()` 本身照舊是 O(d·w)。|`dropping_the_last_item_does_not_rewrite_the_table`（修正前失敗）、`dropping_the_last_item_forgets_tails`、`wrong_deletions_leave_nothing_in_an_empty_sketch`、`rejected_deletions_change_nothing` 的擴充，四個新突變。合法流有 Lean `last_delete_zeroes`；誤刪後的情形只有測試|
