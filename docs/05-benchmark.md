# 05　實驗計畫

希望回答三個問題。相同準確度下 VALE 實際省多少記憶體？相同實際預算下擴容能減少多少長流誤差？遇到突發流量、刪除和重建，單筆延遲是否仍適用於 telemetry、熱門 key 統計或快取 admission？

## 第一層　已提供

./scripts/bench.sh base 跑 harness/bench.rs。每組 100000 筆，case 0 循環 4096 個 key，case 1 約 90% 集中在 key 0，case 2 前半 64 個 key 後半換 4032 個。w0=16、depth=3、Sqrt first=64、seed=7。量純 insert 及按事件頻率查詢的整數 ns/op。精度則對 distinct keys 等權。candidate 同輸入執行，排除時間後比對 CSV。此為短測，不適合作為正式 throughput。

|case|distinct|最終寬|dense AAE|最大正誤差|
|---|---:|---:|---:|---:|
|0|4096|1024|174.92358398|338|
|1|2049|1024|15.91752074|90|
|2|4096|1024|73.21313477|887|

這是指定配置的邏輯 oracle。相同 mapping、schedule、歷史下，壓縮儲存不得改變任何估計。若要提高準確度，要以節省的空間換寬度或改善擴容時機。

## 第二層　Rust 系統測試

比較 exact HashMap（真值）、固定寬 dense u32/u64 CMS、相同 schedule 的 dense、VALE 固定配置、VALE 自動調校、完整 SublimeCms。u32 遇溢位即標示失敗，禁止飽和後續跑。另列有/無歷史兩種模式。進階對照 SALSA、Pyramid、Coding、Tailored 只採經授權審查的獨立外部結果，各自報誤差語意。不能拿相同 nominal counter 數當成相同 byte 預算。

- 維度。depth=1,3,5；width0=64,1024,16384；Growth Fixed、Linear first=w0、Sqrt first=w0²，另以 first=4w0 強制多次擴容。先跑小矩陣 n=10⁵、10⁶、seed 0..4，再挑代表組至 10⁸ 和 seed 0..19。此處的 seed 是重複實驗的編號，實際使用的值要先打散，見 decisions D24。Linear 預估超出機器預算時記錄截點。分別跑相同 hash 邏輯、相同 retained bytes、相同 AAE 三張表。
- 工作負載。uniform、Zipf 0..3.2、全同、單次新 key、熱區每 10⁵ 筆輪替、hot 90%→uniform→hot、刻意集中在一個 chunk、合法 FIFO/隨機刪除、成長後刪至 10% 再回填、門檻附近震盪。兩類查詢分布各自量測，另用獨立且缺席的 key 集觀察碰撞。對字串或 tuple 的前置 hash 計時另列。
- microbench。stub 無進位、第一次建立 extension、3^j 進借位、pool shift、tail 配置與回收、rank/select、單 key 查詢、retune、grow、contract。比較 scalar 與可用 ISA、不同 chunk 密度、直接除法與經驗證的替代方案。M4 Pro 以 portable arm64 為主，x86_64 BMI2 需另機。v1 不為了硬體優化放棄 safe Rust。
- 指標。AAE=Σ|estimate−truth|/D，D 為當下正頻率的 distinct key 數，D=0 用 N/A。另列 median/p95/p99/max、負誤差件數、缺席者非零比例與熱點相對誤差。不可用每個 stream event 加權冒充論文 AAE。每個 T 前後和 N 的 2 次冪取快照，另測 churn 的累積新增量與當前 N。
- 空間。用 size_of 和 capacity 計 active、tail arena 空槽與分配、history、scratch、retained 總量。獨立 allocation run 捕捉重建時新舊共存 peak，另列 RSS 和 allocator 開銷。報 bits/active counter、bytes/event、tail fraction、stub bits、c 及 padding。等預算組按實測 retained 峰值配對，另列含重建暫存峰值是否超額。若只能取離散寬，列前後兩點，不插值假裝達標。
- 效能。固定輸入和 seed，資料產生、排序、真值與 I/O 排除熱段。Criterion 放 dev-dependencies，暖機 3 秒、量測 ≥5 秒、≥30 samples，五個 process 交錯順序。以 ops/s、ns/op、median、95% CI 報告，另採單操作 p99、p99.9、max 與重建停頓，重建與 flush 計入端到端。記錄 rustc -Vv、OS、CPU、allocator、flags、電源模式。

## 第三層　對照論文 §6

|實驗|重現策略|
|---|---|
|1 記憶體與準確度|d=3，Kosarak 約 8M clicks、WebDocs 約 300M words、CAIDA 約 27M tuples。預算倍增至 4 MB，依各資料集可用程度單列。每個點重建。|
|2 偏態|100M 筆、100K distinct universe，Zipf 指數 0 到 3.2，等預算。|
|3 自適應|論文固定組 c=64、s=6、總計約 1M counters。用最接近的可表示形狀並列實際格數，另做單獨 VALE array 精確 1M。|
|4 成長|WebDocs、初始約 32 KiB，畫 AAE 和空間/N，分別列當前層與全歷史。|
|5 收縮|建立後隨機刪除，保留每 key 真值及刪除順序，觀察縮容尖峰與歸零。|
|6–8|CS、F₂ 及 join size 為後續研究，不把 CMS 估計相乘稱為無偏。|

公開資料另確認使用條款，不自動下載。缺少相同 trace 或 hash 時標示替代實驗。外部 C++ 比較遵守 06，flush 要算進可見更新，不能把預取消失的成本略去。

## 判定

任何合法低估、同配置結果不同、縮放破壞資料、錯誤後半更新、無法解碼或 panic 均阻擋交付。對照已核定前版，若 throughput 下滑 >10% 且 CI 分離，或 peak 增加 >10%，需定位與說明。第一版先建 baseline。自適應若在某種負載輸給 fixed，公開適用範圍。保存 results/<run>/manifest.json、accuracy.csv、latency.csv、memory.csv、report.md，含實作版本、種子、資料 hash、參數、N、分布、量測值和失敗原因。
