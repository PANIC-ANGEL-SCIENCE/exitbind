// Selects current approved product decisions and bounded local Git clues.
// Refuses unscoped source reads; see `src/project/context.rs`.
//! Advisory product context for the ordinary Lead and Work recipient views.

use super::{continuation, path};
use crate::{config::Loaded, evidence::hash};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    cell::{Cell, OnceCell},
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

const REGISTRY_BYTES: u64 = 32 * 1024;
const DELIVERY_BYTES: usize = 4 * 1024;
const GIT_OUTPUT_BYTES: u64 = 32 * 1024;
const HUNK_FILES: usize = 16;
const GIT_CALLS: usize = 256;
const GIT_TOTAL_BYTES: u64 = 512 * 1024;
const HUNK_BYTES: u64 = 12 * 1024;
const HUNK_INPUT_BYTES: u64 = 2 * 1024 * 1024;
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    line: Option<u32>,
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
        let digest = hash::value(&value);
        value["selectionSha256"] = json!(digest);
        let mut trimmed = false;
        while serde_json::to_vec(&value)
            .map_err(|_| "product context is invalid")?
            .len()
            > DELIVERY_BYTES
        {
            if !omit_last_regression_checks(&mut value["topics"])
                && !omit_last_source_clues(&mut value["topics"])
            {
                return Err("matching product context exceeds the delivery bound");
            }
            trimmed = true;
        }
        if trimmed {
            // The old digest occupied the same bytes. Rebind the final view.
            if let Some(object) = value.as_object_mut() {
                object.remove("selectionSha256");
            }
            value["selectionSha256"] = json!(hash::value(&value));
        }
        Ok(Some(value))
    };
    match current() {
        Ok(value) => value,
        Err(reason) => Some(json!({"state":"unavailable","reason":reason})),
    }
}

fn omit_last_regression_checks(topics: &mut Value) -> bool {
    let Some(topics) = topics.as_array_mut() else {
        return false;
    };
    for topic in topics.iter_mut().rev() {
        let Some(decisions) = topic["decisions"].as_array_mut() else {
            continue;
        };
        if decisions
            .iter_mut()
            .rev()
            .filter_map(Value::as_object_mut)
            .any(|decision| decision.remove("regressionChecks").is_some())
        {
            topic["sourceClues"]["coverage"] = json!("partial");
            return true;
        }
    }
    false
}

fn omit_last_source_clues(topics: &mut Value) -> bool {
    let Some(topics) = topics.as_array_mut() else {
        return false;
    };
    for topic in topics.iter_mut().rev() {
        if topic["sourceClues"]["state"] == "current" {
            topic["sourceClues"] = json!({"state":"unavailable",
                "reason":"optional source clues omitted at the delivery bound"});
            return true;
        }
    }
    false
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
        let explicit = identifiers(task).any(|word| {
            word.to_lowercase() == topic.id.to_lowercase()
                || topic
                    .decisions
                    .iter()
                    .any(|id| word.to_lowercase() == id.id.to_lowercase())
        });
        let score = topic
            .keywords
            .iter()
            .filter(|keyword| {
                let acronym = keyword.chars().any(|c| c.is_ascii_uppercase())
                    && keyword
                        .chars()
                        .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit());
                let keyword = terms(keyword);
                (keyword.len() > 1
                    || keyword
                        .iter()
                        .any(|word| !acronym && (word.chars().count() >= 4 || !word.is_ascii())))
                    && keyword.is_subset(&task_terms)
            })
            .count()
            + usize::from(explicit) * 9;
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
                && decision
                    .source
                    .line
                    .map_or(true, |line| (1..=1_000_000).contains(&line))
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
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| (2..=40).contains(&word.chars().count()))
        .map(str::to_lowercase)
        .collect()
}

fn identifiers(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric() && c != '-' && c != '_')
        .filter(|word| {
            word.len() <= 80
                && word
                    .chars()
                    .any(|c| c == '-' || c == '_' || c.is_ascii_digit())
        })
}

struct Scope<'a> {
    root: &'a Path,
    observe: &'a [String],
}

impl Scope<'_> {
    fn git_paths(&self) -> Vec<String> {
        self.observe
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
            .collect()
    }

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

struct Git<'a> {
    root: &'a Path,
    attempts: Cell<usize>,
    bytes: Cell<u64>,
    bounded: Cell<bool>,
    head: OnceCell<Option<String>>,
}

impl<'a> Git<'a> {
    fn at(root: &'a Path) -> Option<Self> {
        let git = Self {
            root,
            attempts: Cell::new(0),
            bytes: Cell::new(0),
            bounded: Cell::new(false),
            head: OnceCell::new(),
        };
        let top = git.read(&["rev-parse", "--show-toplevel"], 4096)?;
        if root.to_str()? != top.strip_suffix('\n')? {
            return None;
        }
        // Git history simplifies an unavailable parent into an apparent root,
        // which does not prove that that commit changed this permitted path.
        if git.read(&["rev-parse", "--is-shallow-repository"], 16)? != "false\n" {
            return None;
        }
        let grafts = git.read(&["rev-parse", "--git-path", "info/grafts"], 4096)?;
        match std::fs::symlink_metadata(root.join(grafts.strip_suffix('\n')?)) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Some(git),
            _ => None,
        }
    }

    fn read(&self, args: &[&str], limit: u64) -> Option<String> {
        // Charge requested output plus one overflow probe, even on truncation.
        // Bounds remain finite if every candidate is unreadable or oversized.
        let limit = limit.min(GIT_TOTAL_BYTES.saturating_sub(self.bytes.get() + 1));
        if limit == 0 || self.attempts.get() >= GIT_CALLS {
            self.bounded.set(true);
            return None;
        }
        self.attempts.set(self.attempts.get() + 1);
        let bytes = continuation::read_local_git(self.root, args, limit);
        match bytes {
            Ok(bytes) => {
                self.bytes.set(self.bytes.get() + bytes.len() as u64);
                String::from_utf8(bytes).ok()
            }
            Err(_) => {
                self.bytes.set(self.bytes.get() + limit + 1);
                self.bounded.set(true);
                None
            }
        }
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

    fn head(&self) -> Option<&str> {
        self.head
            .get_or_init(|| {
                let value = self.read(&["rev-parse", "--verify", "HEAD^{commit}"], 128)?;
                let revision = value.strip_suffix('\n')?;
                self.commit(revision).then(|| revision.to_owned())
            })
            .as_deref()
    }

    fn blob_id(&self, revision: &str, file: &str) -> Option<String> {
        let entry = self.read(&["ls-tree", "-z", revision, "--", &literal(file)], 4096)?;
        let (metadata, actual_file) = entry.strip_suffix('\0')?.split_once('\t')?;
        let (kind, oid) = metadata.rsplit_once(' ')?;
        if actual_file != file || !exact_oid(oid) || !matches!(kind, "100644 blob" | "100755 blob")
        {
            return None;
        }
        // A tree entry alone does not establish that its referenced object
        // exists locally. The continuation Git reader disables lazy fetch.
        let kind = self.read(&["cat-file", "-t", oid], 32)?;
        (kind == "blob\n").then(|| oid.to_owned())
    }

    fn blob(&self, oid: &str) -> Option<String> {
        let size: u64 = self
            .read(&["cat-file", "-s", oid], 32)?
            .trim()
            .parse()
            .ok()?;
        if size > SOURCE_BYTES {
            self.bounded.set(true);
            return None;
        }
        let bytes = self.read(&["cat-file", "blob", oid], SOURCE_BYTES)?;
        (!bytes.contains('\0')).then_some(bytes)
    }

    fn path_revision(&self, head: &str, file: &str) -> Option<String> {
        let revision = self.read(
            &[
                "log",
                "-1",
                "--format=%H",
                "--no-decorate",
                "--no-notes",
                "--no-show-signature",
                head,
                "--",
                &literal(file),
            ],
            128,
        )?;
        let revision = revision.trim_end_matches('\n');
        exact_oid(revision).then(|| revision.to_owned())
    }

    fn path_anchor(&self, head: &str, file: &str) -> Option<Value> {
        let oid = self.blob_id(head, file)?;
        let revision = self.path_revision(head, file)?;
        let proven = self.blob_id(&revision, file)?;
        (oid == proven).then(|| json!({"path":file,"commit":revision,"blob":oid}))
    }

    fn hunk(&self, companion: &Companion, file: &str) -> Option<String> {
        // Limit input preparation as well as subprocess output. An enormous
        // object cannot silently become a full diff just because its few changed
        // lines fit the output budget. Missing objects are not fetched.
        let bounds = [
            self.blob_id(&companion.base, file),
            self.blob_id(&companion.head, file),
        ];
        let mut total = 0u64;
        for oid in bounds.iter().flatten() {
            let bytes: u64 = self
                .read(&["cat-file", "-s", oid], 32)?
                .trim()
                .parse()
                .ok()?;
            total = total.checked_add(bytes)?;
        }
        if total == 0 || total > HUNK_INPUT_BYTES {
            return None;
        }
        // Only pass regular known blobs to Git. New/deleted entries get a
        // bounded sample if small; their metadata remains a scoped path clue.
        match (&bounds[0], &bounds[1]) {
            (Some(old), Some(new)) => self.read(
                &[
                    "diff",
                    "--no-ext-diff",
                    "--no-textconv",
                    "--unified=2",
                    old,
                    new,
                ],
                HUNK_BYTES,
            ),
            (None, Some(oid)) | (Some(oid), None) => {
                self.read(&["cat-file", "blob", oid], HUNK_BYTES)
            }
            _ => None,
        }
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
    let mut linked_checks = LinkedChecks {
        remaining_lookups: CHECK_FILES,
        current_files: Vec::new(),
    };
    let decisions = topic
        .decisions
        .iter()
        .filter_map(|decision| {
            let source = &decision.source;
            if !scope.permits(&source.path) {
                return None;
            }
            let provenance = git
                .filter(|git| git.commit(&source.commit))
                .and_then(|git| Some((git, git.path_anchor(&source.commit, &source.path)?)));
            Some(match provenance {
                Some((git, anchor)) => {
                    let mut value = json!(decision);
                    value["source"] =
                        json!({"file":source.path,"commit":anchor["commit"],"blob":anchor["blob"]});
                    if let Some(line) = source.line {
                        value["source"]["line"] = json!(line);
                    }
                    if matches!(decision.state, DecisionState::Accepted) {
                        if let Some(checks) =
                            regression_checks(git, scope, source, &anchor, &mut linked_checks)
                        {
                            value["regressionChecks"] = checks;
                        }
                    }
                    value
                }
                None => json!({"id":decision.id,"state":"source_unavailable",
                               "source":{"file":source.path}}),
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
        || json!({"state":"unavailable","reason":"local history cannot establish path revisions"}),
        |git| source_clues(git, scope, &topic.companions, &keywords, &linked_checks),
    );
    json!({"id":topic.id,"decisions":decisions,"sourceClues":clues})
}

struct LinkedChecks {
    remaining_lookups: usize,
    current_files: Vec<String>,
}

fn regression_checks(
    git: &Git<'_>,
    scope: &Scope<'_>,
    source: &Source,
    anchor: &Value,
    budget: &mut LinkedChecks,
) -> Option<Value> {
    if !(source.path.ends_with(".md") || source.path.ends_with(".markdown")) {
        return None;
    }
    let line = source.line?.checked_sub(1)? as usize;
    let note_blob = anchor["blob"].as_str()?;
    let note = git.blob(note_blob)?;
    let mut seen = BTreeSet::new();
    let mut links = markdown_line_destinations(&note, line)?
        .into_iter()
        .filter_map(|destination| check_destination(&source.path, destination))
        .filter(|(file, _)| scope.permits(file))
        .filter(|link| seen.insert(link.clone()))
        .take(budget.remaining_lookups + 1)
        .peekable();
    links.peek()?;

    // Compare committed bytes by metadata. The target can be large, and
    // reading its content here would compete with the ordinary clue budget.
    let head = git
        .head()
        .filter(|head| git.blob_id(head, &source.path).as_deref() == Some(note_blob));
    let mut references = Vec::new();
    let mut incomplete = false;
    for (file, line) in links {
        if budget.remaining_lookups == 0 {
            incomplete = true;
            break;
        }
        budget.remaining_lookups -= 1;
        let current = head.and_then(|head| {
            let recorded = git.path_anchor(&source.commit, &file)?;
            let current_blob = git.blob_id(head, &file)?;
            (recorded["blob"] == current_blob).then_some(recorded)
        });
        if let Some(current) = current {
            budget.current_files.push(file.clone());
            // Work transport reserves the generic path key. Use the same
            // file/commit/blob shape as the decision's own source.
            let mut reference =
                json!({"file":file,"commit":current["commit"],"blob":current["blob"]});
            if let Some(line) = line {
                reference["line"] = json!(line);
            }
            references.push(reference);
        } else {
            incomplete = true;
        }
    }
    let state = if references.is_empty() {
        "unavailable"
    } else if incomplete {
        "partial"
    } else {
        "current"
    };
    Some(json!({"state":state,"references":references}))
}

fn markdown_line_destinations(note: &str, line: usize) -> Option<Vec<&str>> {
    let mut fence = None;
    let mut commented = false;
    for (index, text) in note.lines().take(line + 1).enumerate() {
        let marker = markdown_fence(text);
        if let Some((open, length)) = fence {
            if marker.is_some_and(|(byte, count, tail)| {
                byte == open && count >= length && tail.trim().is_empty()
            }) {
                fence = None;
            }
            continue;
        }
        if !commented {
            if let Some((byte, count, tail)) = marker {
                if byte != b'`' || !tail.contains('`') {
                    fence = Some((byte, count));
                    continue;
                }
            }
        }
        let links = markdown_destinations(text, &mut commented);
        if index == line {
            return Some(links.collect());
        }
        // Scan preceding lines only to track whether a comment is still open.
        links.for_each(drop);
    }
    None
}

fn markdown_fence(line: &str) -> Option<(u8, usize, &str)> {
    let text = line.trim_start_matches(' ');
    let byte = *text.as_bytes().first()?;
    if line.len() - text.len() > 3 || !matches!(byte, b'`' | b'~') {
        return None;
    }
    let count = text
        .bytes()
        .take_while(|&candidate| candidate == byte)
        .count();
    (count >= 3).then(|| (byte, count, &text[count..]))
}

// Recognize bare inline destinations in prose. Reference-style links, images,
// escaped labels, code spans and link titles are outside this subset.
fn markdown_destinations<'note, 'state>(
    mut rest: &'note str,
    commented: &'state mut bool,
) -> impl Iterator<Item = &'note str> + 'state
where
    'note: 'state,
{
    std::iter::from_fn(move || loop {
        if *commented {
            let (_, after) = rest.split_once("-->")?;
            *commented = false;
            rest = after;
        }
        let start = rest.find(['[', '`', '\\', '<'])?;
        let (prefix, marker) = rest.split_at(start);
        rest = &marker[1..];
        match marker.as_bytes()[0] {
            b'<' => {
                if let Some(after) = marker.strip_prefix("<!--") {
                    *commented = true;
                    rest = after;
                }
            }
            b'\\' => {
                rest = rest
                    .char_indices()
                    .nth(1)
                    .map_or("", |(index, _)| &rest[index..])
            }
            b'`' => {
                let count = marker.bytes().take_while(|&byte| byte == b'`').count();
                let body = &marker[count..];
                rest = body
                    .match_indices(&marker[..count])
                    .find(|&(index, _)| {
                        body.as_bytes().get(index + count) != Some(&b'`')
                            && index
                                .checked_sub(1)
                                .and_then(|previous| body.as_bytes().get(previous))
                                != Some(&b'`')
                    })
                    .map_or("", |(index, _)| &body[index + count..]);
            }
            b'[' => {
                let end = rest.find(['[', ']', '<', '`', '\\'])?;
                if rest.as_bytes()[end] == b'[' {
                    rest = &rest[end + 1..];
                    continue;
                }
                if end == 0 || prefix.ends_with('!') || !rest[end..].starts_with("](") {
                    continue;
                }
                let Some((destination, after)) = rest[end + 2..].split_once(')') else {
                    continue;
                };
                if destination.contains("<!--") {
                    continue;
                }
                rest = after;
                return Some(destination);
            }
            _ => unreachable!(),
        }
    })
}

fn check_destination(source: &str, destination: &str) -> Option<(String, Option<u32>)> {
    let (target, line) = if let Some((target, fragment)) = destination.split_once('#') {
        let digits = fragment.strip_prefix('L')?;
        if !digits.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        let line = digits.parse::<u32>().ok()?;
        if !(1..=1_000_000).contains(&line) {
            return None;
        }
        (target, Some(line))
    } else {
        (destination, None)
    };
    if target
        .chars()
        .any(|c| c.is_whitespace() || c.is_control() || "%?<>():\\".contains(c))
    {
        return None;
    }
    let mut components: Vec<_> = source
        .rsplit_once('/')
        .map_or_else(Vec::new, |(parent, _)| parent.split('/').collect());
    for part in target.split('/') {
        match part {
            "" => return None,
            "." => continue,
            ".." => {
                components.pop()?;
            }
            normal => components.push(normal),
        }
    }
    let file = components.join("/");
    test_path(&file).then_some((file, line))
}

fn score(text: &str, keywords: &BTreeSet<String>) -> usize {
    terms(text).intersection(keywords).count()
}

fn source_clues(
    git: &Git<'_>,
    scope: &Scope<'_>,
    companions: &[Companion],
    keywords: &BTreeSet<String>,
    linked_checks: &LinkedChecks,
) -> Value {
    let mut shared_counts = BTreeMap::<String, usize>::new();
    let pathspecs = scope.git_paths();
    let mut partial = pathspecs.is_empty();
    let comparisons = companions
        .iter()
        .filter_map(|companion| {
            if !git.commit(&companion.base) || !git.commit(&companion.head) {
                partial = true;
                return None;
            }
            if pathspecs.is_empty() {
                return None;
            }
            let mut args = vec![
                "diff",
                "--name-only",
                "-z",
                "--no-ext-diff",
                "--no-textconv",
                "--no-renames",
                &companion.base,
                &companion.head,
                "--",
            ];
            args.extend(pathspecs.iter().map(String::as_str));
            let Some(changed) = git.read(&args, GIT_OUTPUT_BYTES) else {
                partial = true;
                return None;
            };
            let paths: Vec<_> = changed
                .split_terminator('\0')
                .filter(|name| scope.permits(name))
                .map(|name| {
                    *shared_counts.entry(name.to_owned()).or_default() += 1;
                    name.to_owned()
                })
                .collect();
            // Do not expose private-only companion revisions or path counts.
            (!paths.is_empty()).then_some((companion, paths))
        })
        .collect::<Vec<_>>();

    let mut overlap = shared_counts
        .iter()
        .filter(|(_, n)| **n > 1)
        .map(|(name, n)| (*n, name))
        .collect::<Vec<_>>();
    overlap.sort_by_key(|(n, name)| (std::cmp::Reverse(*n), *name));
    let overlap: Vec<_> = overlap.into_iter().take(4).map(|(_, name)| name).collect();

    let revisions = comparisons
        .into_iter()
        .map(|(companion, mut paths)| {
            let priority = |name: &str| {
                (
                    shared_counts[name] > 1,
                    test_path(name),
                    score(name, keywords),
                )
            };
            paths.sort_by(|a, b| priority(b).cmp(&priority(a)).then(a.cmp(b)));
            partial |= paths.len() > HUNK_FILES;
            let mut selected = Vec::new();
            let mut changed_checks = Vec::new();
            for name in paths.iter().take(HUNK_FILES) {
                let (shared, check, filename) = priority(name);
                let hunk = git.hunk(companion, name);
                partial |= hunk.is_none();
                let relevance = hunk.as_deref().map_or(0, |hunk| score(hunk, keywords));
                let candidate = (shared, filename + relevance, name);
                if shared || filename + relevance > 0 {
                    selected.push(candidate);
                }
                if check && git.blob_id(&companion.head, name).is_some() {
                    changed_checks.push((filename + relevance, name));
                }
            }
            selected.sort_by(|a, b| (b.0, b.1).cmp(&(a.0, a.1)).then(a.2.cmp(b.2)));
            changed_checks.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(b.1)));
            let paths = selected
                .into_iter()
                .take(4)
                .map(|(_, _, name)| name)
                .collect::<Vec<_>>();
            let checked: Vec<_> = changed_checks
                .into_iter()
                .take(CHECK_FILES)
                .filter_map(|(_, name)| {
                    let anchor = git.path_anchor(&companion.head, name);
                    partial |= anchor.is_none();
                    anchor
                })
                .collect();
            // A visible diff across A..C does not authorize disclosing C.
            // A nominal endpoint is only a path-supported clue if an included
            // permitted path was actually changed at that endpoint.
            let supported = |rev: &str| {
                paths
                    .iter()
                    .any(|path| git.path_revision(rev, path).as_deref() == Some(rev))
            };
            let base_supported = supported(&companion.base);
            let head_supported = supported(&companion.head)
                || checked
                    .iter()
                    .any(|reference| reference["commit"] == companion.head);
            let mut details = json!({"state":"current","paths":paths,
                "focusedChecks":check_projection(checked)});
            if base_supported {
                details["base"] = json!(companion.base);
            }
            if head_supported {
                details["head"] = json!(companion.head);
            }
            if !base_supported || !head_supported {
                partial = true;
                let refs = paths
                    .iter()
                    .take(1)
                    .map(|path| {
                        json!({"path":path,
                        "before":git.path_anchor(&companion.base, path),
                        "after":git.path_anchor(&companion.head, path)})
                    })
                    .collect::<Vec<_>>();
                details["pathReferences"] = json!(refs);
            }
            details
        })
        .collect::<Vec<_>>();
    let checks = focused_checks(git, scope, keywords, &linked_checks.current_files);
    json!({"state":"current","coverage":if partial || git.bounded.get() {"partial"} else {"bounded"},
           "companions":revisions,"overlap":overlap,"focusedChecks":checks,
           "meaning":"source clues for inspection; matching paths do not establish behavior or a passed check"})
}

fn focused_checks(
    git: &Git<'_>,
    scope: &Scope<'_>,
    keywords: &BTreeSet<String>,
    already_linked: &[String],
) -> Value {
    let limit = CHECK_FILES.saturating_sub(already_linked.len());
    if limit == 0 {
        return check_projection(Vec::new());
    }
    let Some(head) = git.head() else {
        return json!({"state":"unavailable"});
    };
    let scopes = scope.git_paths();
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
        .filter(|name| {
            scope.permits(name)
                && test_path(name)
                && !already_linked.iter().any(|linked| linked == name)
        })
        .collect::<Vec<_>>();
    candidates.sort_by_key(|name| (std::cmp::Reverse(score(name, keywords)), *name));
    let mut paths = candidates
        .into_iter()
        .take(24)
        .filter_map(|name| {
            let oid = git.blob_id(head, name)?;
            let filename = score(name, keywords);
            let relevance = filename
                + git
                    .blob(&oid)
                    .map_or(0, |content| score(&content, keywords));
            (relevance > 0).then_some((relevance, name, oid))
        })
        .collect::<Vec<_>>();
    paths.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(b.1)));
    let references = paths
        .into_iter()
        .take(limit)
        .filter_map(|(_, file, _)| git.path_anchor(head, file))
        .collect();
    check_projection(references)
}

fn check_projection(references: Vec<Value>) -> Value {
    let Some(first) = references.first() else {
        return json!({"state":"empty","paths":[]});
    };
    let anchor = references
        .iter()
        .all(|reference| reference["commit"] == first["commit"])
        .then(|| first["commit"].clone());
    let mut value = json!({"state":"candidates",
        "paths":references.iter().map(|reference| reference["path"].clone()).collect::<Vec<_>>(),
        "references":references});
    if let Some(anchor) = anchor {
        value["commit"] = anchor;
    }
    value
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
