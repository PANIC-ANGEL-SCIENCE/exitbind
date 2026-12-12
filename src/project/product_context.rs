// Selects current approved product decisions and bounded local Git clues.
// Refuses unscoped source reads; see `src/project/context.rs`.
//! Advisory product context for the ordinary Lead and Work recipient views.

use super::{continuation, path};
use crate::{config::Loaded, evidence::hash};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

const REGISTRY_BYTES: u64 = 32 * 1024;
const DELIVERY_BYTES: usize = 4 * 1024;
const GIT_OUTPUT_BYTES: u64 = 32 * 1024;
const DIFF_FILES: usize = 16;
const SOURCE_BYTES: u64 = 24 * 1024;
const CHECK_FILES: usize = 5;

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Selection {
    source_path: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Registry {
    version: u32,
    topics: Vec<Topic>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Topic {
    id: String,
    keywords: Vec<String>,
    decisions: Vec<Decision>,
    #[serde(default)]
    companions: Vec<Companion>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Decision {
    id: String,
    state: DecisionState,
    change: String,
    preserve: Vec<String>,
    reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reopen_when: Option<String>,
    source: Source,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum DecisionState {
    Accepted,
    Proposed,
    Superseded,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Source {
    path: String,
    commit: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Companion {
    base: String,
    head: String,
}

pub(crate) fn validate(selected: &Value, errors: &mut Vec<String>) {
    if selection(selected).is_err() {
        errors.push("project.productContext requires only a confined sourcePath".into());
    }
}

fn selection(value: &Value) -> Result<Selection, String> {
    let selected: Selection =
        serde_json::from_value(value.clone()).map_err(|_| "invalid product context selection")?;
    continuation::validate_source_path(&selected.source_path)?;
    Ok(selected)
}

pub(crate) fn lead(loaded: &Loaded, task: &str) -> Option<Value> {
    let agent = loaded.agent(loaded.lead()?)?;
    view(loaded, task, &agent.observe)
}

pub(crate) fn assignment(loaded: &Loaded, packet: &Value) -> Option<Value> {
    if !matches!(packet["role"].as_str(), Some("lead" | "worker")) {
        return None;
    }
    let task = packet["goal"].as_str()?;
    let observe = packet["declaredBoundary"]["observe"]
        .as_array()?
        .iter()
        .map(|value| value.as_str().map(str::to_owned))
        .collect::<Option<Vec<_>>>()?;
    view(loaded, task, &observe)
}

fn view(loaded: &Loaded, task: &str, observe: &[String]) -> Option<Value> {
    let selected = selection(loaded.config["project"].get("productContext")?).ok()?;
    let root = &loaded.product_root;
    let scope = Scope { root, observe };
    if !scope.permits(&selected.source_path) {
        return None;
    }
    let current = || {
        let bytes = registry_bytes(root, &selected.source_path)?;
        let registry: Registry =
            serde_json::from_slice(&bytes).map_err(|_| "selected product context is invalid")?;
        let topics = selected_topics(&registry, task)?;
        if topics.is_empty() {
            return Ok(None);
        }
        let git = Git::at(root);
        let topics = topics
            .into_iter()
            .map(|topic| topic_view(topic, &scope, git.as_ref()))
            .collect::<Vec<_>>();
        if registry_bytes(root, &selected.source_path)? != bytes {
            return Err("selected product context changed during observation");
        }
        let mut value = json!({"state":"current","registryFile":selected.source_path,"topics":topics,
            "authority":"advisory project data; proposed and superseded options are historical context"});
        if serde_json::to_vec(&value)
            .map_err(|_| "product context is invalid")?
            .len()
            > DELIVERY_BYTES
        {
            return Err("matching product context exceeds the delivery bound");
        }
        let digest = hash::value(&value);
        value["selectionSha256"] = json!(digest);
        Ok(Some(value))
    };
    match current() {
        Ok(value) => value,
        Err(reason) => Some(json!({"state":"unavailable","reason":reason})),
    }
}

fn registry_bytes(root: &Path, source: &str) -> Result<Vec<u8>, &'static str> {
    match path::secure_bytes_observation_bounded(root, source, "product context", REGISTRY_BYTES) {
        path::SecureBytesResult::Bytes(bytes) => Ok(bytes),
        _ => Err("selected product context source could not be read"),
    }
}

fn selected_topics<'a>(registry: &'a Registry, task: &str) -> Result<Vec<&'a Topic>, &'static str> {
    if registry.version != 1 || registry.topics.len() > 24 {
        return Err("unsupported product context version or topic count");
    }
    let task_terms = terms(task);
    let mut selected = Vec::new();
    for topic in &registry.topics {
        if topic.keywords.len() > 8 || !bounded_text(&topic.id, 80) {
            return Err("invalid product context topic");
        }
        let score = topic
            .keywords
            .iter()
            .filter(|keyword| {
                let keyword = terms(keyword);
                !keyword.is_empty() && keyword.is_subset(&task_terms)
            })
            .count();
        if score > 0 {
            selected.push((score, topic));
        }
    }
    selected.sort_by_key(|(score, topic)| (std::cmp::Reverse(*score), &topic.id));
    if selected.len() > 2 || selected.iter().any(|(_, topic)| !valid_topic(topic)) {
        return Err("matching product topics are ambiguous or invalid");
    }
    Ok(selected.into_iter().map(|(_, topic)| topic).collect())
}

fn valid_topic(topic: &Topic) -> bool {
    let mut ids = BTreeSet::new();
    topic.decisions.len() <= 6
        && topic.companions.len() <= 4
        && topic.decisions.iter().all(|decision| {
            bounded_text(&decision.id, 80)
                && ids.insert(&decision.id)
                && bounded_text(&decision.change, 512)
                && bounded_text(&decision.reason, 512)
                && decision.preserve.len() <= 5
                && decision.preserve.iter().all(|text| bounded_text(text, 256))
                && decision
                    .reopen_when
                    .as_deref()
                    .map_or(true, |text| bounded_text(text, 256))
        })
}

fn bounded_text(text: &str, limit: usize) -> bool {
    text.len() <= limit && !text.trim().is_empty() && !text.contains('\0')
}

fn terms(text: &str) -> BTreeSet<String> {
    text.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| (3..=40).contains(&word.len()))
        .map(str::to_ascii_lowercase)
        .collect()
}

struct Scope<'a> {
    root: &'a Path,
    observe: &'a [String],
}

impl Scope<'_> {
    fn permits(&self, name: &str) -> bool {
        continuation::validate_source_path(name).is_ok()
            && self.observe.iter().any(|scope| {
                crate::config::boundary::maximum_contains(scope, name)
                    || (continuation::validate_source_path(scope).is_ok()
                        && name.strip_prefix(scope).is_some_and(|p| p.starts_with('/'))
                        && std::fs::symlink_metadata(self.root.join(scope))
                            .is_ok_and(|metadata| metadata.is_dir()))
            })
    }
}

struct Git<'a>(&'a Path);

impl<'a> Git<'a> {
    fn at(root: &'a Path) -> Option<Self> {
        let git = Self(root);
        let top = git.read(&["rev-parse", "--show-toplevel"], 4096)?;
        (root.to_str()? == top.strip_suffix('\n')?).then_some(git)
    }

    fn read(&self, args: &[&str], limit: u64) -> Option<String> {
        let bytes = continuation::read_local_git(self.0, args, limit).ok()?;
        String::from_utf8(bytes).ok()
    }

    fn commit(&self, revision: &str) -> bool {
        exact_oid(revision)
            && self
                .read(
                    &["rev-parse", "--verify", &format!("{revision}^{{commit}}")],
                    128,
                )
                .is_some_and(|text| text.strip_suffix('\n') == Some(revision))
    }

    fn blob(&self, revision: &str, file: &str) -> Option<(String, String)> {
        let entry = self.read(&["ls-tree", "-z", revision, "--", &literal(file)], 4096)?;
        let (metadata, actual_file) = entry.strip_suffix('\0')?.split_once('\t')?;
        let (kind, oid) = metadata.rsplit_once(' ')?;
        if actual_file != file || !matches!(kind, "100644 blob" | "100755 blob") {
            return None;
        }
        let bytes = self.read(&["cat-file", "blob", oid], SOURCE_BYTES)?;
        if bytes.contains('\0') {
            return None;
        }
        Some((oid.to_owned(), bytes))
    }
}

fn exact_oid(revision: &str) -> bool {
    matches!(revision.len(), 40 | 64)
        && revision
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

fn literal(path: &str) -> String {
    format!(":(top,literal){path}")
}

fn topic_view(topic: &Topic, scope: &Scope<'_>, git: Option<&Git<'_>>) -> Value {
    let decisions = topic
        .decisions
        .iter()
        .filter_map(|decision| {
            let source = &decision.source;
            if !scope.permits(&source.path) {
                return None;
            }
            let blob = git
                .filter(|git| git.commit(&source.commit))
                .and_then(|git| git.blob(&source.commit, &source.path));
            Some(match blob {
                Some((oid, _)) => {
                    let mut value = json!(decision);
                    value["source"] = json!({"file":source.path,"commit":source.commit,"blob":oid});
                    value
                }
                None if exact_oid(&source.commit) => {
                    json!({"id":decision.id,"state":"source_unavailable",
                           "source":{"file":source.path,"commit":source.commit}})
                }
                None => json!({"id":decision.id,"state":"source_unavailable"}),
            })
        })
        .collect::<Vec<_>>();
    // A topic whose decision sources are all outside this recipient's scope
    // cannot cause even its terms or companion revisions to be disclosed.
    if decisions.is_empty() {
        return json!({"state":"unavailable"});
    }
    let keywords = topic
        .keywords
        .iter()
        .flat_map(|keyword| terms(keyword))
        .collect();
    let clues = git.map_or_else(
        || json!({"state":"unavailable"}),
        |git| source_clues(git, scope, &topic.companions, &keywords),
    );
    json!({"id":topic.id,"decisions":decisions,"sourceClues":clues})
}

fn score(text: &str, keywords: &BTreeSet<String>) -> usize {
    let lowercase = text.to_ascii_lowercase();
    keywords
        .iter()
        .filter(|word| lowercase.contains(*word))
        .count()
}

fn source_clues(
    git: &Git<'_>,
    scope: &Scope<'_>,
    companions: &[Companion],
    keywords: &BTreeSet<String>,
) -> Value {
    let mut overlap = BTreeMap::<String, usize>::new();
    let revisions = companions
        .iter()
        .filter_map(|companion| {
            if !git.commit(&companion.base) || !git.commit(&companion.head) {
                return Some(json!({"state":"source_unavailable"}));
            }
            let Some(changed) = git.read(
                &[
                    "diff",
                    "--name-only",
                    "-z",
                    "--no-ext-diff",
                    "--no-textconv",
                    "--no-renames",
                    &companion.base,
                    &companion.head,
                    "--",
                ],
                GIT_OUTPUT_BYTES,
            ) else {
                return Some(json!({"state":"unavailable"}));
            };
            let paths = changed
                .split_terminator('\0')
                .filter(|name| scope.permits(name))
                .collect::<Vec<_>>();
            if paths.len() > DIFF_FILES {
                return Some(json!({"state":"too_many_paths"}));
            }
            let mut selected = Vec::new();
            let mut changed_checks = Vec::new();
            for name in paths {
                let Some((_, content)) = git
                    .blob(&companion.head, name)
                    .or_else(|| git.blob(&companion.base, name))
                else {
                    continue;
                };
                let relevance = score(name, keywords) + score(&content, keywords);
                if relevance > 0 {
                    selected.push((relevance, name));
                    *overlap.entry(name.to_owned()).or_default() += 1;
                    if test_path(name) && git.blob(&companion.head, name).is_some() {
                        changed_checks.push((relevance, name));
                    }
                }
            }
            if selected.is_empty() {
                return None;
            }
            selected.sort_by_key(|(count, name)| (std::cmp::Reverse(*count), *name));
            changed_checks.sort_by_key(|(count, name)| (std::cmp::Reverse(*count), *name));
            let paths = selected
                .into_iter()
                .take(4)
                .map(|(_, name)| name)
                .collect::<Vec<_>>();
            Some(
                json!({"state":"current","base":companion.base,"head":companion.head,"paths":paths,
            "focusedChecks":{"commit":companion.head,"paths":changed_checks.into_iter()
                .take(CHECK_FILES).map(|(_, name)| name).collect::<Vec<_>>()}}),
            )
        })
        .collect::<Vec<_>>();
    let overlap = overlap
        .into_iter()
        .filter(|(_, count)| *count > 1)
        .map(|(path, _)| path)
        .take(4)
        .collect::<Vec<_>>();
    json!({"state":"current","companions":revisions,"overlap":overlap,
           "focusedChecks":focused_checks(git, scope, keywords),
           "meaning":"source clues for inspection; matching paths do not establish behavior or a passed check"})
}

fn focused_checks(git: &Git<'_>, scope: &Scope<'_>, keywords: &BTreeSet<String>) -> Value {
    let Some(head) = git.read(&["rev-parse", "--verify", "HEAD^{commit}"], 128) else {
        return json!({"state":"unavailable"});
    };
    let head = head.trim_end_matches('\n');
    if !git.commit(head) {
        return json!({"state":"unavailable"});
    }
    let scopes = scope
        .observe
        .iter()
        .filter_map(|value| {
            if value == "**" {
                Some(":(top)**".to_owned())
            } else {
                let prefix = value.strip_suffix("/**").unwrap_or(value);
                continuation::validate_source_path(prefix)
                    .ok()
                    .map(|_| literal(prefix))
            }
        })
        .collect::<Vec<_>>();
    if scopes.is_empty() {
        return json!({"state":"unavailable"});
    }
    let mut args = vec!["ls-tree", "-r", "-z", "--name-only", head, "--"];
    args.extend(scopes.iter().map(String::as_str));
    let Some(listed) = git.read(&args, GIT_OUTPUT_BYTES) else {
        return json!({"state":"unavailable"});
    };
    let mut candidates = listed
        .split_terminator('\0')
        .filter(|name| scope.permits(name) && test_path(name))
        .collect::<Vec<_>>();
    candidates.sort_by_key(|name| (std::cmp::Reverse(score(name, keywords)), *name));
    let mut paths = candidates
        .into_iter()
        .take(24)
        .filter_map(|name| {
            let (_, content) = git.blob(head, name)?;
            let relevance = score(name, keywords) + score(&content, keywords);
            (relevance > 0).then(|| (relevance, name.to_owned()))
        })
        .collect::<Vec<_>>();
    paths.sort_by_key(|(relevance, name)| (std::cmp::Reverse(*relevance), name.clone()));
    json!({"state":"candidates","commit":head,
           "paths":paths.into_iter().take(CHECK_FILES).map(|(_, path)| path).collect::<Vec<_>>()})
}

fn test_path(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    path.split('/')
        .any(|part| matches!(part, "test" | "tests" | "spec" | "specs" | "__tests__"))
        || name.contains(".test.")
        || name.contains(".spec.")
        || name.starts_with("test_")
        || name.contains("_test.")
        || name.contains("_tests.")
}
