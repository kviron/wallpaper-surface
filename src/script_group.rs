//! A per-scene shared atomic dispatcher for independently bound script Stores.
use super::*;

pub(crate) struct ScriptMember<'a> {
    pub target: PatchTarget,
    pub source: &'a str,
    pub seed: u64,
}
struct Member {
    vm: Vm,
    target: PatchTarget,
    value: Value,
}
#[derive(Clone, Copy)]
struct Route {
    member: usize,
    local: u64,
    repeating: bool,
}
#[derive(Default)]
struct Routes {
    next_id: u64,
    by_local: BTreeMap<(usize, u64), u64>,
    by_host: BTreeMap<u64, Route>,
}
impl Routes {
    fn schedule(
        &mut self,
        member: usize,
        local: u64,
        repeat: bool,
        cap: usize,
    ) -> Result<u64, SceneScriptError> {
        if self.by_local.contains_key(&(member, local)) || self.by_local.len() >= cap {
            return Err(SceneScriptError::Runtime(RuntimeError::InvalidTimer));
        }
        let id = self
            .next_id
            .checked_add(1)
            .ok_or(SceneScriptError::Budget)?;
        self.next_id = id;
        self.by_local.insert((member, local), id);
        self.by_host.insert(
            id,
            Route {
                member,
                local,
                repeating: repeat,
            },
        );
        Ok(id)
    }
    fn retire(&mut self, host: u64) -> Option<Route> {
        let route = self.by_host.remove(&host)?;
        self.by_local.remove(&(route.member, route.local));
        Some(route)
    }
    fn cancel(&mut self, member: usize, local: u64) -> Option<u64> {
        let id = *self.by_local.get(&(member, local))?;
        self.retire(id)?;
        Some(id)
    }
    fn dispatch(&mut self, host: u64) -> Result<Route, SceneScriptError> {
        let route = *self
            .by_host
            .get(&host)
            .ok_or(SceneScriptError::InvalidOutput)?;
        if !route.repeating {
            self.retire(host);
        }
        Ok(route)
    }
}

/// Shared runtime owns one scene grant and one scheduler. Each VM can write only
/// its own bound property, even via the SDK action extension.
pub(crate) struct ScriptGroup {
    runtime: RuntimeSession,
    grant: PatchGrant,
    members: Vec<Member>,
    routes: Routes,
    budget: RuntimeBudget,
}
impl ScriptGroup {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        scene: &Scene,
        grant: PatchGrant,
        properties: BTreeMap<String, UserValue>,
        sources: &[ScriptMember<'_>],
        initial: ClockInput,
        runtime_budget: RuntimeBudget,
        sandbox: SceneScriptBudget,
        cancel: &AtomicBool,
    ) -> Result<Self, SceneScriptError> {
        sandbox.validate()?;
        clock_values(initial)?;
        cancelled(cancel)?;
        scene.validate_patches(&grant, &[])?;
        let runtime = RuntimeSession::new(grant.clone(), runtime_budget, properties)?;
        // All bound values are preflighted before any Store evaluates source.
        for source in sources {
            scene.granted_patch_value(&grant, source.target, sandbox.input_bytes as usize)?;
        }
        let mut members = Vec::new();
        for source in sources {
            let vm = Vm::new_with_grants(
                source.source,
                initial,
                source.seed,
                sandbox,
                runtime_budget.timers,
                runtime_budget.actions_per_frame,
                cancel,
            )?;
            members.push(Member {
                vm,
                target: source.target,
                value: Value::Null,
            });
        }
        Ok(Self {
            runtime,
            grant,
            members,
            routes: Routes::default(),
            budget: runtime_budget,
        })
    }
    pub(crate) fn is_active(&self) -> bool {
        !self.members.is_empty() && self.grant.is_active()
    }
    pub(crate) fn close(&mut self) {
        self.runtime.close();
        self.members.clear();
        self.routes = Routes::default();
    }
    pub(crate) fn advance(
        &mut self,
        scene: &mut Scene,
        input: ClockInput,
        tick: Tick,
        events: &[HostEvent],
        cancel: &AtomicBool,
    ) -> Result<(Timing, DispatchReport, usize, usize), SceneScriptError> {
        let result = (|| {
            if !self.is_active() {
                return Err(SceneScriptError::Closed);
            }
            cancelled(cancel)?;
            clock_values(input)?;
            scene.validate_patches(&self.grant, &[])?;
            let timing = scene.tick(input, tick)?;
            if !timing.paused {
                for member in &mut self.members {
                    member.value = patch_value(&scene.granted_patch_value(
                        &self.grant,
                        member.target,
                        member.vm.budget.input_bytes as usize,
                    )?);
                }
            }
            let mut adapter = GroupAdapter {
                members: &mut self.members,
                routes: &mut self.routes,
                cancel,
                clock: input,
                budget: self.budget,
                callbacks: 0,
                actions: 0,
                error: None,
            };
            let report = self
                .runtime
                .advance(scene, timing, events, &mut adapter)
                .map_err(|e| adapter.error.take().unwrap_or(SceneScriptError::Runtime(e)))?;
            Ok((timing, report, adapter.callbacks, adapter.actions))
        })();
        if result.is_err() {
            self.close();
        }
        result
    }
}
impl Drop for ScriptGroup {
    fn drop(&mut self) {
        self.close();
    }
}
struct GroupAdapter<'a> {
    members: &'a mut [Member],
    routes: &'a mut Routes,
    cancel: &'a AtomicBool,
    clock: ClockInput,
    budget: RuntimeBudget,
    callbacks: usize,
    actions: usize,
    error: Option<SceneScriptError>,
}
impl GroupAdapter<'_> {
    fn call(
        &mut self,
        member_index: usize,
        snapshot: Snapshot<'_>,
        event: Event<'_>,
        aggregate: &mut Actions,
    ) -> Result<(), SceneScriptError> {
        self.callbacks = self
            .callbacks
            .checked_add(1)
            .filter(|n| *n <= self.budget.callbacks_per_frame)
            .ok_or(SceneScriptError::Budget)?;
        let member = self
            .members
            .get_mut(member_index)
            .ok_or(SceneScriptError::InvalidOutput)?;
        let mut adapter = Adapter {
            vm: &mut member.vm,
            cancel: self.cancel,
            clock: self.clock,
            binding: Some(member.target),
            value: std::mem::take(&mut member.value),
            actions: self.budget.actions_per_frame.saturating_sub(self.actions),
            error: None,
        };
        let mut result = adapter
            .handle(snapshot, event)
            .map_err(|e| adapter.error.take().unwrap_or(SceneScriptError::Runtime(e)))?;
        member.value = adapter.value;
        if result.patches.iter().any(|p| target_of(p) != member.target) {
            return Err(SceneScriptError::InvalidOutput);
        }
        // Count every local command, including an idempotent cancel that needs
        // no scheduler command, and every patch before staging.
        self.actions = self
            .actions
            .checked_add(result.patches.len())
            .and_then(|n| n.checked_add(result.timers.len()))
            .filter(|n| *n <= self.budget.actions_per_frame)
            .ok_or(SceneScriptError::Budget)?;
        for cmd in result.timers {
            match cmd {
                TimerCommand::Schedule { id, delay, repeat } => {
                    let host = self.routes.schedule(
                        member_index,
                        id,
                        repeat.is_some(),
                        self.budget.timers,
                    )?;
                    aggregate.timers.push(TimerCommand::Schedule {
                        id: host,
                        delay,
                        repeat,
                    });
                }
                TimerCommand::Cancel { id } => {
                    if let Some(host) = self.routes.cancel(member_index, id) {
                        aggregate.timers.push(TimerCommand::Cancel { id: host });
                    }
                }
            }
        }
        aggregate.patches.append(&mut result.patches);
        Ok(())
    }
}
impl RuntimeAdapter for GroupAdapter<'_> {
    fn before_commit(&mut self) -> Result<(), RuntimeError> {
        cancelled(self.cancel).map_err(|e| {
            self.error = Some(e);
            RuntimeError::Adapter
        })
    }
    fn handle(
        &mut self,
        snapshot: Snapshot<'_>,
        event: Event<'_>,
    ) -> Result<Actions, RuntimeError> {
        let result = (|| {
            let mut aggregate = Actions::default();
            if let Event::Timer { id, skipped } = event {
                let route = self.routes.dispatch(id)?;
                self.call(
                    route.member,
                    snapshot,
                    Event::Timer {
                        id: route.local,
                        skipped,
                    },
                    &mut aggregate,
                )?;
            } else {
                for index in 0..self.members.len() {
                    self.call(index, snapshot, event, &mut aggregate)?;
                }
            }
            Ok(aggregate)
        })();
        result.map_err(|e| {
            self.error = Some(e);
            RuntimeError::Adapter
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Extent,
        scene::{Content, Layer, Manifest, RenderItem, VERSION},
    };
    #[test]
    fn multi_store_failure_after_staged_init_has_no_partial_scene_patches() {
        let mut scene = Scene::new(
            Manifest {
                version: VERSION,
                extent: Extent::new(2, 1).unwrap(),
                layers: [1, 2]
                    .into_iter()
                    .map(|id| Layer {
                        id,
                        x: id as i32 - 1,
                        y: 0,
                        opacity: 255,
                        content: Content::Text {
                            font: 1,
                            size_px: 1,
                            color: [255; 4],
                            text: format!("old{id}"),
                        },
                    })
                    .collect(),
                bindings: vec![],
            },
            vec![],
        )
        .unwrap();
        let targets = [1, 2].map(|layer| PatchTarget {
            layer,
            property: PatchProperty::Text,
        });
        let grant = scene.grant_patches(&targets, 32).unwrap();
        let witness = grant.clone();
        let sources = [
            ScriptMember {
                target: targets[0],
                source: "export function init(){return 'staged';}export function update(){return 'first';}",
                seed: 1,
            },
            ScriptMember {
                target: targets[1],
                source: "export function init(){return 'other-staged';}export function update(){return {actions:[{kind:'text',layer:'1',value:'forbidden'}]};}",
                seed: 2,
            },
        ];
        let input = ClockInput {
            utc_millis: 1000,
            offset_minutes: 0,
            monotonic: Duration::ZERO,
        };
        let cancel = AtomicBool::new(false);
        let mut group = ScriptGroup::new(
            &scene,
            grant,
            BTreeMap::new(),
            &sources,
            input,
            RuntimeBudget {
                properties: 1,
                key_bytes: 32,
                text_bytes: 32,
                host_events: 1,
                audio_bands: 16,
                timers: 0,
                callbacks_per_frame: 8,
                actions_per_frame: 8,
            },
            SceneScriptBudget {
                wasm_memory_bytes: 8 * 1024 * 1024,
                heap_bytes: 4 * 1024 * 1024,
                stack_bytes: 256 * 1024,
                input_bytes: 4096,
                output_bytes: 4096,
                fuel: 100_000_000,
                timeout: Duration::from_secs(2),
            },
            &cancel,
        )
        .unwrap();
        assert_eq!(
            group.advance(&mut scene, input, Tick::Frame, &[], &cancel),
            Err(SceneScriptError::InvalidOutput)
        );
        let texts: Vec<_> = scene
            .render_plan()
            .unwrap()
            .items()
            .filter_map(|item| match item {
                RenderItem::Text(layer) => match &layer.content {
                    Content::Text { text, .. } => Some(text.clone()),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        assert_eq!(texts, ["old1", "old2"]);
        assert!(!witness.is_active());
        assert!(!group.is_active());
    }
}
