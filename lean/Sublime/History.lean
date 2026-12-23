import Sublime.Schedule
/-! One row of the dense specification and the event log that explains it.
Mirrors the transitions in `src/sketch.rs`; the key mapping is an arbitrary
function, no randomness is assumed. Logs are newest first. -/
namespace Sublime

/-! ## Rows -/

abbrev Cells := Array Int

def rd (a : Cells) (i : Nat) : Int := a.getD i 0
def tab (w : Nat) (f : Nat → Int) : Cells := Array.ofFn (n := w) fun i => f i.val

theorem rd_tab {w i : Nat} (f : Nat → Int) (h : i < w) : rd (tab w f) i = f i := by
  simp [rd, tab, Array.getD, h]

structure Row where
  level : Nat
  live : Cells
  /-- Frozen parents, most recent first. -/
  frozen : List Cells

def Row.empty (w0 : Nat) : Row := ⟨0, tab w0 fun _ => 0, []⟩

/-- Double the width; both descendants inherit the value. -/
def Row.lift (w0 : Nat) (r : Row) : Row :=
  ⟨r.level + 1, tab (width w0 (r.level + 1)) fun i => rd r.live (i % width w0 r.level),
    r.live :: r.frozen⟩

/-- Add `d` to the counter addressed by hash `x`. -/
def Row.bump (w0 : Nat) (r : Row) (x : Nat) (d : Int) : Row :=
  ⟨r.level, tab (width w0 r.level) fun i =>
    rd r.live i + if i = x % width w0 r.level then d else 0, r.frozen⟩

/-- Halve the width: add the descendants, subtract the shared parent. -/
def Row.fold (w0 : Nat) (r : Row) : Row :=
  match r.frozen with
  | [] => r
  | p :: rest =>
    ⟨r.level - 1, tab (width w0 (r.level - 1)) fun i =>
      rd r.live i + rd r.live (i + width w0 (r.level - 1)) - rd p i, rest⟩

/-! ## Event logs -/

/-- `level` is the narrowest level seen since the event was applied. -/
structure Event where
  add : Bool
  key : Nat
  level : Nat

def Event.delta (e : Event) : Int := if e.add then 1 else -1

def contrib (w0 : Nat) (h : Nat → Nat) (e : Event) (i : Nat) : Int :=
  if i % width w0 e.level = h e.key % width w0 e.level then e.delta else 0

/-- Value of cell `i` according to the log. -/
def denote (w0 : Nat) (h : Nat → Nat) : List Event → Nat → Int
  | [], _ => 0
  | e :: log, i => contrib w0 h e i + denote w0 h log i

def clamp (j : Nat) (log : List Event) : List Event :=
  log.map fun e => { e with level := min e.level j }

/-- Retained occurrences of key `x`. -/
def count (x : Nat) : List Event → Int
  | [] => 0
  | e :: log => (if e.key = x then e.delta else 0) + count x log

def total : List Event → Int
  | [] => 0
  | e :: log => e.delta + total log

def additions : List Event → Nat
  | [] => 0
  | e :: log => (if e.add then 1 else 0) + additions log

/-- No prefix of the stream deletes an absent key. -/
def Legal : List Event → Prop
  | [] => True
  | e :: log => 0 ≤ count e.key (e :: log) ∧ Legal log

/-- Older events have been narrowed at least as much as newer ones. -/
def Narrowing (log : List Event) : Prop := log.Pairwise fun new old => old.level ≤ new.level

theorem denote_append (w0 h) (a b : List Event) (i : Nat) :
    denote w0 h (a ++ b) i = denote w0 h a i + denote w0 h b i := by
  induction a with
  | nil => simp [denote]
  | cons e a ih => simp only [List.cons_append, denote, ih]; omega

theorem clamp_append (j : Nat) (a b : List Event) : clamp j (a ++ b) = clamp j a ++ clamp j b := by
  simp [clamp]

theorem clamp_id {j : Nat} {log : List Event} (h : ∀ e ∈ log, e.level ≤ j) : clamp j log = log := by
  induction log with
  | nil => rfl
  | cons e log ih =>
    have he := h e (by simp)
    simp only [clamp, List.map_cons, Nat.min_eq_left he]
    exact congrArg _ (ih fun x hx => h x (by simp [hx]))

theorem count_clamp (x j : Nat) (log : List Event) : count x (clamp j log) = count x log := by
  induction log with
  | nil => rfl
  | cons e log ih => simp only [clamp, List.map_cons, count, Event.delta] at *; rw [ih]

theorem total_clamp (j : Nat) (log : List Event) : total (clamp j log) = total log := by
  induction log with
  | nil => rfl
  | cons e log ih => simp only [clamp, List.map_cons, total, Event.delta] at *; rw [ih]

theorem additions_clamp (j : Nat) (log : List Event) :
    additions (clamp j log) = additions log := by
  induction log with
  | nil => rfl
  | cons e log ih => simp only [clamp, List.map_cons, additions] at *; rw [ih]

theorem legal_clamp (j : Nat) (log : List Event) (h : Legal log) : Legal (clamp j log) := by
  induction log with
  | nil => trivial
  | cons e log ih =>
    refine ⟨?_, ih h.2⟩
    have := count_clamp e.key j (e :: log)
    simp only [clamp, List.map_cons] at this ⊢
    rw [this]; exact h.1

theorem legal_suffix {a b : List Event} (h : Legal (a ++ b)) : Legal b := by
  induction a with
  | nil => exact h
  | cons e a ih => exact ih h.2

/-! ## Footprints under refinement -/

theorem covers_lift {w0 l j i x : Nat} (h : l ≤ j) :
    (i % width w0 j) % width w0 l = x % width w0 l ↔ i % width w0 l = x % width w0 l := by
  rw [Nat.mod_mod_of_dvd _ (width_dvd w0 h)]

theorem denote_mod (w0 h) {j : Nat} {log : List Event} (hl : ∀ e ∈ log, e.level ≤ j) (i : Nat) :
    denote w0 h log (i % width w0 j) = denote w0 h log i := by
  induction log with
  | nil => rfl
  | cons e log ih =>
    simp only [denote, contrib, covers_lift (hl e (by simp))]
    rw [ih fun x hx => hl x (by simp [hx])]

theorem denote_shift (w0 h) {j : Nat} {log : List Event} (hl : ∀ e ∈ log, e.level ≤ j) (i : Nat) :
    denote w0 h log (i + width w0 j) = denote w0 h log i := by
  rw [← denote_mod w0 h hl, Nat.add_mod_right, denote_mod w0 h hl]

/-- After an expansion each new event reaches exactly one descendant. -/
theorem descendants_split {w i x : Nat} (hi : i < w) (d : Int) :
    (if i % (2 * w) = x % (2 * w) then d else 0) +
      (if (i + w) % (2 * w) = x % (2 * w) then d else 0) =
    if i % w = x % w then d else 0 := by
  have hw : 0 < w := by omega
  have a : x % (2 * w) % w = x % w := Nat.mod_mod_of_dvd x ⟨2, Nat.mul_comm 2 w⟩
  have lt := Nat.mod_lt x (show 0 < 2 * w by omega)
  rw [Nat.mod_eq_of_lt (show i < 2 * w by omega), Nat.mod_eq_of_lt (show i + w < 2 * w by omega),
    Nat.mod_eq_of_lt hi, ← a]
  generalize x % (2 * w) = y at lt
  have low : y % w = if y < w then y else y - w := by
    split
    · exact Nat.mod_eq_of_lt (by omega)
    · rw [Nat.mod_eq_sub_mod (by omega), Nat.mod_eq_of_lt (by omega)]
  rw [low]
  split <;> split <;> split <;> (try split) <;> omega

theorem denote_merge (w0 h) {j : Nat} {log : List Event} (hl : ∀ e ∈ log, e.level = j + 1)
    {i : Nat} (hi : i < width w0 j) :
    denote w0 h log i + denote w0 h log (i + width w0 j) = denote w0 h (clamp j log) i := by
  induction log with
  | nil => rfl
  | cons e log ih =>
    have he := hl e (by simp)
    have := ih fun x hx => hl x (by simp [hx])
    have split := descendants_split (x := h e.key) hi e.delta
    simp only [clamp, List.map_cons, denote, contrib, he, width_succ, Event.delta,
      Nat.min_eq_right (Nat.le_succ j)] at *
    omega

/-! ## The representation invariant -/

/-- `live` shows the whole log and each frozen parent shows the part of the
log that preceded its expansion. -/
inductive Rep (w0 : Nat) (h : Nat → Nat) : Nat → Cells → List Cells → List Event → Prop
  | base {live log} (cells : ∀ i < width w0 0, rd live i = denote w0 h log i)
      (levels : ∀ e ∈ log, e.level = 0) : Rep w0 h 0 live [] log
  | up {j live parent rest new old} (below : Rep w0 h j parent rest old)
      (levels : ∀ e ∈ new, e.level = j + 1)
      (cells : ∀ i < width w0 (j + 1), rd live i = denote w0 h (new ++ old) i) :
      Rep w0 h (j + 1) live (parent :: rest) (new ++ old)

theorem Rep.cells {w0 h j live fr log} (r : Rep w0 h j live fr log) :
    ∀ i < width w0 j, rd live i = denote w0 h log i := by
  cases r <;> assumption

theorem Rep.levels {w0 h j live fr log} (r : Rep w0 h j live fr log) :
    ∀ e ∈ log, e.level ≤ j := by
  induction r with
  | base _ l => intro e he; have := l e he; omega
  | up _ l _ ih =>
    intro e he
    rcases List.mem_append.mp he with h | h
    · have := l e h; omega
    · have := ih e h; omega

theorem Rep.narrowing {w0 h j live fr log} (r : Rep w0 h j live fr log) : Narrowing log := by
  induction r with
  | base _ l =>
    exact List.pairwise_of_forall_mem_list fun a ha b hb => by have := l a ha; have := l b hb; omega
  | up below l _ ih =>
    refine List.pairwise_append.mpr ⟨?_, ih, ?_⟩
    · exact List.pairwise_of_forall_mem_list fun a ha b hb => by
        have := l a ha; have := l b hb; omega
    · intro a ha b hb; have := l a ha; have := below.levels b hb; omega

theorem Rep.frozen_length {w0 h j live fr log} (r : Rep w0 h j live fr log) : fr.length = j := by
  induction r with
  | base => rfl
  | up _ _ _ ih => simp [ih]

def Shows (w0 : Nat) (h : Nat → Nat) (r : Row) (log : List Event) : Prop :=
  Rep w0 h r.level r.live r.frozen log

theorem shows_empty (w0 h) : Shows w0 h (Row.empty w0) [] :=
  .base (fun i hi => by simp only [width, Nat.pow_zero, Nat.mul_one] at hi; exact rd_tab _ hi)
    (by simp)

theorem shows_lift {w0 h r log} (pos : 0 < w0) (s : Shows w0 h r log) :
    Shows w0 h (r.lift w0) log := by
  have := Rep.up (new := []) s (by simp) (live := (r.lift w0).live) (by
    intro i hi
    simp only [Row.lift, List.nil_append]
    rw [rd_tab _ hi, Rep.cells s _ (Nat.mod_lt _ (width_pos pos _)), denote_mod w0 h (Rep.levels s)])
  exact this

theorem shows_bump {w0 h r log} (s : Shows w0 h r log) (add : Bool) (key : Nat) :
    Shows w0 h (r.bump w0 (h key) (if add then 1 else -1)) (⟨add, key, r.level⟩ :: log) := by
  have value : ∀ i < width w0 r.level,
      rd (r.bump w0 (h key) (if add then 1 else -1)).live i =
        denote w0 h (⟨add, key, r.level⟩ :: log) i := by
    intro i hi
    simp only [Row.bump]
    rw [rd_tab _ hi, Rep.cells s i hi]
    simp only [denote, contrib, Event.delta, Nat.mod_eq_of_lt hi]
    omega
  unfold Shows at *
  obtain ⟨j, live, fr⟩ := r
  cases s with
  | base c l => exact .base value (by intro e he; simp at he; rcases he with rfl | he; rfl; exact l e he)
  | up below l c =>
    exact .up (new := ⟨add, key, _⟩ :: _) below
      (by intro e he; simp at he; rcases he with rfl | he; rfl; exact l e he) value

/-- Subtracting the frozen parent recovers the narrower table, for any
interleaving of deeper expansions and contractions. -/
theorem frozen_projection {w0 h j live parent rest log}
    (s : Rep w0 h (j + 1) live (parent :: rest) log) {i : Nat} (hi : i < width w0 j) :
    rd live i + rd live (i + width w0 j) - rd parent i = denote w0 h (clamp j log) i := by
  cases s with
  | up below l c =>
    have old := below.levels
    rw [c i (by rw [width_succ]; omega), c _ (by rw [width_succ]; omega), below.cells i hi,
      clamp_append, denote_append, denote_append, denote_append, clamp_id old,
      denote_shift w0 h old, ← denote_merge w0 h l hi]
    omega

theorem shows_fold {w0 h r log} (s : Shows w0 h r log) (deep : r.level ≠ 0) :
    Shows w0 h (r.fold w0) (clamp (r.level - 1) log) := by
  unfold Shows at *
  obtain ⟨j, live, fr⟩ := r
  cases s with
  | base => exact absurd rfl deep
  | up below l c =>
    rename_i j parent rest new old
    have value := fun i (hi : i < width w0 j) => frozen_projection (.up below l c) hi
    simp only [Row.fold, Nat.add_one_sub_one] at *
    have cells : ∀ i < width w0 j, rd (tab (width w0 j) fun i =>
        rd live i + rd live (i + width w0 j) - rd parent i) i =
          denote w0 h (clamp j (new ++ old)) i := fun i hi => by rw [rd_tab _ hi]; exact value i hi
    have fresh : ∀ e ∈ clamp j new, e.level = j := by
      intro e he
      simp only [clamp, List.mem_map] at he
      obtain ⟨a, ha, rfl⟩ := he
      have := l a ha; simp only; omega
    rw [clamp_append, clamp_id below.levels] at cells ⊢
    cases below with
    | base c' l' =>
      refine .base cells ?_
      intro e he
      rcases List.mem_append.mp he with h | h
      · exact fresh e h
      · exact l' e h
    | up below' l' c' =>
      rw [← List.append_assoc] at cells ⊢
      refine .up below' ?_ cells
      intro e he
      rcases List.mem_append.mp he with h | h
      · exact fresh e h
      · exact l' e h

/-! ## One-sidedness -/

def only (x : Nat) (log : List Event) : List Event := log.filter fun e => e.key == x
def others (x : Nat) (log : List Event) : List Event := log.filter fun e => !(e.key == x)

theorem denote_partition (w0 h) (x : Nat) (log : List Event) (i : Nat) :
    denote w0 h log i = denote w0 h (only x log) i + denote w0 h (others x log) i := by
  induction log with
  | nil => rfl
  | cons e log ih =>
    simp only [only, others, List.filter_cons] at *
    by_cases hx : e.key = x <;> simp [hx, denote, ih] <;> omega

theorem total_partition (x : Nat) (log : List Event) :
    total log = count x log + total (others x log) := by
  induction log with
  | nil => rfl
  | cons e log ih =>
    simp only [others, List.filter_cons] at *
    by_cases hx : e.key = x <;> simp [hx, total, count, ih] <;> omega

theorem count_filter (p : Nat → Bool) (x : Nat) (log : List Event) :
    count x (log.filter fun e => p e.key) = if p x then count x log else 0 := by
  induction log with
  | nil => simp [count]
  | cons e log ih =>
    rw [List.filter_cons]
    by_cases hp : p e.key = true
    · rw [ite_eq_left hp]
      simp only [count]
      rw [ih]
      by_cases hx : e.key = x
      · subst hx; simp [hp]
      · by_cases hq : p x = true <;> simp [hx, hq]
    · rw [ite_eq_right hp, ih]
      simp only [count]
      by_cases hx : e.key = x
      · subst hx; simp [hp]
      · simp [hx]

theorem legal_filter (p : Nat → Bool) {log : List Event} (h : Legal log) :
    Legal (log.filter fun e => p e.key) := by
  induction log with
  | nil => trivial
  | cons e log ih =>
    by_cases hp : p e.key
    · have eq := count_filter p e.key (e :: log)
      simp only [List.filter_cons, hp, ite_true] at eq ⊢
      exact ⟨by rw [eq]; exact h.1, ih h.2⟩
    · simp only [List.filter_cons, hp]; exact ih h.2

/-- For one key, a cell sees exactly the events up to some moment, so its
share equals the true count at that moment. -/
theorem single_key_nonneg (w0 h) (x : Nat) {log : List Event} (key : ∀ e ∈ log, e.key = x)
    (legal : Legal log) (narrow : Narrowing log) (i : Nat) : 0 ≤ denote w0 h log i := by
  induction log with
  | nil => simp [denote]
  | cons e log ih =>
    have kx := key e (by simp)
    have rest := ih (fun a ha => key a (by simp [ha])) legal.2 (List.pairwise_cons.mp narrow).2
    by_cases cov : i % width w0 e.level = h e.key % width w0 e.level
    · have all : ∀ (l : List Event), (∀ a ∈ l, a.key = x ∧ a.level ≤ e.level) →
          denote w0 h l i = count x l := by
        intro l hl
        induction l with
        | nil => rfl
        | cons a l ih =>
          have ha := hl a (by simp)
          have c : i % width w0 a.level = h a.key % width w0 a.level := by
            rw [ha.1, ← kx, ← Nat.mod_mod_of_dvd i (width_dvd w0 ha.2), cov,
              Nat.mod_mod_of_dvd _ (width_dvd w0 ha.2)]
          simp only [denote, contrib, c, count, ha.1, ite_true]
          rw [ih fun b hb => hl b (by simp [hb])]
      rw [all (e :: log) (by
        intro a ha
        refine ⟨key a ha, ?_⟩
        rcases List.mem_cons.mp ha with rfl | ha
        · exact Nat.le_refl _
        · exact (List.pairwise_cons.mp narrow).1 a ha), ← kx]
      exact legal.1
    · simp only [denote, contrib, cov, ite_false]; omega

theorem others_shorter (e : Event) (log : List Event) :
    (others e.key (e :: log)).length ≤ log.length := by
  simp only [others, List.filter_cons, beq_self_eq_true, Bool.not_true]
  exact List.length_filter_le _ _

theorem only_key (x : Nat) (log : List Event) : ∀ e ∈ only x log, e.key = x := by
  intro e he; simpa using (List.mem_filter.mp he).2

theorem denote_nonneg (w0 h) : ∀ (n : Nat) (log : List Event), log.length ≤ n → Legal log →
    Narrowing log → ∀ i, 0 ≤ denote w0 h log i := by
  intro n
  induction n with
  | zero => intro log len _ _ i; cases log <;> simp_all [denote]
  | succ n ih =>
    intro log len legal narrow i
    cases log with
    | nil => simp [denote]
    | cons e log =>
      have a := single_key_nonneg w0 h e.key (only_key e.key (e :: log))
        (legal_filter (· == e.key) legal) (narrow.filter _) i
      have b := ih (others e.key (e :: log))
        (Nat.le_trans (others_shorter e log) (by simpa using len))
        (legal_filter (fun k => !(k == e.key)) legal) (narrow.filter _) i
      rw [denote_partition w0 h e.key]
      simp only [only, others] at *
      omega

theorem total_nonneg : ∀ (n : Nat) (log : List Event), log.length ≤ n → Legal log →
    0 ≤ total log := by
  intro n
  induction n with
  | zero => intro log len _; cases log <;> simp_all [total]
  | succ n ih =>
    intro log len legal
    cases log with
    | nil => simp [total]
    | cons e log =>
      have b := ih (others e.key (e :: log))
        (Nat.le_trans (others_shorter e log) (by simpa using len))
        (legal_filter (fun k => !(k == e.key)) legal)
      rw [total_partition e.key]
      have := legal.1
      omega

theorem count_le_total {log : List Event} (legal : Legal log) (x : Nat) :
    count x log ≤ total log := by
  have := total_nonneg _ (others x log) (Nat.le_refl _) (legal_filter (fun k => !(k == x)) legal)
  rw [total_partition x]; omega

/-- The addressed cell dominates the true count. -/
theorem log_one_sided (w0 h) {j : Nat} {log : List Event} (levels : ∀ e ∈ log, e.level ≤ j)
    (legal : Legal log) (narrow : Narrowing log) (x : Nat) :
    count x log ≤ denote w0 h log (h x % width w0 j) := by
  have rest := denote_nonneg w0 h _ (others x log) (Nat.le_refl _)
    (legal_filter (fun k => !(k == x)) legal) (narrow.filter _) (h x % width w0 j)
  have own : ∀ l : List Event, (∀ e ∈ l, e.level ≤ j) →
      denote w0 h (only x l) (h x % width w0 j) = count x l := by
    intro l hl
    induction l with
    | nil => rfl
    | cons e l ih =>
      have := ih fun a ha => hl a (by simp [ha])
      simp only [only, List.filter_cons] at *
      by_cases hx : e.key = x
      · have c := (covers_lift (w0 := w0) (i := h x) (x := h x) (hl e (by simp))).mpr rfl
        simp [hx, denote, contrib, count, c, this]
      · simp [hx, count, this]
  rw [denote_partition w0 h x, own log levels]; omega

theorem denote_le_additions (w0 h) (log : List Event) (i : Nat) :
    denote w0 h log i ≤ additions log := by
  induction log with
  | nil => simp [denote, additions]
  | cons e log ih =>
    simp only [denote, contrib, additions, Event.delta]
    cases e.add <;> simp <;> split <;> omega

end Sublime
