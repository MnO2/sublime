# 01　Rust 公開契約

暫名 package sublime-sketch，lib sublime，edition 2021，預設 std、safe Rust、零 runtime 依賴，#![forbid(unsafe_code)]。MSRV 以 CI 實測。單寫者 &mut self，多讀者 &self，型別 Send + Sync。所有 key 為 u64，使用者可自行將其他類型映射到穩定 u64，該步驟的碰撞由呼叫端承擔。暫不支援自行發現 top-k、序列化、外部反序列化、任意 merge 或多執行緒寫入。

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Growth { Fixed, Sqrt { first: u64 }, Linear { first: u64 } }
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode { InsertOnly, Turnstile }
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Config {
    pub width: usize, pub depth: usize, pub seed: u64,
    pub growth: Growth, pub mode: Mode,
}
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    InvalidConfig, DeleteDisabled, Underflow, WrongDeletion, CountOverflow,
    CapacityOverflow, Allocation, Invariant,
}
impl SublimeCms {
    pub fn new(config: Config) -> Result<Self, Error>;
    pub fn insert(&mut self, key: u64) -> Result<(), Error>;
    pub fn remove_known(&mut self, key: u64) -> Result<(), Error>;
    pub fn estimate(&self, key: u64) -> u64;
    pub fn total(&self) -> u64;
    pub fn width(&self) -> usize;
    pub fn config(&self) -> Config;
    pub fn clear(&mut self) -> Result<(), Error>;
    pub fn retune(&mut self) -> Result<(), Error>;
    pub fn stats(&self) -> Stats;
    pub fn validate(&self) -> Result<(), Error>;
}
```

- Config::default() 選 width=64、depth=3、seed=7、Sqrt{first:4096}、InsertOnly。width 為每列初始邏輯格數，≥16 且為 2 的冪。depth 1..=32；first 為第一個容量門檻，≥2。溢位或超過平台可表達的 layout 回 CapacityOverflow。seed=7 只求可重現。固定 mapping 適用可信資料，無抗對抗性承諾。
- 空結構所有估計為 0。insert 成功後 total 加一，查詢立即可見。estimate 回傳所有 row 目標格的原始最小值。合法歷史上必 ≥ 該 key 真實頻率，可能高於總流量，也可能對未出現 key 非零。禁止 clamp 到 N、飽和加法或將估值當成存在證明。total 只計成功新增扣掉有效刪除，絕不能從 row sum 取得。
- Turnstile 採 strict turnstile，呼叫者必須透過外部真值確定該 key 尚有存量。remove_known 不使用 Rust unsafe。InsertOnly 回 DeleteDisabled。N=0 或任一命中格為零回 Underflow。所有格正仍可能是碰撞，無法完整偵測誤刪。先前的誤刪使縮容算出負值時回 WrongDeletion，與當下的 key 無關；此後 N 停在縮容門檻，刪除都會失敗，新增與查詢照常，確定的恢復方法只有 clear。若前提違反，後續精度保證失效，仍須保持記憶體安全。最後一筆合法刪除恢復初始空狀態，包含初始寬、空歷史、釋放尾陣列及重新計數。
- 每個更新只處理一單位。每次回傳 Err 時既有 estimates、邏輯 counters、N、寬度與歷史不變，允許保留配置量變化。計數與 byte layout 全部 checked，禁止 wrapping，只有規定的雜湊位元運算例外。錯誤支援 Display、std::error::Error。retune 只改布局，任何 key 都應查得相同值。clear 清除資料、歷史、統計，保留 config。
- Stats 為快照，公開 total、width、depth、levels、stub_bits、counters_per_chunk、chunks、tail_chunks、active_bytes、history_bytes、scratch_bytes、retained_bytes、expansions、contractions、retunes、retune_skips。事件統計可飽和。bytes 以自身大小和配置 capacity 計，不能省略歷史與空閒槽。詳細 validate 做全域掃描，可在 release 呼叫，不能只回成功。
- 常態查詢、更新目標 O(depth)，固定 512-bit 塊上的位元操作為常數。擴縮、調校與清空會產生長尾延遲，公開文件需列最壞成本。首版不保證固定記憶體上限。使用固定預算時選 Fixed，仍須為 tails 留空間。
