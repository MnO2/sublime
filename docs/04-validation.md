# 04　可執行驗收

需求為 POSIX sh、shasum、Python 3、rustc、rustfmt、Lake 和 Lean 4.36.0。候選另需 Cargo、Clippy。無須網路、官方 headers 或 C++ 工具鏈。均在根目錄執行。

|命令|效果|
|---|---|
|./scripts/check.sh bootstrap|來源數值 SHA、格式、四個模型測試、離線上游觀測檢查、Lean build 和 axiom audit|
|./scripts/reference.sh|預設驗凍結觀測。可選傳入獨立量測工具的絕對路徑，要求工具不帶參數、stdout 遵守 00 格式，執行後逐行 cmp。不可傳入不可信程式。|
|./scripts/bench.sh base|獨立 dense 模型三組各十萬次更新與查詢|
|./scripts/check.sh candidate|M1 起編譯實際 crate、Clippy、debug/release、具名測試、rustdoc、bench/ 與 fuzz/ 的格式與 Clippy、bench/ 的測試，以及基準精度對照。M0 缺 Cargo.toml 應 exit 2。|
|./scripts/bench.sh candidate|release rlib 連結外部 harness，兩側同序跑，嚴格比較非時間欄位|

M1 建 Cargo.toml、src/lib.rs、tests/ 和 lock。將 harness/adapter.rs.in 複製為 tests/contract.rs，禁止搬動相對路徑。crate 的 lib 名須為 sublime。adapter 只要求 01 的核心方法。M1 起不得從生產路徑匯入 harness。candidate 綠燈不能替代 M3–M8。

## 三個 oracle

1. 精確真值用每 key 獨立計數，所有合法前綴檢查單側性。缺席者可非零，全空須歸零。
2. harness/model.rs 的 Dense 使用獨立 u64 row 與 frozen snapshots，程式不依賴 production。固定 seed 7、3 列、w0=16、first=64，先插 4097 後合法刪 4097。每筆核對 N、width、操作 key；每 127 步與尺寸變化查 160 keys。另測縮容後再成長、無效配置、禁止刪除、單一熱 key。
3. journal_cells 從操作史反向掃描，以歷經最小寬度決定投影，不使用 snapshot 減法。逐格與 Dense 比較。對照外部 C++ 僅做行為與趨勢檢查，因映射不同，不要求 Rust 重現上游平均誤差。

## 每站要補

- M1–2　固定、平方根、線性；depth 1/3/5/32；first 2、奇數及接近上限；空、全相同、固定兩 key 碰撞後分流、不同 row hash、刪除舊 key 及刪後重插。每個門檻精確測 ±1。窮舉 3 個 key 長度 ≤8 的合法增刪，另以小 first 強制擴縮。永不以 estimate 正值生成刪除。
- M3　s 從 1 到 63，v 包含 0、1、2^s±1、3^j·2^s±1、u64::MAX。用 u128 產生再篩。比較平凡解法、rank/select 與位元實作。測 01 和 10 相鄰、連續 delimiter、截斷、非正規零、最高位、63/64 及 127/128 邊界。惡意內部狀態由測試建構，不對外公開 raw constructor。
- M4–5　所有可行 (s,c) 做 decode/encode，局部進借位不改鄰格。pool 剛好滿、超一片、tails 回收、slot 重用、最後一塊 padding、clustered hot keys。用小 layout 引發尾陣列，retune 前後逐格含歷史對照。注入每一個 try_reserve 失敗點，錯誤前後公開讀值與資料快照一致。強制 u64 上限與縮容中間和超 u64。
- M6–7　100 seeds × 10⁵ 次混合操作，保留 BTreeMap 真值，隨機更新、查詢、clear、retune、反覆擴縮。失敗自動縮短並保存 config、seed、prefix、op 和兩側投影至 tests/regressions。另跑長流與固定記憶體趨勢。CI 包含 Linux x86_64、macOS arm64、實測 MSRV；Miri 測核心、fuzz codec 與 transitions。未測 ISA 明列。
- M8　確認 release validate 非空、未使用 sparse truth 回答、未隱藏尾配置。檢查發行包、依賴與授權台帳。功能測試、模型證明、論文實驗、授權審查分開記錄。
