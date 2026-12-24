# 交接狀態

|階段|狀態|
|---|---|
|M0|完成。規格、oracle、10 條基礎定理。|
|M1|完成，2026-12-22。|
|M2|完成，2026-12-22。|
|M3|完成，2026-12-22。|
|M4|完成，2026-12-22。|
|M5|完成，2026-12-22。|
|M6|完成，2026-12-22。CI 於 2026-12-24 在 `c46a5c8` 首次全部通過。|
|M7|完成，2026-12-22。公開資料集、外部 sketch、x86_64 未測。|
|M8|完成，2026-12-22。只做本機預檢，授權未定，未發布。|

## M1　2026-12-22

- 變更：Cargo.toml（publish=false、零 runtime 依賴）、Cargo.lock、src/{lib,config,error,address,schedule,memory,dense,sketch,validate}.rs、tests/contract.rs（harness/adapter.rs.in 原樣複製）。
- 測試：`./scripts/check.sh candidate` exit 0，三組 100000 筆基準的非時間欄位與 dense oracle 一致。

## M2　2026-12-22

- 變更：src/testing 的可配置 dense 模型與反向 journal，兩者不引用生產程式。所有配置經 memory.rs，測試可逐一注入失敗。
- 測試：17 項單元測試，debug 與 release 皆過。三把 key、長度 ≤8 的合法增刪全部 174766 個前綴，三種策略逐一比對。九種成長設定的門檻 ±1、depth 1/3/5/32。
- 失敗紀錄：窮舉測試初版以固定下限檢查訪問數，debug 縮短長度後誤報，改為比對動態規劃算出的精確數。
- Lean：新增 21 條定理，涵蓋門檻、歷史投影、合法流單側性、計數上界、歸零與 InsertOnly。對應見 lean/REFINEMENT.md。
- 規格取捨：見 docs/decisions.md D1–D5。

## M3　2026-12-22

- 變更：src/vale/{bits,layout,trits}.rs。跨字欄位、rank/select、三進位 codec、單塊封裝與正規性檢查。
- 測試：全部 1452 種 (s,c) 布局逐一測試。編碼器與另寫的逐位元平凡解法比對全部 512 bits，另測 3^j 邊界、pool 恰滿與超一片、十種畸形 extension、位元翻轉後必拒絕或可正規還原。
- Lean：Codec 12 條、Bits 6 條，put/get 以相同的 shift 與 mask 建模，含跨字欄位。

## M4　2026-12-22

- 變更：src/vale/{arena,mod}.rs、src/stats.rs。生產路徑的 dense 已刪除，dense 只剩 src/testing/oracle.rs（cfg(test)）與 harness。
- 更新分兩階段：先算出每列的新 chunk 並取得全部記憶體，再提交。提交階段不配置、不失敗。
- 測試：`./scripts/check.sh candidate` exit 0。每一個配置點逐一失敗，前後的邏輯計數器與歷史一致。u64::MAX 上限、多列同時溢出、尾陣列回收與槽重用。
- 突變檢查：`python3 scripts/mutants.py`，27 個植入錯誤全數被測試抓到。首輪三個存活（N=1 誤刪、high 上限、validate 列和），已補測試。更早一輪的結果無效，因為當時基線本身有失敗的測試，腳本現在會先驗證未突變的專案。
- Lean：Packed、Refine 共 20 條。packed 狀態機在任意布局、尾模式與 retune 選擇下 refine dense 狀態機，合法流查詢不低估。

## M5　2026-12-22

- 變更：src/vale/tune.rs、公開 `retune`、`Debug`。自動調校為 best effort，失敗只記錄，不影響已成功的更新。
- 測試：強制布局與 retune 的隨機 churn，每次前後比對全部層級的邏輯格。三種觸發、退避、逐一配置失敗。tests/memory.rs 以計數配置器逐 byte 核對 Stats，重建尖峰不超過最大留存量的 3 倍。
- 發現並修正：先縮回第 0 層再刪最後一筆時，歷史 Vec 的容量沒有釋放。
- 規格取捨：D6–D12。

## M6　2026-12-22

- 效能剖析後採用局部進借位（D13）。偏態負載新增 681→98 ns、刪除 1171→121 ns。候選的倒數乘法無效益，已放棄（D14）。
- Lean：新增 Shift 6 條，audit 共 75 條，只用允許的三個公理。`lake exe replay` 執行同一份已證明的定義，`./scripts/replay.sh` 與 Rust 逐 byte 比對：14400 筆更新、2425 個完整狀態、全部 1452 種布局的 chunk 字組，一致。負向對照（少一筆更新、改一個值）都能抓到。
- Soak：`./scripts/soak.sh`，100 seeds × 10⁵，2819 次擴容、1422 次縮容、1606 次歸零，無失敗。縮短與存檔以植入錯誤驗證過，18034 步縮成 47 步。tests/regressions 目前沒有檔案，因為正式程式沒有失敗案例。
- Fuzz：`cd fuzz && cargo +nightly fuzz run codec`（或 transitions）。先後兩輪，各 45–50 秒，最後一輪在最終源碼上跑了 35.0 萬與 3.8 萬次，無失敗。同樣的設定在幾秒內抓到兩個植入的錯誤。時間很短，不算長期 fuzz。
- Miri：`./scripts/miri.sh [target…]`，aarch64-apple-darwin、s390x-unknown-linux-gnu（大端序）、i686-unknown-linux-gnu（32 位元）各 47 項通過、1 項因規模略過。Miri 下迴圈取樣較疏。
- 突變檢查：`python3 scripts/mutants.py`，37/37（含下述修正的新突變），沒有靠逾時或編譯失敗判定的。
- MSRV：Rust 1.85 實測全部測試通過，已寫入 rust-version。更舊的版本本機沒有，未測。
- 重讀源碼時發現並修正：多列同時需要新尾陣列而中途配置失敗時，先備妥的尾陣列會留到下一次更新才釋放，且沒有計入 Stats。邏輯狀態不受影響。已補斷言與突變。
- 失敗紀錄：i686 首輪失敗，原因是測試本身用到 2^40 的寬度，已改。
- 未驗：CI 三個平台、x86_64 實機、BMI2。

## M7　2026-12-22

- 變更：bench/（獨立 workspace）、scripts/measure.py、docs/08-results.md。命令：`python3 scripts/measure.py --run NAME`，再加 `--micro`。採用的結果是 results/20261222-m4pro，14 個步驟全部 exit 0。
- 結果：矩陣 5400 組低估 0 件，2700 組與同排程 dense 逐 key 相同。固定寬度在相同峰值記憶體下，十一種有意義的負載贏十種。擴容的表只在偏斜的只增流較準。更新比一般計數器慢 7–9 倍。完整取捨見 docs/08。
- 作廢紀錄：首輪計時受機器上其他工作干擾，95% 區間常大於數值，已改用執行緒 CPU 時間重跑（D18）。
- 更正紀錄：等預算表與偏態表首輪以結束時的留存量配對，違反 docs/05 的峰值規定，高估了 sublime。已改正補跑，unique、phases、zipf0.0 的部分結論因此由贏轉輸。
- 最大弱點：計數器同步長大時留存量暫時膨脹，實測最多到結束時的 9 倍，並超過同排程 dense u64（D19）。後續已改善，見下方「提早調校」。
- 未驗：Kosarak、WebDocs、CAIDA、外部 sketch、x86_64 與 BMI2。

## M8　2026-12-22

- 變更：CRATE.md、rustdoc、`rust-version = "1.85"`、include 白名單、scripts/release_check.sh。
- 測試：`./scripts/release_check.sh` exit 0，27 個檔案、52 KiB，相依樹只有自己，打包後的副本測試全過。負向對照（設授權、publish=true、多打包檔案、外部引用、加相依）五種都擋下。
- 未完成，需要權利人決定：授權、repository 與 documentation 連結、是否發布。

## 提早調校　2026-12-22

- 變更：src/vale/tune.rs、sketch.rs 的一處呼叫、lib.rs 的成本說明。計數增加時預留一個冷卻期的平均增量；尾塊快速擴散時可提早調校（D20）。測試與文件一併更新。
- 測試：先寫 `synchronized_growth_stays_small`，舊版最壞達一般 u64 表的 1.19 倍而失敗，新版通過。另加兩項針對觸發條件的測試，突變增為 42 個。
- soak 補強：改善後隨機操作不再碰到尾陣列（最多 0 個），覆蓋變弱。已加入刻意的緊布局操作，短測試的門檻由 1 提高到 5 個，實際 14 個，完整 soak 最多 295 個。
- 量測：`python3 scripts/measure.py --run 20261222-early-tuning`，低估 0 件，AAE 與前一版逐組相同。過程中最大留存量幾何平均 0.86 倍，最壞的 phases、Sqrt 由 446 降為 58 KiB。相同峰值記憶體下，固定寬度十一種全贏，Sqrt 七種只增流全贏。
- 退步：clustered 的 Linear 留存量多 11–15%。Linear 遇上均勻或全新的 key 時，更新時間依長度為舊版的 0.47–1.77 倍，平均 1.04。詳見 docs/08。
- 事後由微基準發現的缺陷，已於 2026-12-23 修正（見「調校時機修正」）：擴縮後若冷卻期已過，調校會擠進同一次更新，使該次更新慢 2.2–2.3 倍（3×4096 格，擴容 381→882 µs、縮容 210→470 µs）。整段串流的最長停頓沒有變長。
- Lean：模型把布局視為任意選擇，證明不需更動。調校的時機與好壞只有測試，沒有證明。

## 審查修正　2026-12-22

- 修正一：`validate()` 查不出任一格多 1，改為要求精確的列和（D21）。
- 修正二：徒勞的手動 `retune()` 不再拖慢自動調校（D22）。
- 修正三：32 位元平台上，`width × depth` 達 2^26 時調校的 byte 數超出 `usize`，改用 u64 計算。修正前 i686 的 Miri 在 `large_tables_are_ranked_correctly_on_32_bit` 溢位 panic。該測試只算成本與排名，沒有實際建出這麼大的表。
- 加速：`estimate` 改為逐列計址，depth 1 約省一半，depth 3 約省四分之一，depth 5 差距約 5%。見 docs/08。
- 測試：新增三項並擴充 `validate_detects_corruption`，四項在修正前都失敗。突變由 42 增為 46 個。
- Lean：沒有更動。精確列和沒有定理，只有推導與測試。
- 當時留待決定的三項已於 2026-12-23 完成，見「調校時機修正」。

## 調校時機修正　2026-12-23

- 修正一：擴縮與調校不再落在同一次更新，調校最早在下一次更新執行（D23）。原先在副本上驗證的寫法是至少晚 1024 筆，正式版沒有採用：總數在門檻附近來回時，調校會一直被往後推，20 次擴縮、約兩萬筆更新中一次也沒有發生。
- 修正二：縮容後的調校不再預留成長空間，折回後留下的尾塊也不再使它預留。淨效果很小，好壞都有，數字見 D23。
- 修正三：`scripts/miri.sh` 不再依名稱排除測試，改由測試自己以 `cfg_attr(miri, ignore = "原因")` 標記。`growing_counters_get_room_for_one_cooldown` 改用較小的表，`churn_with_forced_layouts_and_retuning` 在 Miri 下跑縮短版，所以完整的調校路徑也進了 Miri。
- 修正四：`scripts/mutants.py` 把逾時列為 TIMEOUT，不算抓到，並使腳本失敗。時限可用環境變數 LIMIT 調整。測試時另外發現，舊寫法逾時後只終止 cargo，測試程式會繼續空轉，已改為終止整個程序群組。以植入無窮迴圈驗證過：逾時、抓到、存活三種結果分開列出，沒有殘留程序。
- 測試：新增三項，其中兩項修正前失敗，另一項在 1024 筆的寫法下失敗。突變由 46 增為 51 個。
- Lean：沒有更動。

## seed 修正　2026-12-23

- 問題：bench 以 0、1、2… 當重複實驗的 seed，而鍵映射是 key 加 seed 再混合，相鄰 seed 只把 key 平移一格。先前各版 docs/08 的「20 seeds」因此不是 20 次獨立實驗（D24）。
- 變更：bench/src/main.rs 改用打散的 seed，`Config::seed` 的 rustdoc 註明限制，scripts/measure.py 的 `--repeat` 增加 accuracy，報告不再寫死 seed 0。產品只改了這段 rustdoc，鍵映射與其他程式碼不變。
- 測試：新增 `repetitions_do_not_share_hashes`，用 0..N 時失敗，改後通過。它在 bench/，當時 check.sh 與 CI 都不會跑到，見下方「檢查涵蓋 bench 與 fuzz」。measure.py 重整前後，完整與 `--quick` 兩種模式啟動的程序相同。
- 量測：`python3 scripts/measure.py --run 20261223-scattered-seeds --repeat accuracy`，再換成 `--repeat budget`，都是 exit 0。該資料夾由 `20261223-one-rebuild` 複製而來，舊的一份保留不動。其餘各項只用單一 seed，直接沿用，manifest 以 `based_on` 與 `repeated` 標明。
- 結果：低估 0 件，擴容 19290、縮容 2745 次與先前相同。表列負載的勝場沒有改變，比值變動不超過 7%（誤差極小的 zipf1.6 Linear 除外）。新發現 clustered 的 Sqrt 與 Linear 在 20 個 seed 中各有 2 個出現誤差，已用雜湊獨立算出是同樣兩個 seed，屬正常碰撞，見 docs/08。
- Lean：沒有更動。

## 歸零路徑修正　2026-12-23

- 問題：每次刪到 N=0 都清整張表，總數在 0 與 1 之間來回的流因此每次刪除都付 O(d·w)（D25）。
- 變更：src/sketch.rs 的 `remove_last`。寬度與布局仍為初始值時改用一般的減一，否則照舊重建。src/vale/mod.rs 新增 `forget_tails`，lib.rs 的成本說明一併更新。歸零後仍與新建完全相同，`clear()` 不變。
- 測試：新增三項並擴充一項。`dropping_the_last_item_does_not_rewrite_the_table` 修正前失敗，其餘確認編碼、統計與調校狀態都等同新建，含有尾塊、擴縮、重新調校與誤刪過的情形。突變由 51 增為 55 個，其中一個舊突變改寫成新的程式碼。
- 時間：depth 3、Fixed，經過空表的一次新增加一次刪除，新舊版輪流執行三次的中位數。表內留一筆時不變。探針是一次性的，沒有留在專案中。

  |寬|2^12|2^16|2^20|2^22|
  |---|---:|---:|---:|---:|
  |修正前，ns|220|2560|25949|99734|
  |修正後，ns|52|62|65|131|

- 數據：以新程式重跑準確度矩陣與等預算比較，輸出與 `results/20261223-scattered-seeds` 逐位元組相同，docs/08 的數字不變。
- Lean：新增 `last_delete_zeroes`，合法流在第 0 層刪除最後一筆時，減一得到的列等於空表。誤刪後的情形沒有定理，只有推導與測試。

## 檢查涵蓋 bench 與 fuzz　2026-12-23

- 問題：兩者是獨立的 workspace，以 `#[path]` 或 `include!` 直接編譯產品的私有模組。產品改名就可能弄壞它們，而 check.sh 不會發現。
- 變更：`./scripts/check.sh candidate` 增加兩者的格式與 Clippy，以及 bench/ 的測試。用 stable 即可，不需 nightly。沒有快取時約多 10 秒。CI 的 candidate 工作本來就執行這個腳本，所以一併涵蓋。
- 驗證：在副本中把 `trits::read_high` 於 src/ 內一致改名，舊的 check.sh 仍為 exit 0，新的在 bench 編譯失敗，單獨對 fuzz 執行 Clippy 也失敗。另把 bench 的 seed 改回 0..N、弄亂 fuzz 的格式，也都擋下。
- 未涵蓋：fuzz 的實際執行仍需 nightly 與 cargo-fuzz，只在 CI 的 fuzz 工作或手動進行。

## 建立 git 儲存庫　2026-12-23

- 依權利人指示建立 git 儲存庫並推送到 https://github.com/MnO2/sublime ，這是公開的儲存庫。CLAUDE.md 的「不推送」以這次指示為準。crate 本身仍是 publish=false，沒有發布到 crates.io，授權仍未定。
- `results/`、各處的 `target/`、`lean/.lake/` 與 fuzz 的 corpus 不納入版本控制。
- 修正：在 git 儲存庫中，cargo 會在發行包多放一個 `.cargo_vcs_info.json`，release_check.sh 的白名單因此失敗。已加入該檔，內容只有 commit 編號；多放其他檔案仍會擋下，在副本中驗證過。
- CI 由第一次推送觸發，寫下這段時還沒有結果。

## 誤刪後的縮容與 CI 版本　2026-12-24

- 修正一：誤刪之後，合法刪除可能在縮容門檻全部被拒絕，錯誤卻說是該 key 不存在（D26）。新增公開錯誤 `WrongDeletion`，折回時先合併再扣掉此次刪除，據此分辨是先前的誤刪還是 key 不存在。狀態不變的保證照舊，恢復方法是 `clear()`。
- 修正二：Rust 1.100 的 Clippy 新增 `chunks_exact_to_as_chunks`，fuzz/fuzz_targets/transitions.rs 因此在 `-D warnings` 下失敗。CI 每次安裝最新的 stable，本機是 1.97，所以本機看不出來。已改用 `as_chunks`，CI 的 candidate 工作固定用 1.97.0。以 1.100.1 對 fuzz/ 執行 Clippy 確認修正前失敗、修正後通過，根目錄與 bench/ 原本就通過。1.100.1 沒有安裝 rustfmt，格式只在 1.97.0 檢查過。
- 修正三：`measure.py --repeat` 中途失敗時，舊的 CSV 還在，manifest 裡對應的紀錄卻已換掉。現在全部成功才一起取代。以假的執行檔在副本中驗證：第二步失敗時整個資料夾逐位元組不變，成功時紀錄與 CSV 都正確。`source_sha256` 另納入 bench/Cargo.toml，所以舊資料夾的 `--micro` 會因雜湊不同而拒絕。
- 清理：docs/02 §5 的列和規定改成與 D21 一致，soak.rs 與 measure.py 各一處註解改正，ci.yml 刪去過時的說明。
- 測試：新增兩項並擴充一項，`damage_is_not_blamed_on_the_key_at_hand` 修正前失敗。突變由 55 增為 58 個，其中一個舊突變換成四個。
- Lean：沒有更動，理由見 lean/REFINEMENT.md。
- 驗證：`check.sh candidate` exit 0，`cargo +1.85 test` 全過，`replay.sh` 一致，完整 soak 無失敗，`release_check.sh` exit 0，突變 58/58、逾時 0 個。fuzz codec 與 transitions 各 46 秒，14.9 萬與 1.0 萬次，無失敗，當時機器負載很高，次數比上次少。Miri 在 aarch64-apple-darwin、s390x、i686 各 60 項全過，另 18 項由測試自行標記略過。
- 沒有重測時間與準確度。縮容每格少一次比較，其他路徑不變。

## CI 首次結果與不穩定的測試　2026-12-24

- 結果：`7a38bc0` 的 candidate 在 Linux 與 macOS 都失敗。`c46a5c8` 在分支上只剩 macOS 失敗，同一個 commit 在 main 上全部通過，涵蓋 Linux x86_64 與 macOS arm64 的 candidate、Rust 1.85、Miri 三個目標與兩個 fuzz 目標。
- 原因：tests/memory.rs 用全域計數器，測試框架自己的執行緒在測試開始後釋放記憶體時，讀數會少掉那一部分。本機重跑原測試 1,400 次，失敗 2 次，留下紀錄的一次少了 816 bytes。是測試的問題，`stats()` 回報的位元組數沒有錯。CI 的完整 log 要登入才能看，所以沒有直接確認 macOS 失敗的就是這一項。
- 變更：計數改為每個執行緒各自統計，比對仍逐 byte 相等，沒有放寬。
- 驗證：加上另一個持續配置記憶體的執行緒，原測試 30 次全部失敗，修正後 30 次全部通過。這個情境只在暫存副本執行，沒有加入測試。`check.sh candidate` exit 0，`cargo +1.85 test` 全過。
- 未驗：bench/src/alloc.rs 也用全域計數器，但只在量測程式中使用，沒有測試依賴它，這次沒有更動。

## 最終驗證　2026-12-23

表內各項都在歸零路徑修正後的源碼上重跑過，之後的變更與結果見前面兩節。仍未驗的是 x86_64 與 Linux 的效能、公開資料集和外部 sketch。docs/08 採用 `results/20261223-scattered-seeds`，14 個步驟全部 exit 0，含微基準。量測後產品多了 `Config::seed` 的 rustdoc 與歸零路徑的修正，所以 manifest 的 product_sha256 與現在的源碼不同，`--repeat` 會因此拒絕在這一輪上重跑。

- 低估 0 件。以下時間來自調校時機修正當時的比較：更新時間為前一版的 0.988 倍，對照組為 0.995 倍。
- 含擴容的那次更新由 882 降為 351 µs，含縮容的由 470 降為 193 µs。
- 225 列延遲量測只有 56 列符合「未受干擾」的標準，其餘照規定標記。原因推測是時脈偏低，說明見 docs/08。首輪量測因負載過高作廢。

|檢查|結果|
|---|---|
|`./scripts/check.sh candidate`|exit 0，含 76 條定理的 audit，以及 bench 與 fuzz|
|`cargo +1.85 test`|全過|
|`./scripts/replay.sh`|14400 筆更新、2425 個完整狀態、1452 個 chunk 一致|
|完整 soak|100 seeds × 10⁵，無失敗。擴容 2819、縮容 1422、歸零 1606 次，尾陣列最多 295 個|
|`python3 scripts/mutants.py`|55/55，逾時 0 個|
|`./scripts/miri.sh`，三個目標|各 58 項全過，另 18 項由測試自行標記略過|
|cargo fuzz codec、transitions|各 46 秒，76.8 萬與 11.9 萬次，無失敗。時間很短，不算長期 fuzz|
|`./scripts/release_check.sh`|exit 0，28 個檔案（含 cargo 自動加入的 `.cargo_vcs_info.json`）、60 KiB|

## 下一步

1. 縮短 Linear 的停頓。調校與擴容都一次重建整層，百萬筆時約 110 ms。候選做法是分批重建，但會增加狀態與證明的負擔。
2. 權利人決定授權與是否發布。
3. 把 CI 的 action 釘到 commit，在 x86_64 與 Linux 實機量測效能。CI 已在 Linux x86_64 跑過功能檢查。
4. 取得公開資料集並確認使用條款後，補論文實驗 1 與 4。
