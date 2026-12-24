# 02　實作規格

## 1　分離邏輯與實體

src/{lib,config,address,schedule,sketch,validate}.rs 與 src/vale/{mod,layout,bits,trits,arena,tune}.rs。每個 Level 有 width、Layout、按 row 排列的 chunks 與自有 tail arena。Sketch 保存 Config、N、active、history（由小到大）、統計與有界 scratch。M1 先用 dense u64 實現相同轉移。切到 VALE 後 dense 僅可在 tests 或 bench 出現。永不保存 key 集、完整流或真值表。

以 row r=0..d−1 定義本案穩定映射。令 z=key+seed+(r+1)×0x9e3779b97f4a7c15，之後 z=(z xor (z>>30))×0xbf58476d1ce4e5b9，再 z=(z xor (z>>27))×0x94d049bb133111eb，h=z xor (z>>31)。全部在 u64 mod 2^64 運算，使用 SplitMix64 的公開混合公式。slot=h & (w−1)，先取低位再轉 usize。這是可重現工程版，不能假設各 row 數學獨立。row 內 chunk=slot/c、local=slot%c，每列末塊無效格永遠為零。layout 改變只改物理尋址，禁止把 hash 對 chunk 數取模。

## 2　成長、收縮與操作順序

第 j 層 w_j=w0·2^j。Fixed 不擴縮。Sqrt 的 T_j=first·4^j，Linear 的 T_j=first·2^j。T 以 u128 checked 計算，超出 u64 時用 u64::MAX+1 哨兵，退回上一層從 j 重算。實際寬度為階梯，並非每次更新都取 sqrt。預設 first=w0²。保留 alpha=0、1/2、1 三種清楚定義的策略，後續泛化再加新 API。

- 新增前先 checked N+1。若 N+1>T_j 則在新的 2w 層把每個 row 整列接上自己，B[r,i]=A[r,i mod w]，再以新寬度對每列各加一。Turnstile 將 A 凍結入 history，InsertOnly 直接捨棄 A。先建新層且完成此次寫入再 commit。若 Layout 不同，逐格轉碼，不可連同每列 padding 整塊複製。
- 刪除先用舊寬度作每列減一。若新 N=0 直接重設，結果須等同新建，作法見 decisions D25。否則 j>0 且新 N < floor((T_(j−1)+T_(j−2))/2) 才縮，定義 T_−1=0。門檻相等不縮；合法單位更新最多一層。例 w0=16、first=64，65 擴到 32，257 擴到 64，160 仍 64，159 回 32，32 仍 32，31 回 16。
- 令 P 是最近一次擴容時凍結的父層。每個父格以 child[i]+child[i+w_parent]−P[i] 還原，再扣掉此次刪除。用 u128 先加，檢查非負及可轉 u64。先合併再扣掉此次刪除：合併本身為負表示先前有誤刪，回 WrongDeletion；只有扣掉之後不足才是此 key 不存在，回 Underflow，見 decisions D26。P=7、左=9、右=6 時得 8。相加會重算，取平均也會錯。縮容時先在新層計算並驗證，成功才同時移除 active 與最近的 P。更早的快照不動。
- 普通更新先檢查整批 d 個目標及可用容量，再套用，預備好所有會新分配的尾陣列或替代 chunk，避免只改部分 row。跨層時透過對舊陣列的唯讀虛擬減一產生縮容結果。若 active 或任一凍結投影可能超過 u64，採保守上限，每次從清空後累計成功 insert 次數，達 u64::MAX 即拒絕新的新增，清空後重置。計數器每格最多含這麼多次新增。自動調校視為獨立 best effort，失敗保留已成功的更新並增加 skips，不得回 Err 誘導呼叫者重試。

### 能說明刪除的模型

每筆事件 e 有符號 ±1，對應當時的 hash。到目前為止，從 e 套用的寬度到現在曾出現的最小寬度記作 m_e。它對每個 i mod m_e = h_e mod m_e 的現存格貢獻一次。擴容把相同貢獻複製給兩個後代，縮容則把較早已複製的部分扣回一次。對每個合法刪除配對同 key 的先前新增，較早事件的 m 不大於較晚者，且皆為 2 的冪。所以新增覆蓋範圍包含刪除覆蓋範圍，配對後每格非負。未配對新增至少在目前指定格貢獻一次。這解釋為何刪完某 key 仍可能留下額外碰撞。N=0 開新歷史，明確丟棄殘留。

## 3　VALE 的獨立 Rust 布局

固定 Chunk 用 #[repr(align(64))] 包 [u64;8]，斷言 size 和 alignment 都是 64 bytes。這是演算法塊大小，不假設每個 CPU 的 cache line 剛好 64 bytes。bit 0 是第一個 word 的 LSB。預設 c=64，s=5。允許 c=1..=96、s=1..=63 且 c·(s+1)≤448。位置與長度驗證後才建 Layout。

|區域|位置 / 定義|
|---|---|
|stub|[0,c·s)，counter i 的低 s bits 自 i·s 起|
|overflow|[c·s,c·(s+1))，第 i 位表示 high 非零|
|pool|起始 p=向上對齊至偶數(c·(s+1))，容量 floor((511−p)/2) 個 2-bit fragments，未用部分清零|
|mode|bit 511，0 inline，1 tails。tails 用 pool 起首 32 bits 放 zero-based arena ID，剩餘區清零|

- v=lo+2^s·hi。hi=0 無 extension。其餘按 slot 遞增串接，hi 每步取 mod 3，由低位到高位。數字 0,1,2 存成數值 0,2,1，終止符為 3。以數值而非畫圖方向定義。例如 s=5、v=181 得 lo=21、hi=5，片段 [1,2,3]。拒絕空 extension、最高位 0、缺終止、超域與解碼溢位。以反向 Horner 法 acc=3·acc+digit，用 u128 後檢查回填。完整 u64 至多 41 個三進位數字及 1 個終止。
- rank(i) 計算 i 之前的 overflow ones。select(k) 從零起算第 k 個 delimiter。已設 overflow 時，m=rank(i)，start 若 m=0 為 0，否則 select(m−1)+1，end=select(m)，只解 [start,end)。先線性掃，後用各 word 的兩個相鄰 bits 做 AND，再只取每個 fragment 的低位並遮掉 pool 外位置。p 偶數，片段不跨 word。select 用逐字 popcount 後反覆清最低 set bit，確認非零才 trailing_zeros。禁止 shift 64，stub 跨字需分兩段 masking。
- 無進借位只更新低位。slow path 先以固定上限 [u64;96] 解一塊，更新、計算大小再重包。之後才加入局部位移，伸長從後往前，縮短從前往後，位移不能覆蓋 bitmap、mode 或相鄰 stub。更新失敗保持原塊。
- 空間不足時，租用該 level arena 中含 c 個 u64 high 的槽，stub 照舊，bitmap 仍準確。arena 建議 Vec<Option<Vec<u64>>> 加 free list，先用 try_reserve 再寫入，ID 需 checked u32。不存在裸指標、地址截斷或跨層借用。尾模式維持到重包或 retune，再嘗試回 inline。釋放後空槽不可保留 backing allocation。額外可選的 Flat 模式採固定每格 s bits、無 bitmap，遇超出值先轉回 VALE，M6 後才做。

## 4　Adaptive tuning

獨立於幾何寬度。以 active 的邏輯計數器為輸入，history 凍結。新層建好、tail chunks 超過 1%，或有刪除且相較上次調校平均有效編碼需求下降超過 2 bits 時排程。以維護的 digit 數與 ideal tail 需求估計，不每筆全掃。冷卻至少 max(1024,d·w) 筆更新，手動 retune 可跳過冷卻。記錄觸發理由與跳過原因。

先做參考搜尋，再優化。建立 0..64 位長直方圖，0 專屬一格。對每個 s 預估每格高位所需片段數，位長 b>s 用 2^(b−s)−1 的三進位位數加 1，其餘為 0。算均值 μ 與變異 σ²，對合法 c 設容量 P。若 P>cμ 取 min(1,cσ²/(P−cμ)²)，否則取 1。這只是受論文啟發的候選排序，未假定實際格獨立。依 d·ceil(w/c)·(64+預估尾率·8c) 選前 8 組，加入當前布局與預設。再逐候選逐塊計真實 tail 成本，計入 arena metadata、row padding。平手保留原布局，否則偏好少尾、再較小 s 與較大 c。自動模式預期至少省 5% 才重建。配置後檢查 retained 確有節省再 swap，舊 layout、values 與資料總量均須可比。全掃成本 O(d·w) 乘固定候選數，避免配置完整 dense 暫存。

## 5　validate 與未來擴充

檢查 N、寬與層數關係、合法 threshold、padding、mode、bitmap、pool 正規性、每個 arena ID 唯一有效、free list 互斥、metadata 與統計。將 active 虛擬折回歷史每層，檢查不下溢。N=0 要全空。每列和要等於由 N、層數與模式推出的精確值，用 u128 累加，推導見 decisions D21。擴容後當前層的列和大於 N，不可直接要求 row sum=N。InsertOnly 不保留歷史，Turnstile 所有歷史的邏輯格合計少於 active 格數，但 bytes 受 layout 影響。

首版不做 merge。未來 InsertOnly 可將同 seed、depth 的較小表抬升後逐格相加，須另定合併後 schedule。Turnstile 不可只合併當前格再假裝有歷史。CS 另設型別與有符號 VALE、獨立方向、median、F₂/AMS 成長，MG 另設具 key 的表與扣減模型。這些不列入 v1 驗收。
