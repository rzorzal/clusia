//! The cockpit's load tests: what Clúsia keeps in `.clusia/load/<slug>/`, the reviewer's edits,
//! the view the clients get, and the turn that writes them from the changed endpoints. Nothing
//! here sends a request: `load_run` does, and only when asked.

use std::collections::{BTreeMap, BTreeSet};
use std::os::fd::OwnedFd;
use std::path::Path;
use std::sync::Arc;

use clusia_core::PrRef;
use clusia_core::cockpit::{
    CompareOutcome, InputView, ItemKind, ItemRef, ItemSupport, freshness, scenario_slug, side_view,
    valid_scenario_slug,
};
use clusia_core::load::{
    LOAD_FILE, LOAD_FILE_MAX, LOADS_MAX, LoadAsk, LoadBlock, LoadInput, LoadPromptContext,
    LoadView, NO_ENDPOINTS_FOR_LOAD, NO_SYSTEM_FOR_LOAD, StoredLoad, apply, check_load, fill,
    load_comparison_view, load_hash, load_input_hash, load_prompt, load_status,
};
use clusia_core::printable::printable;
use clusia_core::system::Endpoint;
use clusia_core::tests::TestsPhase;
use clusia_harness::extract_load_blocks;
use clusia_protocol::{Outcome, Reply, TurnOrigin};

use super::cases::{self, Refusal};
use super::cockpit_turn::{
    Spec, changed_files, reasons_text, run_text, set_activity, spawn_activity,
};
use super::compare::{Now, results_of};
use super::env::{self, RecipeState};
use super::scenarios::{self, Read, changed, tell_cockpit};
use super::{Doing, endpoints};
use crate::reviews;
use crate::sessions;
use crate::state::Shared;
use crate::sync::now_unix;

pub(super) const LOAD_FOLDER_REFUSED: &str =
    "Clúsia's folder for this load test is not a plain folder";
pub(super) const LOAD_ROOT_REFUSED: &str = "Clúsia's folder for load tests is not a plain folder";
const LOAD_PARTS: [&str; 2] = [".clusia", "load"];
const EDITS_FILE: &str = "edits.json";
const EDITS_MAX: usize = 65_536;

/// A listed load test with what a run needs of it.
#[derive(Debug, Clone)]
pub(super) struct LoadItem {
    pub slug: String,
    /// The agent's item with the reviewer's edits on top; `None` when it cannot be read.
    pub merged: Option<StoredLoad>,
    pub values: BTreeMap<String, String>,
    pub input_hash: String,
}

/// What is stored for one load test.
#[derive(Default)]
struct Loaded {
    stored: Option<StoredLoad>,
    edits: LoadInput,
    refused: bool,
}

fn folder(worktree: &Path, slug: &str, create: bool) -> Result<Option<OwnedFd>, String> {
    let parts = [LOAD_PARTS[0], LOAD_PARTS[1], slug];
    cases::dir_at(worktree, &parts, create).map_err(cases::refusal_text)
}

/// Reads what is stored for `slug`, never through a link. A `load.toml` that does not parse is no
/// item; an `edits.json` that does not parse is no edits.
fn load_one(worktree: &Path, slug: &str) -> Loaded {
    let refused = Loaded {
        refused: true,
        ..Loaded::default()
    };
    let parts = [LOAD_PARTS[0], LOAD_PARTS[1], slug];
    let dir = match cases::dir_at(worktree, &parts, false) {
        Ok(Some(dir)) => dir,
        Ok(None) => return Loaded::default(),
        Err(Refusal::NotPlain) => return refused,
        Err(Refusal::Io(message)) => {
            tracing::warn!(slug, message, "cannot open the folder of a load test");
            return Loaded::default();
        }
    };
    let stored = match cases::read_capped(&dir, LOAD_FILE, LOAD_FILE_MAX) {
        Ok(Some(bytes)) => std::str::from_utf8(&bytes).ok().and_then(|text| {
            match toml::from_str::<StoredLoad>(text) {
                Ok(stored) => Some(stored),
                Err(e) => {
                    tracing::warn!(slug, error = %e, "a load.toml could not be read");
                    None
                }
            }
        }),
        Ok(None) => None,
        Err(Refusal::NotPlain) => return refused,
        Err(Refusal::Io(message)) => {
            tracing::warn!(slug, message, "a load.toml could not be read");
            None
        }
    };
    let edits = match cases::read_capped(&dir, EDITS_FILE, EDITS_MAX) {
        Ok(Some(bytes)) => serde_json::from_slice::<LoadInput>(&bytes).unwrap_or_default(),
        Ok(None) => LoadInput::default(),
        Err(Refusal::NotPlain) => return refused,
        Err(Refusal::Io(_)) => LoadInput::default(),
    };
    Loaded {
        stored,
        edits,
        refused: false,
    }
}

/// What the view of the load tests is held against.
pub(super) struct LoadCtx<'a> {
    pub now: &'a Now<'a>,
    /// The port names of the recipe's `[system]`; `None` without one.
    pub ports: Option<Vec<String>>,
    pub running: &'a [ItemRef],
}

fn unusable(slug: &str, reason: String, running: bool) -> (LoadView, LoadItem) {
    let support = ItemSupport::Unsupported { reason };
    let view = LoadView {
        slug: slug.to_string(),
        title: slug.to_string(),
        endpoint: String::new(),
        method: clusia_core::system::HttpMethod::Get,
        path: "/".into(),
        port: String::new(),
        headers: BTreeMap::new(),
        body: None,
        params: BTreeMap::new(),
        inputs: Vec::new(),
        mode: Default::default(),
        connections: 0,
        secs: 0,
        warmup_secs: 0,
        rounds: 0,
        edited: false,
        input_hash: String::new(),
        last: None,
        comparison: None,
        status: if running { "running…" } else { "not run" }.into(),
        hash: load_hash("", 0, &support),
        support,
    };
    let item = LoadItem {
        slug: slug.to_string(),
        merged: None,
        values: BTreeMap::new(),
        input_hash: String::new(),
    };
    (view, item)
}

/// One load test as shown, and what a run needs of it.
fn read_one(
    worktree: &Path,
    slug: &str,
    record: &clusia_core::tests::TestsRecord,
    ctx: &LoadCtx<'_>,
) -> (LoadView, LoadItem) {
    let running = ctx
        .running
        .iter()
        .any(|r| r.kind == ItemKind::Load && r.id == slug);
    let loaded = load_one(worktree, slug);
    if loaded.refused {
        return unusable(slug, LOAD_FOLDER_REFUSED.into(), running);
    }
    let Some(stored) = loaded.stored else {
        return unusable(
            slug,
            format!("The load test {slug} cannot be read"),
            running,
        );
    };
    let merged = apply(&stored, &loaded.edits);
    let values: BTreeMap<String, String> = loaded
        .edits
        .values
        .iter()
        .filter(|(k, _)| merged.inputs.iter().any(|i| &i.name == *k))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let support = match &ctx.ports {
        None => ItemSupport::Unsupported {
            reason: NO_SYSTEM_FOR_LOAD.into(),
        },
        Some(ports) => {
            match check_load(&merged, ports).and_then(|()| fill(&merged, &values, ports)) {
                Err(reason) => ItemSupport::Unsupported {
                    reason: printable(&reason),
                },
                Ok(_) => ItemSupport::Ready,
            }
        }
    };
    let input_hash = load_input_hash(&merged, &values);
    let item_ref = ItemRef {
        kind: ItemKind::Load,
        id: slug.to_string(),
    };
    let results = results_of(record, &item_ref);
    let fresh = |side| {
        freshness(
            side,
            ctx.now.head,
            ctx.now.base,
            &input_hash,
            ctx.now.runner,
        )
    };
    let last = results.single.as_ref().map(|s| side_view(s, fresh(s)));
    let comparison = results.compare.as_ref().map(|c| {
        let sides = (fresh(&c.pr), fresh(&c.main));
        if c.outcome == CompareOutcome::Running && ctx.now.live != Some(c.run.as_str()) {
            let cut = clusia_core::cockpit::CompareRecord {
                outcome: CompareOutcome::Stopped,
                ..c.clone()
            };
            return load_comparison_view(&cut, sides);
        }
        load_comparison_view(c, sides)
    });
    let inputs = merged
        .inputs
        .iter()
        .map(|input| InputView {
            input: input.clone(),
            value: values
                .get(&input.name)
                .cloned()
                .unwrap_or_else(|| input.default.clone()),
            edited: values.contains_key(&input.name),
        })
        .collect();
    let mut view = LoadView {
        slug: slug.to_string(),
        title: merged.title.clone(),
        endpoint: merged.endpoint.clone(),
        method: merged.method,
        path: merged.path.clone(),
        port: merged.port.clone(),
        headers: merged.headers.clone(),
        body: merged.body.clone(),
        params: merged.params.clone(),
        inputs,
        mode: merged.mode,
        connections: merged.connections,
        secs: merged.secs,
        warmup_secs: merged.warmup_secs,
        rounds: merged.rounds,
        edited: !loaded.edits.is_empty(),
        hash: load_hash(&input_hash, merged.rounds, &support),
        support,
        input_hash: input_hash.clone(),
        last,
        comparison,
        status: String::new(),
    };
    view.status = load_status(&view, running);
    let item = LoadItem {
        slug: slug.to_string(),
        merged: Some(merged),
        values,
        input_hash,
    };
    (view, item)
}

/// Lists the load tests of `.clusia/load` in slug order into `read`.
pub(super) fn list_loads(read: &mut Read, worktree: &Path, ctx: &LoadCtx<'_>) {
    let dir = match cases::dir_at(worktree, &LOAD_PARTS, false) {
        Ok(Some(dir)) => dir,
        Ok(None) => return,
        Err(Refusal::NotPlain) => {
            read.view.note = Some(LOAD_ROOT_REFUSED.into());
            return;
        }
        Err(Refusal::Io(message)) => {
            tracing::warn!(message, "cannot open the load tests' folder");
            return;
        }
    };
    let mut names = cases::list_names(&dir).unwrap_or_default();
    names.retain(|name| valid_scenario_slug(name));
    names.sort();
    names.truncate(LOADS_MAX);
    for slug in names {
        let (view, item) = read_one(worktree, &slug, &read.record, ctx);
        read.view.loads.push(view);
        read.loads.push(item);
    }
}

/// The port names of the recipe's `[system]`, if it has one.
pub(super) fn ports_of(recipe: &RecipeState) -> Option<Vec<String>> {
    match recipe {
        RecipeState::Valid { recipe, .. } => recipe.system.as_ref().map(|s| s.port_names()),
        _ => None,
    }
}

#[allow(clippy::result_large_err)] // `Outcome` is the handlers' error currency
fn slug_ok(slug: &str) -> Result<(), Outcome> {
    if valid_scenario_slug(slug) {
        Ok(())
    } else {
        Err(reviews::bad_request("invalid load test id"))
    }
}

/// The load test `slug` of `read`, as stored, refusing an unknown one.
#[allow(clippy::result_large_err)] // `Outcome` is the handlers' error currency
fn stored(
    read: &Read,
    pr: &PrRef,
    slug: &str,
) -> Result<(std::path::PathBuf, StoredLoad), Outcome> {
    if !read.view.loads.iter().any(|l| l.slug == slug) {
        return Err(reviews::invalid_state(format!(
            "No load test {slug} in {pr}"
        )));
    }
    let Some(worktree) = read.worktree.clone() else {
        return Err(reviews::invalid_state(clusia_core::cockpit::NO_REVIEW));
    };
    let loaded = load_one(&worktree, slug);
    if loaded.refused {
        return Err(reviews::invalid_state(LOAD_FOLDER_REFUSED));
    }
    match loaded.stored {
        Some(stored) => Ok((worktree, stored)),
        None => Err(reviews::invalid_state(format!(
            "The load test {slug} cannot be read"
        ))),
    }
}

/// Writes `edits.json`, or removes it when nothing is left of the overlay.
fn store_edits(worktree: &Path, slug: &str, edits: &LoadInput) -> Result<(), String> {
    let Some(dir) = folder(worktree, slug, false)? else {
        return Ok(());
    };
    if edits.is_empty() {
        return cases::remove_at(&dir, EDITS_FILE)
            .map_err(|e| format!("cannot remove {EDITS_FILE}: {e}"));
    }
    let json = serde_json::to_vec_pretty(edits).map_err(|e| e.to_string())?;
    cases::write_whole(&dir, EDITS_FILE, &json)
        .map_err(|e| format!("cannot write {EDITS_FILE}: {e}"))
}

/// `SaveLoad`: the reviewer's whole overlay of one load test, checked as the item it makes.
pub(crate) async fn save_load(
    shared: &Arc<Shared>,
    pr: &PrRef,
    load: &str,
    input: LoadInput,
) -> Outcome {
    if let Err(out) = slug_ok(load) {
        return out;
    }
    let read = match scenarios::writable(shared, pr).await {
        Ok(read) => read,
        Err(out) => return out,
    };
    let (worktree, stored) = match stored(&read, pr, load) {
        Ok(found) => found,
        Err(out) => return out,
    };
    if let Some(unknown) = input
        .values
        .keys()
        .find(|k| !stored.inputs.iter().any(|i| &i.name == *k))
    {
        return reviews::bad_request(format!("{} is not an input of {load}", printable(unknown)));
    }
    let merged = apply(&stored, &input);
    let ports = ports_of(&env::recipe_state(&worktree)).unwrap_or_default();
    if let Err(reason) =
        check_load(&merged, &ports).and_then(|()| fill(&merged, &input.values, &ports))
    {
        return reviews::bad_request(printable(&reason));
    }
    {
        let _guard = reviews::lock(shared, pr).await;
        if let Err(message) = store_edits(&worktree, load, &input) {
            return reviews::invalid_state(message);
        }
    }
    changed(shared, pr).await
}

/// `ResetLoad`.
pub(crate) async fn reset_load(shared: &Arc<Shared>, pr: &PrRef, load: &str) -> Outcome {
    save_load(shared, pr, load, LoadInput::default()).await
}

/// `RemoveLoad`: its files, its folder and its results.
pub(crate) async fn remove_load(shared: &Arc<Shared>, pr: &PrRef, load: &str) -> Outcome {
    if let Err(out) = slug_ok(load) {
        return out;
    }
    let read = match scenarios::writable(shared, pr).await {
        Ok(read) => read,
        Err(out) => return out,
    };
    if !read.view.loads.iter().any(|l| l.slug == load) {
        return reviews::invalid_state(format!("No load test {load} in {pr}"));
    }
    let Some(worktree) = read.worktree.clone() else {
        return reviews::invalid_state(clusia_core::cockpit::NO_REVIEW);
    };
    {
        let _guard = reviews::lock(shared, pr).await;
        let removed = (|| -> Result<(), String> {
            let Some(dir) = folder(&worktree, load, false)? else {
                return Ok(());
            };
            for name in [LOAD_FILE, EDITS_FILE] {
                cases::remove_at(&dir, name).map_err(|e| format!("cannot remove {name}: {e}"))?;
            }
            if let Some(parent) =
                cases::dir_at(&worktree, &LOAD_PARTS, false).map_err(cases::refusal_text)?
                && let Err(e) = cases::remove_dir_at(&parent, load)
            {
                tracing::warn!(load, error = %e, "the folder of a removed load test is not empty");
            }
            Ok(())
        })();
        if let Err(message) = removed {
            return reviews::invalid_state(message);
        }
        let mut record = env::load(shared, pr);
        scenarios::remove_results(&mut record, &format!("load:{load}"));
        env::save(shared, pr, &record);
    }
    changed(shared, pr).await
}

/// Writes `stored` as `slug`'s `load.toml`. The caller holds the review lock.
fn write_stored(worktree: &Path, slug: &str, stored: &StoredLoad) -> Result<(), String> {
    let dir =
        folder(worktree, slug, true)?.ok_or_else(|| format!("cannot make the folder of {slug}"))?;
    let value = toml::Value::try_from(stored).map_err(|e| e.to_string())?;
    let text = toml::to_string(&value).map_err(|e| e.to_string())?;
    cases::write_whole(&dir, LOAD_FILE, text.as_bytes())
        .map_err(|e| format!("cannot write {LOAD_FILE}: {e}"))
}

/// The endpoints a turn writes for: every one without an item for `Fresh`, the one asked
/// otherwise.
fn endpoints_for(
    ask: &LoadAsk,
    all: &[Endpoint],
    loads: &[LoadView],
) -> Result<Vec<Endpoint>, String> {
    match ask {
        LoadAsk::Fresh => {
            let taken: BTreeSet<&str> = loads.iter().map(|l| l.endpoint.as_str()).collect();
            let free: Vec<Endpoint> = all
                .iter()
                .filter(|e| !taken.contains(e.id().as_str()))
                .take(LOADS_MAX.saturating_sub(loads.len()))
                .cloned()
                .collect();
            if free.is_empty() {
                return Err("Every changed endpoint has a load test".into());
            }
            Ok(free)
        }
        LoadAsk::Endpoint { endpoint } => all
            .iter()
            .find(|e| e.id() == *endpoint)
            .cloned()
            .map(|e| vec![e])
            .ok_or_else(|| format!("No endpoint {} is listed", printable(endpoint))),
    }
}

/// The `<METHOD> <path>` an answer's endpoint starts with. Agents sometimes copy the whole
/// listed line ("POST /oauth/token on api: why it changed"); only the id part names it.
fn method_and_path(text: &str) -> String {
    let mut words = text.split_whitespace();
    match (words.next(), words.next()) {
        (Some(method), Some(path)) => format!("{method} {path}"),
        _ => String::new(),
    }
}

/// Writes the valid blocks of an answer. A block for an endpoint that was not asked, or one
/// that fails its checks, is dropped with its reason. The caller holds the review lock.
fn apply_blocks(
    worktree: &Path,
    blocks: &[serde_json::Value],
    asked: &[Endpoint],
    ports: &[String],
    loads: &[LoadView],
    head: &str,
    name: &str,
) -> Option<String> {
    let mut taken: BTreeSet<String> = loads.iter().map(|l| l.slug.clone()).collect();
    let mut reasons = Vec::new();
    let mut written = 0;
    for raw in blocks {
        let block = match LoadBlock::from_json(raw) {
            Ok(block) => block,
            Err(why) => {
                reasons.extend(why);
                continue;
            }
        };
        let Some(endpoint) = asked
            .iter()
            .find(|e| e.id() == block.endpoint || e.id() == method_and_path(&block.endpoint))
        else {
            reasons.push(format!("{} was not asked for", printable(&block.endpoint)));
            continue;
        };
        let stored = match block.to_stored(endpoint, ports, head, now_unix()) {
            Ok(stored) => stored,
            Err(why) => {
                reasons.push(why);
                continue;
            }
        };
        // Written again over the same endpoint's item; a new one gets a new slug.
        let slug = match loads.iter().find(|l| l.endpoint == stored.endpoint) {
            Some(existing) => existing.slug.clone(),
            None => {
                let slug = scenario_slug(&stored.title, &taken);
                taken.insert(slug.clone());
                slug
            }
        };
        match write_stored(worktree, &slug, &stored) {
            Ok(()) => written += 1,
            Err(why) => reasons.push(why),
        }
    }
    if written == 0 {
        return Some(format!(
            "{name}'s load tests are not valid: {}",
            reasons_text(&reasons)
        ));
    }
    None
}

/// `WriteLoads`: has the agent write load tests for the changed endpoints, in the background.
pub(crate) async fn write_loads(shared: &Arc<Shared>, pr: &PrRef, ask: LoadAsk) -> Outcome {
    let read = match scenarios::writable(shared, pr).await {
        Ok(read) => read,
        Err(out) => return out,
    };
    if read.view.note.as_deref() == Some(LOAD_ROOT_REFUSED) {
        return reviews::invalid_state(LOAD_ROOT_REFUSED);
    }
    let review = match super::active(shared, pr) {
        Ok(review) => review,
        Err(out) => return out,
    };
    let Some(worktree) = read.worktree.clone() else {
        return reviews::invalid_state(cases::OPEN_FIRST);
    };
    let Some(ports) = ports_of(&env::recipe_state(&worktree)) else {
        return reviews::invalid_state(NO_SYSTEM_FOR_LOAD);
    };
    let listed = endpoints::read_endpoints(&worktree, &ports);
    if listed.list.is_empty() {
        return reviews::invalid_state(NO_ENDPOINTS_FOR_LOAD);
    }
    if ask == LoadAsk::Fresh && read.view.loads.len() >= LOADS_MAX {
        return reviews::invalid_state(format!(
            "This review has {LOADS_MAX} load tests, the most it lists"
        ));
    }
    let asked = match endpoints_for(&ask, &listed.list, &read.view.loads) {
        Ok(asked) => asked,
        Err(message) => return reviews::invalid_state(message),
    };
    let name = sessions::name_for(shared, pr).await;
    let mut ctx = LoadPromptContext {
        pr_title: review.title.clone(),
        forked: true,
        files: changed_files(shared, pr).await,
        endpoints: asked.clone(),
        existing: read
            .view
            .loads
            .iter()
            .map(|l| (l.title.clone(), l.slug.clone()))
            .collect(),
        ask: ask.clone(),
        system_env: BTreeMap::new(),
        system_note: None,
    };
    if let RecipeState::Valid { recipe, .. } = env::recipe_state(&worktree)
        && let Some(system) = &recipe.system
    {
        ctx.system_env = recipe.tests.env.clone();
        ctx.system_env.extend(system.env.clone());
        ctx.system_note = system.note.clone();
    }
    let prompt = load_prompt(&ctx);
    ctx.forked = false;
    let spec = Spec {
        origin: TurnOrigin::Load,
        prompt,
        fresh_prompt: load_prompt(&ctx),
        failure: "write the load tests",
    };
    let started = match super::begin(shared, pr, Doing::Loads, TestsPhase::Waiting) {
        Ok(started) => started,
        Err(refused) => return refused.outcome(pr),
    };
    set_activity(shared, pr, started.id, "loads".to_string());
    tell_cockpit(shared, pr).await;
    let (id, live, turn) = (started.id, started.live, started.turn);
    let loads = read.view.loads.clone();
    let job = {
        let (shared, pr) = (shared.clone(), pr.clone());
        let head = review.head_sha.clone();
        async move {
            let text = match run_text(&shared, &pr, spec, turn.clone()).await {
                Ok(text) => text,
                Err(_) if turn.fired() => return None,
                Err(message) => return Some(message),
            };
            let (blocks, _) = extract_load_blocks(&text);
            if blocks.is_empty() {
                return Some(format!("{name}'s answer holds no clusia-load block"));
            }
            let _guard = reviews::lock(&shared, &pr).await;
            if turn.fired() || !env::alive(&shared, &pr) {
                return None;
            }
            apply_blocks(&worktree, &blocks, &asked, &ports, &loads, &head, &name)
        }
    };
    spawn_activity(shared, pr, id, live, job);
    Outcome::Ok(Reply::Ack)
}
