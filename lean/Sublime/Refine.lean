import Sublime.Packed
/-! The packed machine refines the dense one, whatever layouts, tails and
retunings are chosen along the way. -/
namespace Sublime

/-- One row of a level: chunk `q` holds slots `q*c .. q*c + c - 1`. -/
structure Level where
  layout : Layout
  chunk : Nat → Stored

def Level.denote (v : Level) (slot : Nat) : Nat :=
  (v.chunk (slot / v.layout.counters)).read v.layout (slot % v.layout.counters)

/-- Decisions left to the implementation. -/
structure Choice where
  layout : Layout
  spill : Nat → Bool
  ids : Nat → Nat
  retune : Bool

/-- Pack `w` counters. Unused counters of the last chunk are zero. -/
def Level.build (ch : Choice) (w : Nat) (f : Nat → Nat) : Level :=
  ⟨ch.layout, fun q => store ch.layout (ch.spill q) (ch.ids q) fun i =>
    if q * ch.layout.counters + i < w then f (q * ch.layout.counters + i) else 0⟩

theorem denote_build (ch : Choice) (w : Nat) (f : Nat → Nat) (slot : Nat) :
    (Level.build ch w f).denote slot = if slot < w then f slot else 0 := by
  have := Nat.div_add_mod' slot ch.layout.counters
  simp only [Level.denote, Level.build]
  rw [inline_tail_equiv _ _ _ _ (Nat.mod_lt _ ch.layout.counters_pos), this]

/-- Changing the layout keeps every counter. -/
theorem migrate_eq (ch : Choice) (w : Nat) (v : Level) {slot : Nat} (h : slot < w) :
    (Level.build ch w v.denote).denote slot = v.denote slot := by
  rw [denote_build, ite_eq_left h]

/-- Rebuild one chunk with a new value in one place. -/
def Level.set (ch : Choice) (v : Level) (slot x : Nat) : Level :=
  let q := slot / v.layout.counters
  ⟨v.layout, fun p => if p = q then
      store v.layout (ch.spill q) (ch.ids q) fun i =>
        if i = slot % v.layout.counters then x else (v.chunk q).read v.layout i
    else v.chunk p⟩

theorem denote_set (ch : Choice) (v : Level) (slot x at' : Nat) :
    (v.set ch slot x).denote at' = if at' = slot then x else v.denote at' := by
  have a := Nat.div_add_mod' slot v.layout.counters
  have b := Nat.div_add_mod' at' v.layout.counters
  simp only [Level.denote, Level.set]
  by_cases q : at' / v.layout.counters = slot / v.layout.counters
  · rw [ite_eq_left q, inline_tail_equiv _ _ _ _ (Nat.mod_lt _ v.layout.counters_pos)]
    by_cases r : at' % v.layout.counters = slot % v.layout.counters
    · have : at' = slot := by rw [← a, ← b, q, r]
      rw [ite_eq_left r, ite_eq_left this]
    · have : at' ≠ slot := fun e => r (by rw [e])
      rw [ite_eq_right r, ite_eq_right this, q]
  · have : at' ≠ slot := fun e => q (by rw [e])
    rw [ite_eq_right q, ite_eq_right this]

/-! ## Rows -/

structure PRow where
  level : Nat
  live : Level
  frozen : List Level

def PRow.lift (ch : Choice) (w0 : Nat) (r : PRow) : PRow :=
  ⟨r.level + 1, .build ch (width w0 (r.level + 1)) fun i => r.live.denote (i % width w0 r.level),
    r.live :: r.frozen⟩

def PRow.bump (ch : Choice) (w0 : Nat) (r : PRow) (x : Nat) (up : Bool) : PRow :=
  let slot := x % width w0 r.level
  let old := r.live.denote slot
  ⟨r.level, r.live.set ch slot (if up then old + 1 else old - 1), r.frozen⟩

def PRow.fold (ch : Choice) (w0 : Nat) (r : PRow) : PRow :=
  match r.frozen with
  | [] => r
  | p :: rest =>
    ⟨r.level - 1, .build ch (width w0 (r.level - 1)) fun i =>
      r.live.denote i + r.live.denote (i + width w0 (r.level - 1)) - p.denote i, rest⟩

def PRow.retune (ch : Choice) (w0 : Nat) (r : PRow) : PRow :=
  ⟨r.level, .build ch (width w0 r.level) r.live.denote, r.frozen⟩

def Same (w : Nat) (v : Level) (a : Cells) : Prop := ∀ i < w, (v.denote i : Int) = rd a i

def SameFrozen (w0 : Nat) : Nat → List Level → List Cells → Prop
  | 0, [], [] => True
  | j + 1, v :: vs, a :: as => Same (width w0 j) v a ∧ SameFrozen w0 j vs as
  | _, _, _ => False

structure Refines (w0 : Nat) (p : PRow) (r : Row) : Prop where
  level : p.level = r.level
  live : Same (width w0 r.level) p.live r.live
  frozen : SameFrozen w0 r.level p.frozen r.frozen

/-- Retuning is invisible, for the live level and for every projection. -/
theorem retune_observational_eq {w0 : Nat} {p : PRow} {r : Row} (ch : Choice)
    (h : Refines w0 p r) : Refines w0 (p.retune ch w0) r ∧
      ∀ i < width w0 r.level, (p.retune ch w0).live.denote i = p.live.denote i := by
  have same : ∀ i < width w0 r.level, (p.retune ch w0).live.denote i = p.live.denote i := by
    intro i hi; exact migrate_eq ch _ _ (by rw [h.level]; exact hi)
  exact ⟨⟨h.level, fun i hi => by rw [same i hi]; exact h.live i hi, h.frozen⟩, same⟩

theorem refines_lift {w0 : Nat} (pos : 0 < w0) {p : PRow} {r : Row} (ch : Choice)
    (h : Refines w0 p r) : Refines w0 (p.lift ch w0) (r.lift w0) := by
  refine ⟨by simp [PRow.lift, Row.lift, h.level], ?_, ?_⟩
  · intro i hi
    simp only [PRow.lift, Row.lift] at hi ⊢
    rw [denote_build, h.level, ite_eq_left hi, rd_tab _ hi]
    exact h.live _ (Nat.mod_lt _ (width_pos pos _))
  · exact ⟨h.live, h.frozen⟩

theorem refines_bump {w0 : Nat} {p : PRow} {r : Row} (ch : Choice) (x : Nat)
    (up : Bool) (h : Refines w0 p r)
    (safe : up = false → 0 < rd r.live (x % width w0 r.level)) :
    Refines w0 (p.bump ch w0 x up) (r.bump w0 x (if up then 1 else -1)) := by
  refine ⟨h.level, ?_, h.frozen⟩
  intro i hi
  simp only [Row.bump] at hi ⊢
  simp only [PRow.bump, denote_set, h.level]
  rw [rd_tab _ hi]
  have here := h.live i hi
  by_cases e : i = x % width w0 r.level
  · subst e
    simp only [ite_true]
    cases up with
    | true => simp; omega
    | false => have := safe rfl; simp; omega
  · simp only [e, ite_false]; omega

theorem refines_fold {w0 : Nat} {p : PRow} {r : Row} (ch : Choice) (h : Refines w0 p r)
    (deep : r.level ≠ 0) (nonneg : ∀ i < width w0 (r.level - 1), 0 ≤ rd (r.fold w0).live i) :
    Refines w0 (p.fold ch w0) (r.fold w0) := by
  obtain ⟨lp, live, fp⟩ := p
  obtain ⟨lr, cells, fr⟩ := r
  obtain ⟨hl, hv, hf⟩ := h
  simp only at hl hv hf deep
  subst hl
  match lp, fp, fr, hf with
  | 0, _, _, _ => exact absurd rfl deep
  | j + 1, [], [], hf => exact absurd hf (by simp [SameFrozen])
  | j + 1, [], _ :: _, hf => exact absurd hf (by simp [SameFrozen])
  | j + 1, _ :: _, [], hf => exact absurd hf (by simp [SameFrozen])
  | j + 1, v :: vs, a :: as, hf =>
    simp only [Row.fold, PRow.fold, Nat.add_one_sub_one] at nonneg ⊢
    refine ⟨rfl, ?_, hf.2⟩
    intro i hi
    have pos := nonneg i hi
    simp only at hi ⊢
    rw [rd_tab _ hi] at pos ⊢
    rw [denote_build, ite_eq_left hi]
    have x := hv i (by rw [width_succ]; omega)
    have y := hv (i + width w0 j) (by rw [width_succ]; omega)
    have z := hf.1 i hi
    omega

/-! ## The packed machine -/

structure PState where
  total : Nat
  inserted : Nat
  row : PRow

def PState.empty (ch : Choice) (w0 : Nat) : PState := ⟨0, 0, ⟨0, .build ch w0 fun _ => 0, []⟩⟩

def pstep (g : Growth) (w0 : Nat) (h : Nat → Nat) (ch : Choice) (s : PState) (op : Op) : PState :=
  let next := match op with
    | .insert key =>
      let r := if capacity g s.row.level < s.total + 1 then s.row.lift ch w0 else s.row
      ⟨s.total + 1, s.inserted + 1, r.bump ch w0 (h key) true⟩
    | .delete key =>
      if s.total ≤ 1 then PState.empty ch w0
      else
        let r := s.row.bump ch w0 (h key) false
        ⟨s.total - 1, s.inserted,
          if s.total - 1 < contractBelow g s.row.level then r.fold ch w0 else r⟩
  if ch.retune then { next with row := next.row.retune ch w0 } else next

def prun (g : Growth) (w0 : Nat) (h : Nat → Nat) (init : Choice) : List (Op × Choice) → PState
  | [] => PState.empty init w0
  | (op, ch) :: ops => pstep g w0 h ch (prun g w0 h init ops) op

structure PRefines (w0 : Nat) (p : PState) (s : State) : Prop where
  total : p.total = s.total
  inserted : p.inserted = s.inserted
  row : Refines w0 p.row s.row

theorem refines_empty (ch : Choice) (w0 : Nat) :
    PRefines w0 (PState.empty ch w0) (State.empty w0) := by
  refine ⟨rfl, rfl, rfl, ?_, trivial⟩
  intro i hi
  have hi : i < w0 := by simpa [State.empty, Row.empty, width] using hi
  simp only [PState.empty, State.empty, Row.empty]
  rw [denote_build, rd_tab _ hi, ite_eq_left hi]; rfl

/-- One operation of the packed machine matches one of the dense machine. -/
theorem packed_step_refines {g : Growth} {w0 : Nat} (pos : 0 < w0) (h : Nat → Nat)
    {ops : List Op} {op : Op} (legal : LegalOps (op :: ops)) {p : PState} (ch : Choice)
    (r : PRefines w0 p (run g w0 h ops)) :
    PRefines w0 (pstep g w0 h ch p op) (run g w0 h (op :: ops)) := by
  suffices core : PRefines w0 (pstep g w0 h { ch with retune := false } p op)
      (run g w0 h (op :: ops)) by
    by_cases t : ch.retune = true
    · have : pstep g w0 h ch p op =
          { pstep g w0 h { ch with retune := false } p op with
            row := (pstep g w0 h { ch with retune := false } p op).row.retune ch w0 } := by
        simp only [pstep, t, ite_true]; rfl
      rw [this]
      exact ⟨core.total, core.inserted, (retune_observational_eq ch core.row).1⟩
    · have : pstep g w0 h ch p op = pstep g w0 h { ch with retune := false } p op := by
        simp only [pstep, t]; rfl
      rw [this]; exact core
  have next := (counter_le_epoch_inserts (g := g) pos h legal).1
  cases op with
  | insert key =>
    simp only [run, step, pstep, r.total, r.inserted, r.row.level, Bool.false_eq_true, ite_false]
    refine ⟨rfl, rfl, ?_⟩
    split
    · exact refines_bump _ _ true (refines_lift pos _ r.row) (by simp)
    · exact refines_bump _ _ true r.row (by simp)
  | delete key =>
    have positive : 0 < readRow w0 h (run g w0 h ops) key := by
      have := row_ge_true (g := g) pos h legal.2 key
      have := legal.1
      omega
    simp only [run] at next ⊢
    generalize run g w0 h ops = s at *
    simp only [step, pstep, r.total, r.inserted, r.row.level, Bool.false_eq_true, ite_false] at next ⊢
    by_cases last : s.total ≤ 1
    · simp only [last, ite_true]; exact refines_empty _ _
    · simp only [last, ite_false] at next ⊢
      have bumped := refines_bump { ch with retune := false } (h key) false r.row
        (fun _ => positive)
      refine ⟨rfl, rfl, ?_⟩
      by_cases low : s.total - 1 < contractBelow g s.row.level
      · simp only [low, ite_true] at next ⊢
        refine refines_fold _ bumped (contract_level low) ?_
        intro i hi
        refine (next i ?_).1
        have : (Row.fold w0 (s.row.bump w0 (h key) (-1))).level = s.row.level - 1 := by
          have deep := contract_level low
          have f := r.row.frozen
          cases hf : s.row.frozen with
          | nil =>
            cases hl : s.row.level with
            | zero => exact absurd hl deep
            | succ j => rw [hf, hl] at f; cases hp : p.row.frozen <;> simp [hp, SameFrozen] at f
          | cons => simp [Row.fold, Row.bump, hf]
        rw [this]; exact hi
      · simp only [low, ite_false]; exact bumped

theorem packed_run_refines {g : Growth} {w0 : Nat} (pos : 0 < w0) (h : Nat → Nat) (init : Choice)
    (ops : List (Op × Choice)) (legal : LegalOps (ops.map (·.1))) :
    PRefines w0 (prun g w0 h init ops) (run g w0 h (ops.map (·.1))) := by
  induction ops with
  | nil => exact refines_empty init w0
  | cons o ops ih =>
    obtain ⟨op, ch⟩ := o
    have before : LegalOps (ops.map (·.1)) := by
      cases op with
      | insert => exact legal
      | delete => exact legal.2
    exact packed_step_refines pos h legal ch (ih before)

/-- A query of packed storage never undercounts. -/
theorem packed_ge_true {g : Growth} {w0 : Nat} (pos : 0 < w0) (h : Nat → Nat) (init : Choice)
    (ops : List (Op × Choice)) (legal : LegalOps (ops.map (·.1))) (x : Nat) :
    let p := prun g w0 h init ops
    freq x (ops.map (·.1)) ≤ p.row.live.denote (h x % width w0 p.row.level) := by
  intro p
  have r := packed_run_refines (g := g) pos h init ops legal
  have t := row_ge_true (g := g) pos h legal x
  have e := r.row.live (h x % width w0 (run g w0 h (ops.map (·.1))).row.level)
    (Nat.mod_lt _ (width_pos pos _))
  simp only [readRow] at t
  rw [r.row.level]
  show freq x (ops.map (·.1)) ≤ (prun g w0 h init ops).row.live.denote _
  omega

/-! ## Failure atomicity -/

/-- Update all rows in two phases: plan every change, then apply. -/
def updateRows {α δ : Type} (plan : α → Option δ) (apply : α → δ → α) (rows : List α) :
    List α × Bool :=
  match rows.mapM plan with
  | none => (rows, false)
  | some changes => (rows.zipWith apply changes, true)

/-- A row whose plan fails keeps every row unchanged. -/
theorem error_preserves_state {α δ : Type} (plan : α → Option δ) (apply : α → δ → α)
    (rows : List α) (failed : (updateRows plan apply rows).2 = false) :
    (updateRows plan apply rows).1 = rows := by
  unfold updateRows at *
  cases h : rows.mapM plan with
  | none => rfl
  | some changes => rw [h] at failed; simp at failed

end Sublime
