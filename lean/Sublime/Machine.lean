import Sublime.History
/-! The dense sketch as a state machine, and its end-to-end guarantees.
Mirrors `insert`, `remove_known` and `clear` in `src/sketch.rs`. -/
namespace Sublime

inductive Op where
  | insert (key : Nat)
  | delete (key : Nat)

/-- One row together with the counters shared by all rows. -/
structure State where
  total : Nat
  /-- Insertions since the sketch was last empty. -/
  inserted : Nat
  row : Row

def State.empty (w0 : Nat) : State := ⟨0, 0, Row.empty w0⟩

def step (g : Growth) (w0 : Nat) (h : Nat → Nat) (s : State) : Op → State
  | .insert key =>
    let r := if capacity g s.row.level < s.total + 1 then s.row.lift w0 else s.row
    ⟨s.total + 1, s.inserted + 1, r.bump w0 (h key) 1⟩
  | .delete key =>
    if s.total ≤ 1 then State.empty w0
    else
      let r := s.row.bump w0 (h key) (-1)
      ⟨s.total - 1, s.inserted,
        if s.total - 1 < contractBelow g s.row.level then r.fold w0 else r⟩

/-- Streams are written newest first. -/
def run (g : Growth) (w0 : Nat) (h : Nat → Nat) : List Op → State
  | [] => State.empty w0
  | op :: ops => step g w0 h (run g w0 h ops) op

/-- True frequency. Meaningful for legal streams. -/
def freq (x : Nat) : List Op → Nat
  | [] => 0
  | .insert key :: ops => freq x ops + if key = x then 1 else 0
  | .delete key :: ops => freq x ops - if key = x then 1 else 0

/-- Strict turnstile: only keys that are present get deleted. -/
def LegalOps : List Op → Prop
  | [] => True
  | .insert _ :: ops => LegalOps ops
  | .delete key :: ops => 0 < freq key ops ∧ LegalOps ops

/-- The log explaining a reachable state. -/
structure Explains (w0 : Nat) (h : Nat → Nat) (s : State) (ops : List Op) (log : List Event) :
    Prop where
  shows : Shows w0 h s.row log
  legal : Legal log
  counts : ∀ x, count x log = freq x ops
  total : total log = s.total
  inserted : additions log = s.inserted

theorem contract_level {g : Growth} {j n : Nat} (h : n < contractBelow g j) : j ≠ 0 := by
  rintro rfl; rw [contract_zero] at h; omega

theorem reachable {g : Growth} {w0 : Nat} (pos : 0 < w0) (h : Nat → Nat) (ops : List Op)
    (legal : LegalOps ops) : ∃ log, Explains w0 h (run g w0 h ops) ops log := by
  induction ops with
  | nil => exact ⟨[], shows_empty w0 h, trivial, fun _ => rfl, rfl, rfl⟩
  | cons op ops ih =>
    cases op with
    | insert key =>
      obtain ⟨log, e⟩ := ih legal
      simp only [run]
      generalize run g w0 h ops = s at e
      have grown : Shows w0 h (if capacity g s.row.level < s.total + 1 then s.row.lift w0
          else s.row) log := by
        split
        · exact shows_lift pos e.shows
        · exact e.shows
      have shown := shows_bump grown true key
      refine ⟨_, shown, ⟨?_, e.legal⟩, ?_, ?_, ?_⟩
      · have := e.counts key; simp only [count, Event.delta, ite_true]; omega
      · intro x; have := e.counts x
        simp only [count, freq, Event.delta]; split <;> simp_all; omega
      · have := e.total; simp only [Sublime.total, step, Event.delta]; simp; omega
      · have := e.inserted; simp only [additions, step, ite_true]; omega
    | delete key =>
      obtain ⟨log, e⟩ := ih legal.2
      have present := legal.1
      simp only [run]
      generalize run g w0 h ops = s at e
      have one := e.counts key
      by_cases last : s.total ≤ 1
      · -- Deleting the final item: nothing else can be left.
        refine ⟨[], ?_, trivial, ?_, ?_, ?_⟩ <;> (try simp only [step, last, ite_true])
        · exact shows_empty w0 h
        · intro x
          have b := e.counts x
          have c := e.total
          have d := count_le_total (legal_filter (fun k => !(k == key)) e.legal) x
          have t := total_partition key log
          have f := count_filter (fun k => !(k == key)) x log
          simp only [others] at t
          show (0 : Int) = ((freq x ops - if key = x then 1 else 0 : Nat) : Int)
          by_cases hx : key = x
          · subst hx
            have := total_nonneg _ _ (Nat.le_refl _)
              (legal_filter (fun k => !(k == key)) e.legal)
            rw [ite_eq_left rfl]; omega
          · have : (!(x == key)) = true := by simp; omega
            rw [ite_eq_left this] at f
            rw [ite_eq_right hx]; omega
        · rfl
        · rfl
      · have shown := shows_bump e.shows false key
        have legal' : Legal (⟨false, key, s.row.level⟩ :: log) :=
          ⟨by simp only [count, Event.delta]; simp; omega, e.legal⟩
        have counts' : ∀ x, count x (⟨false, key, s.row.level⟩ :: log) =
            freq x (.delete key :: ops) := by
          intro x; have := e.counts x
          simp only [count, freq, Event.delta]
          by_cases hx : key = x
          · subst hx; simp; omega
          · simp [hx]; omega
        have total' : total (⟨false, key, s.row.level⟩ :: log) = (s.total - 1 : Nat) := by
          have := e.total; simp only [Sublime.total, Event.delta]; simp; omega
        have inserted' : additions (⟨false, key, s.row.level⟩ :: log) = s.inserted := by
          have := e.inserted; simp only [additions]; simp; omega
        simp only [step, last, ite_false]
        by_cases low : s.total - 1 < contractBelow g s.row.level
        · simp only [low, ite_true]
          exact ⟨_, shows_fold shown (contract_level low), legal_clamp _ _ legal',
            fun x => by rw [count_clamp]; exact counts' x, by rw [total_clamp]; exact total',
            by rw [additions_clamp]; exact inserted'⟩
        · simp only [low, ite_false]
          exact ⟨_, shown, legal', counts', total', inserted'⟩

/-! ## Guarantees for one row -/

/-- What a query reads from one row. -/
def readRow (w0 : Nat) (h : Nat → Nat) (s : State) (x : Nat) : Int :=
  rd s.row.live (h x % width w0 s.row.level)

theorem row_ge_true {g : Growth} {w0 : Nat} (pos : 0 < w0) (h : Nat → Nat) {ops : List Op}
    (legal : LegalOps ops) (x : Nat) : (freq x ops : Int) ≤ readRow w0 h (run g w0 h ops) x := by
  obtain ⟨log, e⟩ := reachable (g := g) pos h ops legal
  unfold readRow
  rw [Rep.cells e.shows _ (Nat.mod_lt _ (width_pos pos _)), ← e.counts x]
  exact log_one_sided w0 h (Rep.levels e.shows) e.legal (Rep.narrowing e.shows) x

/-- Live and frozen counters lie between zero and the number of insertions
of the epoch, so `u64` storage never wraps. -/
theorem counter_le_epoch_inserts {g : Growth} {w0 : Nat} (pos : 0 < w0) (h : Nat → Nat)
    {ops : List Op} (legal : LegalOps ops) :
    let s := run g w0 h ops
    (∀ i < width w0 s.row.level, 0 ≤ rd s.row.live i ∧ rd s.row.live i ≤ s.inserted) ∧
    (∀ (n : Nat) (hn : n < s.row.frozen.length), ∀ i < width w0 (s.row.level - 1 - n),
      0 ≤ rd s.row.frozen[n] i ∧ rd s.row.frozen[n] i ≤ s.inserted) := by
  obtain ⟨log, e⟩ := reachable (g := g) pos h ops legal
  have bounds : ∀ {j live fr log}, Rep w0 h j live fr log → Legal log →
      (∀ i < width w0 j, 0 ≤ rd live i ∧ rd live i ≤ additions log) := by
    intro j live fr log r legal i hi
    rw [r.cells i hi]
    exact ⟨denote_nonneg w0 h _ log (Nat.le_refl _) legal r.narrowing i,
      denote_le_additions w0 h log i⟩
  have more : ∀ a b : List Event, additions b ≤ additions (a ++ b) := by
    intro a b
    induction a with
    | nil => simp
    | cons x a ih => simp only [List.cons_append, additions]; omega
  have deep : ∀ {j live fr log}, Rep w0 h j live fr log → Legal log →
      ∀ (n : Nat) (hn : n < fr.length), ∀ i < width w0 (j - 1 - n),
        0 ≤ rd fr[n] i ∧ rd fr[n] i ≤ additions log := by
    intro j live fr log r
    induction r with
    | base => intro _ n hn; simp at hn
    | up below l c ih =>
      rename_i j live parent rest new old
      intro legal n hn i hi
      have m := more new old
      cases n with
      | zero =>
        have := bounds below (legal_suffix legal) i (by simpa using hi)
        simp only [List.getElem_cons_zero]; omega
      | succ n =>
        have := ih (legal_suffix legal) n (by simpa using hn) i
          (by rwa [show j + 1 - 1 - (n + 1) = j - 1 - n by omega] at hi)
        simp only [List.getElem_cons_succ]; omega
  intro s
  have ins : additions log = s.inserted := e.inserted
  rw [← ins]
  exact ⟨bounds e.shows e.legal, deep e.shows e.legal⟩

theorem reset_zero {g : Growth} {w0 : Nat} (h : Nat → Nat) {ops : List Op} {key : Nat}
    (last : (run g w0 h ops).total ≤ 1) :
    run g w0 h (.delete key :: ops) = State.empty w0 := by
  simp only [run, step, last, ite_true]

/-- While every event sits at the initial level, a cell holds the items whose
hash leads to it. -/
theorem denote_flat (w0 : Nat) (h : Nat → Nat) (i : Nat) {log : List Event}
    (flat : ∀ e ∈ log, e.level = 0) :
    denote w0 h log i = total (log.filter fun e => i % w0 == h e.key % w0) := by
  induction log with
  | nil => rfl
  | cons e log ih =>
    have rest := ih fun a ha => flat a (by simp [ha])
    have here := flat e (by simp)
    simp only [denote, contrib, here, width, Nat.pow_zero, Nat.mul_one, List.filter_cons, rest]
    by_cases hit : i % w0 = h e.key % w0 <;> simp [hit, total]

theorem total_split (p : Event → Bool) (log : List Event) :
    total log = total (log.filter p) + total (log.filter fun e => !p e) := by
  induction log with
  | nil => rfl
  | cons e log ih =>
    simp only [List.filter_cons]
    by_cases hp : p e = true <;> simp [hp, total, ih] <;> omega

/-- At the initial level, subtracting the final item leaves only zeros. This is
why `remove_last` need not clear the table. -/
theorem last_delete_zeroes {g : Growth} {w0 : Nat} (pos : 0 < w0) (h : Nat → Nat) {ops : List Op}
    {key : Nat} (legal : LegalOps (.delete key :: ops)) (last : (run g w0 h ops).total ≤ 1)
    (flat : (run g w0 h ops).row.level = 0) :
    (run g w0 h ops).row.bump w0 (h key) (-1) = Row.empty w0 := by
  obtain ⟨log, e⟩ := reachable (g := g) pos h ops legal.2
  have present := legal.1
  generalize run g w0 h ops = s at *
  have shown := shows_bump e.shows false key
  have levels : ∀ a ∈ (⟨false, key, s.row.level⟩ :: log : List Event), a.level = 0 := by
    intro a ha; have := Rep.levels shown a ha; simp only [Row.bump, flat] at this; omega
  have legal' : Legal (⟨false, key, s.row.level⟩ :: log) :=
    ⟨by have := e.counts key; simp only [count, Event.delta]; simp; omega, e.legal⟩
  have none : total (⟨false, key, s.row.level⟩ :: log) ≤ 0 := by
    have := e.total; simp only [Sublime.total, Event.delta]; simp; omega
  have zero : ∀ i, denote w0 h (⟨false, key, s.row.level⟩ :: log) i = 0 := by
    intro i
    have here := total_nonneg _ _ (Nat.le_refl _)
      (legal_filter (fun k => i % w0 == h k % w0) legal')
    have there := total_nonneg _ _ (Nat.le_refl _)
      (legal_filter (fun k => !(i % w0 == h k % w0)) legal')
    have split := total_split (fun e => i % w0 == h e.key % w0) (⟨false, key, s.row.level⟩ :: log)
    rw [denote_flat w0 h i levels]
    omega
  have frozen : s.row.frozen = [] := by
    have := Rep.frozen_length e.shows
    rw [flat] at this; exact List.eq_nil_of_length_eq_zero this
  have cells := Rep.cells shown
  simp only [Row.bump, flat, width, Nat.pow_zero, Nat.mul_one, Bool.false_eq_true, ite_false]
    at cells zero ⊢
  simp only [Row.empty, frozen, Row.mk.injEq, true_and, and_true]
  apply Array.ext
  · simp [tab]
  · intro i a b
    have hi : i < w0 := by simpa [tab] using a
    have v := cells i hi
    rw [zero i, rd_tab _ hi] at v
    simpa [tab] using v

theorem empty_reads_zero (w0 : Nat) (pos : 0 < w0) (h : Nat → Nat) (x : Nat) :
    readRow w0 h (State.empty w0) x = 0 := by
  unfold readRow State.empty Row.empty
  simp only [width, Nat.pow_zero, Nat.mul_one]
  exact rd_tab _ (Nat.mod_lt _ pos)

/-- One frozen parent per expansion that is still in effect. -/
theorem frozen_length (g : Growth) (w0 : Nat) (h : Nat → Nat) (ops : List Op) :
    (run g w0 h ops).row.frozen.length = (run g w0 h ops).row.level := by
  induction ops with
  | nil => rfl
  | cons op ops ih =>
    simp only [run]
    generalize run g w0 h ops = s at *
    cases op with
    | insert key => simp only [step]; split <;> simp [Row.bump, Row.lift, ih]
    | delete key =>
      simp only [step]
      split
      · rfl
      · split
        · cases hf : s.row.frozen <;> simp [Row.fold, Row.bump, hf] at * <;> omega
        · exact ih

/-- The level always fits the item count. -/
theorem level_ok {g : Growth} (hg : g.Valid) {w0 : Nat} (h : Nat → Nat) (ops : List Op)
    (bound : ∀ n, (run g w0 h (ops.drop n)).total < never) :
    LevelOk g (run g w0 h ops).row.level (run g w0 h ops).total := by
  induction ops with
  | nil => exact ⟨by simp [run, State.empty, Row.empty, contract_zero], by simp [run, State.empty]⟩
  | cons op ops ih =>
    have ok := ih fun n => by simpa using bound (n + 1)
    have fits := bound 1
    have fits' := bound 0
    have len := frozen_length g w0 h ops
    simp only [List.drop_succ_cons, List.drop_zero, run] at fits fits' ⊢
    generalize run g w0 h ops = s at *
    cases op with
    | insert key =>
      have := grow_threshold hg ok fits'
      simp only [levelAfterInsert] at this
      simp only [step, Row.bump]
      split <;> simp_all [Row.lift]
    | delete key =>
      have := shrink_hysteresis hg ok fits
      simp only [levelAfterDelete] at this
      simp only [step]
      split
      · exact ⟨by simp [State.empty, Row.empty, contract_zero], by simp [State.empty]⟩
      · by_cases low : s.total - 1 < contractBelow g s.row.level
        · simp only [low, ite_true] at this ⊢
          have deep := contract_level low
          have : (Row.fold w0 (s.row.bump w0 (h key) (-1))).level = s.row.level - 1 := by
            cases hf : s.row.frozen with
            | nil => rw [hf] at len; simp at len; omega
            | cons => simp [Row.fold, Row.bump, hf]
          rw [this]; assumption
        · simp only [low, ite_false] at this ⊢; exact this

/-! ## The whole sketch -/

/-- Count-Min over a non-empty family of row hashes. -/
def estimate (g : Growth) (w0 : Nat) (first : Nat → Nat) (rest : List (Nat → Nat))
    (ops : List Op) (x : Nat) : Int :=
  rest.foldl (fun m h => min m (readRow w0 h (run g w0 h ops) x)) (readRow w0 first (run g w0 first ops) x)

theorem estimate_ge_true {g : Growth} {w0 : Nat} (pos : 0 < w0) (first : Nat → Nat)
    (rest : List (Nat → Nat)) {ops : List Op} (legal : LegalOps ops) (x : Nat) :
    (freq x ops : Int) ≤ estimate g w0 first rest ops x := by
  have all : ∀ (rest : List (Nat → Nat)) (m : Int), (freq x ops : Int) ≤ m →
      (freq x ops : Int) ≤ rest.foldl (fun m h => min m (readRow w0 h (run g w0 h ops) x)) m := by
    intro rest
    induction rest with
    | nil => intro m hm; exact hm
    | cons h rest ih =>
      intro m hm
      have := row_ge_true (g := g) pos h legal x
      exact ih _ (by simp only; omega)
  exact all rest _ (row_ge_true pos first legal x)

/-- Every row goes through the same sizes, so sharing them is sound. -/
theorem rows_agree (g : Growth) (w0 : Nat) (h h' : Nat → Nat) (ops : List Op) :
    let a := run g w0 h ops
    let b := run g w0 h' ops
    a.total = b.total ∧ a.inserted = b.inserted ∧ a.row.level = b.row.level ∧
      a.row.frozen.length = b.row.frozen.length := by
  induction ops with
  | nil => simp [run]
  | cons op ops ih =>
    simp only [run] at *
    generalize run g w0 h ops = a at *
    generalize run g w0 h' ops = b at *
    obtain ⟨t, i, l, f⟩ := ih
    cases op with
    | insert key =>
      simp only [step, t, i, l]
      split <;> simp [Row.bump, Row.lift, l, f]
    | delete key =>
      simp only [step, t, i, l]
      split
      · simp
      · refine ⟨rfl, rfl, ?_⟩
        split
        · simp only [Row.bump, Row.fold]
          cases ha : a.row.frozen <;> cases hb : b.row.frozen <;> simp_all
        · simp [Row.bump, l, f]

/-! ## Insert-only operation -/

def stepInsertOnly (g : Growth) (w0 : Nat) (h : Nat → Nat) (s : State) (key : Nat) : State :=
  let next := step g w0 h s (.insert key)
  { next with row := { next.row with frozen := [] } }

def runInsertOnly (g : Growth) (w0 : Nat) (h : Nat → Nat) : List Nat → State
  | [] => State.empty w0
  | key :: keys => stepInsertOnly g w0 h (runInsertOnly g w0 h keys) key

theorem insert_only_history_empty (g : Growth) (w0 : Nat) (h : Nat → Nat) (keys : List Nat) :
    (runInsertOnly g w0 h keys).row.frozen = [] := by
  cases keys <;> rfl

/-- Dropping frozen levels is invisible as long as nothing is deleted. -/
theorem insert_only_live_eq (g : Growth) (w0 : Nat) (h : Nat → Nat) (keys : List Nat) :
    let a := runInsertOnly g w0 h keys
    let b := run g w0 h (keys.map .insert)
    a.total = b.total ∧ a.inserted = b.inserted ∧ a.row.level = b.row.level ∧
      a.row.live = b.row.live := by
  induction keys with
  | nil => simp [run, runInsertOnly]
  | cons key keys ih =>
    simp only [List.map_cons, run, runInsertOnly, stepInsertOnly] at *
    generalize runInsertOnly g w0 h keys = a at *
    generalize run g w0 h (keys.map .insert) = b at *
    obtain ⟨at', ai, al, ac, af⟩ := a
    obtain ⟨bt, bi, bl, bc, bf⟩ := b
    obtain ⟨t, i, l, c⟩ := ih
    simp only at t i l c
    subst t i l c
    simp only [step]
    split <;> refine ⟨trivial, trivial, rfl, ?_⟩ <;> rfl

end Sublime
