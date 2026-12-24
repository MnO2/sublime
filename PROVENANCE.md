# 來源台帳

|範圍|來源|狀態|
|---|---|---|
|M0 規格與研究|Codex 研讀論文及官方 C++，版本記於 docs/00-source.md|含工程取捨及差異紀錄，非正式 clean room|
|M0 harness、scripts、lean|本次為交接獨立編寫，延續既有交接包驗收格式|測試與驗證工具，不連結作者專案|
|reference/observations.txt|包外執行作者 CMS 的自訂測資所得數值|僅比較觀測，不隨 crate 發布|
|M1–M8 生產 Rust|Claude Opus 5.6 依 docs/01–04 與 Rust 標準庫編寫，未開啟作者 GPL 原始碼|逐模組見下表|

授權尚未核定。遵循 [06](docs/06-provenance.md)。

## 模組

實作者皆為 Claude Opus 5.6。各模組均未參閱第三方原始碼。M0 研究者讀過作者程式的事實仍然有效，本案不主張 clean room。

|模組|日期|設計依據|測試來源|
|---|---|---|---|
|src/address.rs|2026-12-22|docs/02 §1 的公式，SplitMix64 公開混合式（公有領域）。測試用其狀態 0 的首個公開輸出值。|自撰|
|src/schedule.rs、sketch.rs、validate.rs|2026-12-22|docs/01、02 §2、§5。validate 的精確列和（D21）與歸零時不清整張表（D25）為本案自行推導。縮容時分辨先前的誤刪與不存在的 key（D26）亦同。|自撰，加 harness 契約|
|src/config.rs、error.rs、memory.rs|2026-12-22|docs/01|自撰|
|src/testing|2026-12-22|docs/02 §2 的事件模型、docs/04。xorshift64* 依公開公式。|自撰|
|src/vale/{bits,layout,trits,arena,mod,tune}.rs、stats.rs|2026-12-22|docs/02 §3–§4。chunk 位元配置取自該節。三進位表由 `const fn` 依定義產生並有測試。rank/select 用標準的 popcount 與最低位元清除，未照抄任何實作。局部進借位為本案自行推導。提早調校與預留成長空間（D20）、調校時機與縮容後不預留（D23）為本案自行設計，依據只有本案的量測。|自撰|
|tests/contract.rs|2026-12-22|harness/adapter.rs.in 原樣複製|harness|
|tests/memory.rs、src/testing/{replay,soak}.rs、fuzz/|2026-12-22|docs/04|自撰|
|src/testing/workload.rs、bench/、scripts/measure.py|2026-12-22|docs/05。Zipf 取樣用 Walker 別名法，依公開演算法自撰。重複實驗的 seed 由既有的 xorshift64* 打散（D24）。dense 對照組為自撰，不是外部實作。|自撰|
|CRATE.md、scripts/release_check.sh|2026-12-22|docs/01、04、06|自撰|
|scripts/{mutants.py,replay.sh,soak.sh,miri.sh}、.github/workflows/ci.yml、scripts/check.sh 的 bench 與 fuzz 檢查（2026-12-23）|2026-12-22|docs/04|自撰|
|lean/Sublime/{Codec,Bits,Packed,Refine,Shift}.lean、Replay.lean|2026-12-22|docs/03 與上述 Rust 模組|Lean 核心檢查|
|lean/Sublime/{Schedule,History,Machine}.lean|2026-12-22|docs/03。單側性論證為本案自行推導，見 decisions D2。|Lean 核心檢查|

## 開發相依

crate 本身沒有任何相依。下列套件只用於開發，各自是獨立的 workspace 與 lock，都由本機 cargo 快取離線解析，沒有下載，也不進入發行包。逐一核對過授權，沒有只能選 GPL 系的套件，來源都是 crates.io。

|範圍|套件數|直接相依|授權|
|---|---:|---|---|
|fuzz/|10|libfuzzer-sys 0.4.13|MIT 或 Apache-2.0，libfuzzer-sys 另含 NCSA。r-efi 可選 MIT，且只用於 UEFI 目標|
|bench/|44|criterion 0.7.0、libc 0.2（讀執行緒 CPU 時間）|MIT、Apache-2.0、BSD-2-Clause、Unlicense 擇一，unicode-ident 另含 Unicode-3.0|

`./scripts/release_check.sh` 會重做這項核對。

工具：cargo-fuzz、Miri、Lean 4.36.0（Std）。只執行，不散布。
