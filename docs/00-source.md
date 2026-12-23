# 00　研究依據與可驗證差異

Navid Eslami、Ioana O. Bercea、Rasmus Pagh、Niv Dayan，[Sublime: Sublinear Error & Space for Unbounded Skewed Streams](https://arxiv.org/pdf/2603.14190v3)，2026-04-28 v3，SIGMOD 2026，[出版版](https://doi.org/10.1145/3802116)。研究用 PDF SHA-256 為 f26c3d7682608e56e6d3f40676178e914c895a996adfacc96d5242d24b4cbc9c。實作者應讀論文與本規格，來源審查者另見 [授權紀錄](06-provenance.md)。

## 論文導讀

|章節|要實作或驗證的主張|
|---|---|
|§1–3|傳統 Count-Min Sketch (CMS) 以 d 個 row 的最小值估頻率。固定寬度對長流累積碰撞，固定計數器長度浪費偏態資料的小值空間。|
|§4.1、圖 4–6|VALE 只改計數器表示，低位 stub、高位三進制、overflow bitmap、共享 extension pool 和 tails。要能逐格還原，禁止近似進位。|
|§4.2、圖 7|寬度翻倍時複製每列，用 hash 的額外位分流後來的更新。舊碰撞仍在。contract 需要原始快照。|
|§4.3、附錄 A|Count Sketch (CS) 有正負更新方向，依 F₂ 而非 N 成長。Misra–Gries (MG) 另有候選 key 與全體扣減。首版聚焦 CMS，兩者列後續，不把 CMS 保證套上去。|
|§5、附錄 B/C|B.1 以每代碰撞機率累積期望上界。B.2 分析有符號方向與二階矩，MG 分析見 B 後段。5.4 用單側估計歸約至成員查詢下界，5.5 與附錄 C 放寬成含變異條件的雙側誤差。這些是空間下界，不能當 Rust 已達最佳的證據。|
|§6、圖 10–16|實驗 1–5 用來驗 CMS，6–8 的無偏估計、成長與 join 屬 CS 延伸。|

## 官方版本觀測

[作者專案固定版本](https://github.com/n3slami/Sublime/tree/ef590b1b284895e884e1eceeef7dd6d5bc4aa4ff) 僅供來源核對。以下記錄行為，演算法規格在 02 獨立定義。上游核心含自適應 CMS、CS、MG、共用計數器、固定配置版本、基準與測試。測試時執行作者附帶的 CMS/CS 範例和獨立 CMS 探針，沒有跑完整上游測試套件。

|項目|論文或作者程式|本案決定|
|---|---|---|
|可見性|論文提及預取，實測作者版本尚未 flush 時單次新增的查詢為 0，flush 後為 1|成功返回立即可見，預取僅限未來效能實驗|
|映射|論文按每列低位索引，官方預設混合地址策略並支援部分非二次冪尺寸|每列獨立地址空間，寬度為二次冪，方便驗證縮放|
|調校|論文提及 tails 超過 1% 或每計數器閒置超過 2 bits，官方版本有 3% 門檻|採論文訊號，加冷卻及實際 byte 成本複核|
|溢位|論文示範 32-bit tails 與壓縮指標|完整 u64，高位陣列使用索引，無平台指標假設|
|縮容|論文取前兩次門檻平均，官方版本的觸發時機及最低尺寸另有限制|02 明訂整數門檻、首次縮容與歸零|
|記憶體|官方報表可選是否計入歷史層|兩欄皆報，另計 retained、peak、配置器與 workspace|

## 上游實測可重建協定

在獨立研究環境，用 Apple Clang 17、C++17、-O2、arm64。初始每列 1024，深度 3，反函數 T(w)=4w，seed=1。key 用原生 little-endian u64。先插入 17，比較 flush 前後，刪 17 再 flush。對 i=0..16383，如果 i mod 4 為 0 則 key=0，否則 key=(37i+floor(i/7)) mod 1024。完整插入後按相反順序刪除。每個 checkpoint 先 flush，再查 0..1023 所有 key，含缺席者。結果保存在 [observations.txt](../reference/observations.txt)。

首行是單次更新前後可見性。其餘列依序為 N、低估 key 數、全查詢正誤差總和、最大正誤差、作者目前層與含歷史的 size 回報、stub bits、每塊計數器數。前六行成長，後五行刪除。16384 筆時兩種 size 為 9856、17088 bytes。歸零後仍有誤差總和 150、最大 6。這是此版本與此操作史的觀測，不足以斷言所有 workload 都如此。Rust 歸零須恢復初態。兩版雜湊和門檻不同，不能把上游的逐 key 值當 Rust oracle。
