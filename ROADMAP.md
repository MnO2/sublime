# Roadmap

|階段|工作與退出條件|
|---|---|
|M0 ✓|論文、授權、上游觀測、獨立 dense 與操作史模型、Lean 10 條、可執行腳本。|
|M1 ✓|建 crate 與完整 dense prototype，先實作 Config、同步 insert、remove_known、estimate、成長、快照折回與 reset，通過 candidate。|
|M2 ✓|補全配置錯誤與失敗原子性。對所有策略做小狀態窮舉、隨機 churn、逐格 journal 驗證。Lean 證地址、歷史投影與 no-underestimate 主線。|
|M3 ✓|完成純 safe 位元 primitive、trit codec、rank/select、單塊封裝及正規性檢查。通過 04 邊界矩陣，補 Lean Codec。|
|M4 ✓|實作尾陣列 arena、固定布局 VALE、完整升降層轉碼，移除生產路徑的 dense。對照逐格相等、錯誤注入與容量。|
|M5 ✓|自動及手動調校、候選成本、冷卻、歷史與 scratch 統計。任何重包保持觀測結果。檢查長流空間與重建尖峰。|
|M6 ✓|Lean 可執行對照與 audit、fuzz、Miri、CI。再用 profile 決定是否做局部位移、預取或額外 Flat 模式，保留通用路徑。|
|M7 ✓|執行 05 的本機矩陣與可得的論文對照，保存原始數據和報告。量化效能取捨與適用場景。|
|M8 ✓|MSRV、文件、範例、依賴與來源審查、打包白名單。只做本機發行預檢，列明授權與未完成項，不發布。|

M1 起每站執行 candidate，不得把短測當完整交付。CS、MG、merge、序列化另立後續設計，避免放大第一版的證明範圍。
