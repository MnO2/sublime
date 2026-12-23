# 06　授權與來源紀錄

## 邊界

[官方 LICENSE](https://github.com/n3slami/Sublime/blob/ef590b1b284895e884e1eceeef7dd6d5bc4aa4ff/LICENSE) 是 GNU GPL v3，檔案 SHA-256 為 5965453e02862d29ff60d4e5b26e287806cb74b984e61906538eddf8ae5a5c38。沒有依據假設另有寬鬆授權。不能只憑 LICENSE 全文的示範通知推定所有檔案為「or later」。這份規劃將作者專案視為 GPL 參考。未決定新 crate 的最終授權。

研究階段已閱讀論文及作者程式、在交接包之外編譯測試。**不宣稱經過正式 clean-room 程序**。交接包不含該專案的 source、headers、測試、建置腳本、預製查表、二進位或連結庫。observations.txt 只有自行產生測資所得的數字與欄名。Rust 測試模型、Lean、規格與工具為本次編寫。公開文件中的方法與作者具體表達須區分，參見[美國著作權局的程式說明](https://www.copyright.gov/register/tx-programs.html)及 [GPLv3 §§0–6](https://gcc.gnu.org/onlinedocs/libstdc%2B%2B/manual/appendix_gpl.html)。§2 對輸出依內容判斷。單靠改語言、隔開程序或移除註解不能保證適用寬鬆授權。這是工程上的風險管理，未提供法律意見。

## Opus 工作規則

1. 以論文、01–03 的數學規格、獨立測資和 Rust 標準庫實作。不開啟外部 GPL 原始碼，不逐行翻譯，不複製作者的表格、測試、配置搜尋程式或說明文字。必要的查表由數學定義生成並測試。遇規格缺口先寫開放問題、反例與自己的設計決策。
2. 不把上游加入 Cargo、FFI、build.rs、submodule、測試依賴或發布包。外部觀察由獨立操作方在包外完成，交換簡單數字。scripts/reference.sh 預設離線，只驗凍結資料。上游自身或修改版本若要另行散布，須另審 GPL 義務。
3. 從 M1 設 publish=false，維護 PROVENANCE.md，逐模組記作者、設計依據、實作日期、測試來源、授權與曾參閱的第三方檔。禁止把 M0 已讀作者程式的事實刪掉。欲採 MIT OR Apache-2.0 為候選方向，先確認新貢獻權利與依賴授權。若需要移植既有受保護的表達，隔離該變更並先取得其他授權或另評估 GPL 路線。
4. M8 執行 cargo tree --locked --edges all、cargo package --list，採 package include 白名單，只打包自有 src、必要 Cargo 檔、重新撰寫的 README 與核定 LICENSE。檢查打包後 README 不引用包外測試檔。檢視 git history、生成檔以及所有直接或間接依賴。若有疑義，保留未發布狀態交由權利人或法律專業人士判定。
