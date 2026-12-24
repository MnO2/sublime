# Sublime · Rust crate 與交接文件

可成長的 Count-Min Sketch 與 VALE 變長計數器。使用者可選只增模式，或在外部已知 key 餘額的前提下支援刪除與縮容。目標為串流頻率估計。M1–M8 已實作，目前狀態與未驗項目見 [STATUS.md](STATUS.md)。crate 的英文說明在 [CRATE.md](CRATE.md)。授權未定，不發布。

```sh
cd ~/Develop/sublime
./scripts/check.sh bootstrap
./scripts/bench.sh base
./scripts/check.sh candidate      # 格式、clippy、測試、rustdoc、Lean audit、bench 與 fuzz、短基準
```

|其他檢查|內容|
|---|---|
|./scripts/replay.sh|Rust 與 Lean 可執行模型逐 byte 比對|
|./scripts/soak.sh|100 seeds × 10⁵ 混合操作，失敗自動縮短並存檔|
|./scripts/miri.sh [target…]|核心測試，可指定大端序與 32 位元目標。需 nightly|
|cd fuzz && cargo +nightly fuzz run codec 或 transitions|需 cargo-fuzz|
|python3 scripts/mutants.py|植入 58 個錯誤，確認測試抓得到。逾時另列，不算抓到|
|python3 scripts/measure.py|完整量測，寫入 results/|
|./scripts/release_check.sh|發行預檢，不發布|

Opus 先讀 [CLAUDE.md](CLAUDE.md)、[STATUS.md](STATUS.md)、[ROADMAP.md](ROADMAP.md)。來源與授權先看 [06](docs/06-provenance.md) 及 [台帳](PROVENANCE.md)。

|章節|內容|
|---|---|
|[00　研究紀錄](docs/00-source.md)|論文索引、官方觀測、差異與量測協定|
|[01　API](docs/01-api.md)|資料、錯誤、立即可見性、刪除前提|
|[02　內部設計](docs/02-engine.md)|擴縮歷史、VALE、尾陣列、調校與驗證|
|[03　Lean](docs/03-lean.md)|已證與待證性質、模型和程式的對應|
|[04　Harness](docs/04-validation.md)|獨立 oracle、候選契約、測試矩陣|
|[05　Benchmark](docs/05-benchmark.md)|資料、實驗方法、採用標準|
|[07　決策](docs/decisions.md)|規格缺口、反例與取捨|
|[08　量測結果](docs/08-results.md)|空間、準確度、延遲與適用場景|

本專案沒有作者 GPL 程式。M0 的研究者讀過上游，授權尚待審查。
