# Opus 5.6 實作指令

在 ~/Develop/sublime 就地完成 ROADMAP 的 M1–M8。先讀 README、STATUS、docs/06-provenance.md、PROVENANCE.md 與 docs/00–05。以論文及本案獨立設計為依據，不讀、不下載、不翻譯、不連結官方 GPL 程式。沒有正式 clean-room 保證。保持 publish=false。所有變更限定本專案，不推送、不發佈、不自行下載大型資料。

先跑 ./scripts/check.sh bootstrap 和 ./scripts/bench.sh base。建立 Cargo.toml（暫名 sublime-sketch，lib sublime、edition 2021）、Cargo.lock、src/lib.rs、tests/，複製 harness/adapter.rs.in 為 tests/contract.rs。先用獨立撰寫的 dense 版本實作 01–02 的更新與歷史，跑 ./scripts/check.sh candidate。不要匯入 harness 作答案或只保留精確 key 表。隨後完成 packed VALE、tail arena、自動調校和所有正式驗證。

每站更新 STATUS.md、PROVENANCE.md、lean/REFINEMENT.md，記錄命令、測試、定理、未證與下一步。持續處理可做項。規格矛盾先保留反例，在 docs/decisions.md 記錄取捨並更新證明與測試，不可削弱 oracle。遇硬體或資料缺口先完成其餘工作，未驗項明示。Rust、rustdoc 用英文，交接文件用繁體中文。不得為通過驗收而保留無效 validate 或宣稱未證的誤差保證。
