//! Opt-in memory-only translation reuse. An exact batch preserves the prompt context.
use crate::service::Reply;
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};
const MAX_BYTES: usize = 2 * 1024 * 1024;
const MAX_LINES: usize = 1024;
#[derive(Default, Clone)]
pub struct Cache(Arc<Mutex<State>>);
#[derive(Default)]
struct State {
    glossary: Arc<crate::glossary::Glossary>,
    epoch: usize,
    on: bool,
    microsoft: bool,
    bytes: usize,
    count: usize,
    items: VecDeque<Entry>,
}
struct Entry {
    scope: (bool, bool, bool),
    input: Vec<String>,
    output: Vec<String>,
    size: usize,
}
impl Cache {
    pub fn glossary(&self) -> Arc<crate::glossary::Glossary> {
        self.0.lock().unwrap().glossary.clone()
    }
    pub fn set_glossary(&self, glossary: crate::glossary::Glossary) {
        let glossary = Arc::new(glossary);
        crate::glossary::Glossary::warm(&glossary);
        let mut state = self.0.lock().unwrap();
        *state = State {
            glossary,
            epoch: state.epoch.wrapping_add(1),
            microsoft: state.microsoft,
            on: state.on,
            ..Default::default()
        };
    }
    // Work carries this epoch from submission, even when reuse is disabled.
    // Change the destination and evict old translations in one critical section.
    // Refreshing credentials for the same provider also starts a new epoch.
    pub(crate) fn set_microsoft(&self, microsoft: bool) {
        let mut state = self.0.lock().unwrap();
        *state = State {
            epoch: state.epoch.wrapping_add(1),
            microsoft,
            glossary: state.glossary.clone(),
            on: state.on,
            ..Default::default()
        };
    }
    pub(crate) fn microsoft(&self, epoch: usize) -> Result<bool, String> {
        let state = self.0.lock().unwrap();
        if state.epoch != epoch {
            return Err("Translation settings changed. Please retry.".into());
        }
        Ok(state.microsoft)
    }
    pub fn set(&self, on: bool) {
        let mut state = self.0.lock().unwrap();
        if state.on != on {
            *state = State {
                epoch: state.epoch.wrapping_add(1),
                microsoft: state.microsoft,
                glossary: state.glossary.clone(),
                on,
                ..Default::default()
            };
        }
    }
    pub fn enabled(&self) -> bool {
        self.0.lock().unwrap().on
    }
    pub fn epoch(&self) -> usize {
        self.0.lock().unwrap().epoch
    }
    pub(crate) fn provider_snapshot(&self) -> (usize, bool) {
        let state = self.0.lock().unwrap();
        (state.epoch, state.microsoft)
    }
    pub fn run(
        &self,
        epoch: usize,
        scope: (bool, bool, bool),
        input: &[String],
        translate: impl FnOnce() -> Reply,
    ) -> Reply {
        {
            let state = self.0.lock().unwrap();
            if state.on && state.epoch == epoch {
                if let Some(hit) = state
                    .items
                    .iter()
                    .find(|x| x.scope == scope && x.input == input)
                {
                    return Ok(hit.output.clone());
                }
            }
        }
        let result = translate()?;
        let mut state = self.0.lock().unwrap();
        if state.on && state.epoch == epoch && !input.is_empty() && input.len() <= MAX_LINES {
            let size = input
                .iter()
                .chain(result.iter())
                .map(String::len)
                .sum::<usize>();
            if size <= MAX_BYTES {
                while state.count + input.len() > MAX_LINES || state.bytes + size > MAX_BYTES {
                    let evicted = state.items.pop_front().unwrap();
                    state.count -= evicted.input.len();
                    state.bytes -= evicted.size;
                }
                state.bytes += size;
                state.count += input.len();
                state.items.push_back(Entry {
                    scope,
                    input: input.to_vec(),
                    output: result.clone(),
                    size,
                });
            }
        }
        Ok(result)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_stale_entries() {
        let c = Cache::default();
        let a = vec!["Open".into()];
        let k = (false, false, true);
        let run = || Ok(vec!["打开".into()]);
        c.run(c.epoch(), k, &a, run).unwrap();
        assert_eq!(c.0.lock().unwrap().count, 0);
        c.set(true);
        let id = c.epoch();
        c.run(id, k, &a, run).unwrap();
        c.run(id, k, &a, || panic!("should hit")).unwrap();
        assert!(c
            .run(id, (true, false, true), &a, || Err("miss".into()))
            .is_err());
        c.set(false);
        c.set(true);
        c.run(id, k, &a, run).unwrap();
        assert_eq!(c.0.lock().unwrap().count, 0);
        c.run(c.epoch(), k, &a, || {
            c.set(false);
            c.set(true);
            run()
        })
        .unwrap();
        assert_eq!(c.0.lock().unwrap().count, 0);
    }
}
