//! Original typed CPU reference effect graph. No authored shader/effect code.
use crate::{
    Error, Extent, GradeError, ImageGrade, MixError, blur::blur_rgba_into_workspace, mix_rgba,
};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    Source,
    Node(u64),
}
#[derive(Clone, Copy, Debug)]
pub enum Operation {
    Grade {
        input: Input,
        grade: ImageGrade,
    },
    Blur {
        input: Input,
        radius: u32,
    },
    Opacity {
        input: Input,
        opacity: u8,
    },
    Mix {
        from: Input,
        to: Input,
        incoming_permille: u16,
    },
}
#[derive(Clone, Copy, Debug)]
pub struct Node {
    pub id: u64,
    pub operation: Operation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EffectError {
    Budget,
    DuplicateId,
    MissingOrForwardInput,
    InvalidMixWeight,
    FrameLength,
    AllocationFailed,
    Blur(Error),
    Grade(GradeError),
    Mix(MixError),
}
impl std::fmt::Display for EffectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for EffectError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ref {
    Source,
    Node(usize),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Read {
    Source,
    Slot(usize),
}
#[derive(Clone, Copy, Debug)]
pub(crate) enum Kind {
    Grade(ImageGrade),
    Blur(u32),
    Opacity(u8),
    Mix(u16),
}
#[derive(Clone, Copy, Debug)]
struct Pending {
    a: Ref,
    b: Option<Ref>,
    kind: Kind,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Pass {
    pub(crate) a: Read,
    pub(crate) b: Option<Read>,
    pub(crate) kind: Kind,
    pub(crate) target: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PlanStats {
    pub nodes: usize,
    pub identity_aliases: usize,
    pub unreachable_passes: usize,
    pub live_passes: usize,
    pub peak_targets: usize,
}
/// Ordered DAG: every node references source or a preceding node. All definitions
/// (even unused/identity ones) are validated. Output is explicit.
#[derive(Debug)]
pub struct EffectPlan {
    pub(crate) passes: Vec<Pass>,
    pub(crate) output: Read,
    stats: PlanStats,
    blur: bool,
}
impl EffectPlan {
    pub fn compile(nodes: &[Node], output: Input, max_nodes: usize) -> Result<Self, EffectError> {
        if nodes.len() > max_nodes {
            return Err(EffectError::Budget);
        }
        let mut aliases = BTreeMap::new();
        let mut pending = Vec::new();
        let mut identity_aliases = 0;
        for node in nodes {
            if aliases.contains_key(&node.id) {
                return Err(EffectError::DuplicateId);
            }
            let resolve = |i| resolve_ref(i, &aliases);
            let (a, b, kind, identity) = match node.operation {
                Operation::Grade { input, grade } => {
                    let a = resolve(input)?;
                    (
                        a,
                        None,
                        Kind::Grade(grade),
                        (grade == ImageGrade::IDENTITY).then_some(a),
                    )
                }
                Operation::Blur { input, radius } => {
                    let a = resolve(input)?;
                    (a, None, Kind::Blur(radius), (radius == 0).then_some(a))
                }
                Operation::Opacity { input, opacity } => {
                    let a = resolve(input)?;
                    (
                        a,
                        None,
                        Kind::Opacity(opacity),
                        (opacity == 255).then_some(a),
                    )
                }
                Operation::Mix {
                    from,
                    to,
                    incoming_permille,
                } => {
                    let a = resolve(from)?;
                    let b = resolve(to)?;
                    if incoming_permille > 1000 {
                        return Err(EffectError::InvalidMixWeight);
                    }
                    let identity = match incoming_permille {
                        0 => Some(a),
                        1000 => Some(b),
                        _ => None,
                    };
                    (a, Some(b), Kind::Mix(incoming_permille), identity)
                }
            };
            let value = if let Some(alias) = identity {
                identity_aliases += 1;
                alias
            } else {
                let idx = pending.len();
                pending.push(Pending { a, b, kind });
                Ref::Node(idx)
            };
            aliases.insert(node.id, value);
        }
        let output = resolve_ref(output, &aliases)?;
        let mut reachable = vec![false; pending.len()];
        if let Ref::Node(i) = output {
            reachable[i] = true;
        }
        for i in (0..pending.len()).rev() {
            if reachable[i] {
                for r in [Some(pending[i].a), pending[i].b].into_iter().flatten() {
                    if let Ref::Node(j) = r {
                        reachable[j] = true;
                    }
                }
            }
        }
        let mut uses = vec![0usize; pending.len()];
        for (i, p) in pending.iter().enumerate() {
            if !reachable[i] {
                continue;
            }
            for r in [Some(p.a), p.b].into_iter().flatten() {
                if let Ref::Node(j) = r {
                    uses[j] = uses[j].checked_add(1).ok_or(EffectError::Budget)?;
                }
            }
        }
        if let Ref::Node(i) = output {
            uses[i] = uses[i].checked_add(1).ok_or(EffectError::Budget)?;
        }
        let mut slots = vec![None; pending.len()];
        let mut free = Vec::new();
        let mut peak = 0usize;
        let mut passes = Vec::new();
        let mut blur = false;
        for (i, p) in pending.iter().enumerate() {
            if !reachable[i] {
                continue;
            }
            // Allocate an output slot before releasing inputs consumed by this pass:
            // a sampled render target can never simultaneously be the output.
            let target = if let Some(slot) = free.pop() {
                slot
            } else {
                let slot = peak;
                peak += 1;
                slot
            };
            let a = slot_ref(p.a, &slots);
            let b = p.b.map(|r| slot_ref(r, &slots));
            slots[i] = Some(target);
            passes.push(Pass {
                a,
                b,
                kind: p.kind,
                target,
            });
            blur |= matches!(p.kind, Kind::Blur(_));
            for r in [Some(p.a), p.b].into_iter().flatten() {
                if let Ref::Node(j) = r {
                    uses[j] -= 1;
                    if uses[j] == 0 {
                        free.push(slots[j].expect("live dependency slot"));
                    }
                }
            }
        }
        let stats = PlanStats {
            nodes: nodes.len(),
            identity_aliases,
            unreachable_passes: pending.len() - passes.len(),
            live_passes: passes.len(),
            peak_targets: peak,
        };
        Ok(Self {
            passes,
            output: slot_ref(output, &slots),
            stats,
            blur,
        })
    }
    pub fn stats(&self) -> PlanStats {
        self.stats
    }
    /// Logical pixel target bytes plus reusable vertical accumulator scratch.
    /// No source bytes or plan metadata are included in this work grant.
    pub fn working_bytes(&self, e: Extent) -> Result<usize, EffectError> {
        let targets = self
            .stats
            .peak_targets
            .checked_mul(e.byte_len())
            .ok_or(EffectError::Budget)?;
        let blur = if self.blur {
            (e.width() as usize)
                .checked_mul(std::mem::size_of::<[u128; 4]>())
                .ok_or(EffectError::Budget)?
        } else {
            0
        };
        targets.checked_add(blur).ok_or(EffectError::Budget)
    }
}
fn resolve_ref(input: Input, aliases: &BTreeMap<u64, Ref>) -> Result<Ref, EffectError> {
    match input {
        Input::Source => Ok(Ref::Source),
        Input::Node(id) => aliases
            .get(&id)
            .copied()
            .ok_or(EffectError::MissingOrForwardInput),
    }
}
fn slot_ref(r: Ref, slots: &[Option<usize>]) -> Read {
    match r {
        Ref::Source => Read::Source,
        Ref::Node(i) => Read::Slot(slots[i].expect("reachable dependency")),
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EffectStats {
    pub complete_frames: u64,
    pub executed_passes: u64,
    pub target_growths: u64,
    pub blur_scratch_growths: u64,
    pub retained_target_capacity: usize,
    pub retained_blur_capacity_bytes: usize,
}
#[derive(Debug)]
pub struct EffectFrame<'a> {
    pub extent: Extent,
    pub pixels: &'a [u8],
}
/// Owns the peak live target pool, never one frame allocation per authored pass.
/// Borrowing output fences future writes. Failed execution returns no partial frame.
#[derive(Default)]
pub struct EffectExecutor {
    extent: Option<Extent>,
    buffers: Vec<Vec<u8>>,
    blur_sums: Vec<[u128; 4]>,
    counts: EffectStats,
}
impl EffectExecutor {
    pub fn run<'a>(
        &'a mut self,
        plan: &EffectPlan,
        extent: Extent,
        source: &'a [u8],
        working_byte_grant: usize,
    ) -> Result<EffectFrame<'a>, EffectError> {
        if source.len() != extent.byte_len() {
            return Err(EffectError::FrameLength);
        }
        if plan.working_bytes(extent)? > working_byte_grant {
            return Err(EffectError::Budget);
        }
        if self.extent != Some(extent) {
            self.release_buffers();
            self.extent = Some(extent);
        }
        let n = plan.stats.peak_targets;
        if self.buffers.len() < n {
            self.buffers
                .try_reserve_exact(n - self.buffers.len())
                .map_err(|_| EffectError::AllocationFailed)?;
        }
        self.buffers.resize_with(n, Vec::new);
        for b in &mut self.buffers {
            let len = extent.byte_len();
            if b.capacity() < len {
                b.try_reserve_exact(len - b.len())
                    .map_err(|_| EffectError::AllocationFailed)?;
                self.counts.target_growths = self.counts.target_growths.saturating_add(1);
            }
            b.resize(len, 0);
        }
        if !plan.blur {
            self.blur_sums = Vec::new();
        }
        for pass in &plan.passes {
            let (before, tail) = self.buffers.split_at_mut(pass.target);
            let (out, after) = tail.split_first_mut().expect("target slot");
            let input = |r| match r {
                Read::Source => source,
                Read::Slot(i) if i < pass.target => before[i].as_slice(),
                Read::Slot(i) => after[i - pass.target - 1].as_slice(),
            };
            let a = input(pass.a);
            match pass.kind {
                Kind::Grade(grade) => {
                    out.copy_from_slice(a);
                    grade.apply_rgba8(out).map_err(EffectError::Grade)?;
                }
                Kind::Blur(radius) => {
                    let before = self.blur_sums.capacity();
                    blur_rgba_into_workspace(a, extent, radius, out, &mut self.blur_sums)
                        .map_err(EffectError::Blur)?;
                    if self.blur_sums.capacity() > before {
                        self.counts.blur_scratch_growths =
                            self.counts.blur_scratch_growths.saturating_add(1);
                    }
                }
                Kind::Opacity(opacity) => {
                    out.copy_from_slice(a);
                    for p in out.as_chunks_mut::<4>().0 {
                        p[3] = ((u32::from(p[3]) * u32::from(opacity) + 127) / 255) as u8;
                    }
                }
                Kind::Mix(weight) => {
                    mix_rgba(a, input(pass.b.expect("mix input")), out, weight)
                        .map_err(EffectError::Mix)?;
                }
            }
            self.counts.executed_passes = self.counts.executed_passes.saturating_add(1);
        }
        self.counts.complete_frames = self.counts.complete_frames.saturating_add(1);
        let pixels = match plan.output {
            Read::Source => source,
            Read::Slot(i) => &self.buffers[i],
        };
        Ok(EffectFrame { extent, pixels })
    }
    pub fn release_buffers(&mut self) {
        self.extent = None;
        self.buffers = Vec::new();
        self.blur_sums = Vec::new();
    }
    pub fn stats(&self) -> EffectStats {
        EffectStats {
            retained_target_capacity: self
                .buffers
                .iter()
                .fold(0usize, |n, b| n.saturating_add(b.capacity())),
            retained_blur_capacity_bytes: self
                .blur_sums
                .capacity()
                .saturating_mul(std::mem::size_of::<[u128; 4]>()),
            ..self.counts
        }
    }
}
