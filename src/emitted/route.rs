// Builds and renders typed executable routes.
// Marks an unresolved complete route unavailable; see `src/emitted.rs`.
//! The typed route: the one value a route-carrying surface accepts. A route
//! is built here from its command words and the configuration it reads, and
//! leaves this module only through its renderers: the full argv, the bounded
//! argv with its same-executable and same-configuration flags, the argv
//! suffix, and the shell line. A surface that takes a [`Route`] cannot be
//! handed a command string built elsewhere.

use serde_json::{json, Value};
use std::path::Path;

/// Complete already-rendered typed routes for a public step response. User
/// evidence is not passed here; the caller selects only route-bearing views.
pub(crate) fn complete_known(value: &mut Value, config: &Path) -> bool {
    let mut complete = true;
    match value {
        Value::Object(object) => {
            let same_executable = object
                .get("sameExecutableRequired")
                .and_then(Value::as_bool);
            let same_config = object.get("sameConfigRequired").and_then(Value::as_bool);
            if let (Some(needs_executable), Some(needs_config)) = (same_executable, same_config) {
                let key = if object.get("argv").is_some_and(Value::is_array) {
                    Some("argv")
                } else if object.get("command").is_some_and(Value::is_array) {
                    Some("command")
                } else {
                    None
                };
                if let Some(key) = key {
                    let argv = object[key].as_array().expect("checked array");
                    let mut words = argv
                        .iter()
                        .map(Value::as_str)
                        .map(|v| v.map(str::to_owned))
                        .collect::<Option<Vec<_>>>();
                    if let Some(words) = words.as_mut().filter(|words| !words.is_empty()) {
                        if needs_config && words.last().map(String::as_str) == Some("--config") {
                            if let Some(path) = config.to_str() {
                                words.push(path.to_owned());
                                object.insert("sameConfigRequired".into(), json!(false));
                            }
                        }
                        if needs_executable {
                            if let Ok(executable) = super::executable() {
                                words.insert(0, executable);
                                object.insert("sameExecutableRequired".into(), json!(false));
                            }
                        }
                        if object["sameConfigRequired"] == false
                            && object["sameExecutableRequired"] == false
                        {
                            object.insert(key.into(), json!(words));
                        } else {
                            complete = false;
                            object.remove(key);
                            object.insert("available".into(), json!(false));
                            object.insert(
                                "unavailableReason".into(),
                                json!("complete route unavailable"),
                            );
                        }
                    } else {
                        complete = false;
                        object.remove(key);
                        object.insert("available".into(), json!(false));
                        object.insert(
                            "unavailableReason".into(),
                            json!("complete route unavailable"),
                        );
                    }
                } else if object.contains_key("argv") || object.contains_key("command") {
                    complete = false;
                    object.remove("argv");
                    if object.get("command").is_some_and(Value::is_null) {
                        object.remove("command");
                    }
                    object.insert("available".into(), json!(false));
                    object.insert(
                        "unavailableReason".into(),
                        json!("complete route unavailable"),
                    );
                }
            }
            for child in object.values_mut() {
                complete &= complete_known(child, config);
            }
        }
        Value::Array(values) => {
            for child in values {
                complete &= complete_known(child, config);
            }
        }
        _ => {}
    }
    complete
}

/// Omit whole typed commands when their complete paths do not fit a public
/// view. Never leave an argv prefix for the reader to mistake for a command.
pub(crate) fn omit_commands(value: &mut Value) {
    match value {
        Value::Object(object) => {
            if object
                .get("sameExecutableRequired")
                .is_some_and(Value::is_boolean)
                && object
                    .get("sameConfigRequired")
                    .is_some_and(Value::is_boolean)
            {
                let omitted = object.remove("argv").is_some()
                    | object.get("command").is_some_and(Value::is_array);
                if object.get("command").is_some_and(Value::is_array) {
                    object.remove("command");
                }
                if omitted {
                    object.insert("available".into(), json!(false));
                    object.insert(
                        "unavailableReason".into(),
                        json!("complete route omitted at the response bound"),
                    );
                }
            }
            for child in object.values_mut() {
                omit_commands(child);
            }
        }
        Value::Array(values) => values.iter_mut().for_each(omit_commands),
        _ => {}
    }
}

/// A command the product prints for a role to run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Route {
    /// The executable a printed form names; `None` is the one this process
    /// runs as.
    executable: Option<String>,
    words: Vec<String>,
    /// `Some` when the route ends in `--config` and a configuration path.
    config: Option<Config>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Config {
    /// The path as an argv word; `None` when it is not UTF-8.
    exact: Option<String>,
    /// The path as shell text, lossy when it is not UTF-8.
    display: String,
}

/// A rendered route and the flags for restoring its executable and configuration.
#[derive(Clone, Debug)]
pub(crate) struct Bounded {
    argv: Value,
    same_config: bool,
    same_executable: bool,
}

impl Bounded {
    /// The bounded argv (null when no route is available).
    pub(crate) fn argv_value(&self) -> &Value {
        &self.argv
    }

    /// Whether the reader must append `--config`'s value.
    pub(crate) fn needs_config(&self) -> bool {
        self.same_config
    }

    /// Whether the reader must prepend the executable.
    pub(crate) fn needs_executable(&self) -> bool {
        self.same_executable
    }

    /// `{"argv", "sameConfigRequired", "sameExecutableRequired"}`.
    pub(crate) fn argv_json(&self) -> Value {
        json!({"argv": self.argv_value(), "sameConfigRequired": self.needs_config(),
            "sameExecutableRequired": self.needs_executable()})
    }

    /// The same object with the argv under `command`.
    pub(crate) fn command_json(&self) -> Value {
        json!({"command": self.argv_value(), "sameConfigRequired": self.needs_config(),
            "sameExecutableRequired": self.needs_executable()})
    }
}

impl Route {
    /// A route of these command words, run by this process's executable.
    pub(crate) fn new<I, S>(words: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        Self {
            executable: None,
            words: words.into_iter().map(Into::into).collect(),
            config: None,
        }
    }

    /// A route read back from an argv this module rendered, with the
    /// executable it names first. Only the fill route and the bounded views
    /// re-render a printed route; nothing else parses one.
    pub(crate) fn printed(argv: &[String]) -> Result<Self, String> {
        let (executable, words) = argv.split_first().ok_or("printed route is empty")?;
        Ok(Self {
            executable: Some(executable.clone()),
            words: words.to_vec(),
            config: None,
        })
    }

    /// A printed suffix (no executable) read back to be bounded again; it
    /// ends with `--config` and takes `config` as its value.
    pub(crate) fn reprinted(mut suffix: Vec<String>, config: &Path) -> Result<Self, String> {
        if suffix.last().map(String::as_str) != Some("--config") {
            return Err("printed route does not end with --config".into());
        }
        suffix.pop();
        Ok(Self::new(suffix).config(config))
    }

    /// Name `executable`, one this process resolved through
    /// [`super::executable`] or [`super::canonical_executable`], so a batch of
    /// routes printed together names the same executable.
    pub(crate) fn run_by(mut self, executable: &str) -> Self {
        self.executable = Some(executable.to_owned());
        self
    }

    /// Name the canonical path of the executable this process runs as.
    pub(crate) fn canonical(self) -> Result<Self, String> {
        Ok(self.run_by(&super::canonical_executable()?))
    }

    /// Append more command words.
    pub(crate) fn words<I, S>(mut self, words: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.words.extend(words.into_iter().map(Into::into));
        self
    }

    /// Add a value option whose name includes its leading dashes. Attach a
    /// value that starts with dashes so the CLI treats it as option data.
    pub(crate) fn option_value(self, name: &str, value: &str) -> Self {
        if value.starts_with("--") {
            self.words([format!("{name}={value}")])
        } else {
            self.words([name, value])
        }
    }

    /// End the route with `--config` and this configuration path.
    pub(crate) fn config(mut self, config: &Path) -> Self {
        self.config = Some(Config {
            exact: config.to_str().map(str::to_owned),
            display: config.display().to_string(),
        });
        self
    }

    /// End the route with `--config` and this configuration text.
    pub(crate) fn config_text(mut self, config: &str) -> Self {
        self.config = Some(Config {
            exact: Some(config.to_owned()),
            display: config.to_owned(),
        });
        self
    }

    fn executable(&self) -> Result<String, String> {
        match &self.executable {
            Some(executable) => Ok(executable.clone()),
            None => super::executable(),
        }
    }

    /// The command words without the executable, ending with `--config` when
    /// the route reads a configuration (its value is left to the reader).
    /// Incomplete on its own: printed only beside the full argv.
    pub(crate) fn partial_suffix(&self) -> Vec<String> {
        let mut suffix = self.words.clone();
        if self.config.is_some() {
            suffix.push("--config".into());
        }
        suffix
    }

    /// The complete argv: executable, words, `--config CONFIG`.
    pub(crate) fn full_argv(&self) -> Result<Vec<String>, String> {
        let mut argv = vec![self.executable()?];
        argv.extend(self.words.iter().cloned());
        if let Some(config) = &self.config {
            argv.push("--config".into());
            argv.push(
                config
                    .exact
                    .clone()
                    .ok_or("configuration path is not valid UTF-8")?,
            );
        }
        Ok(argv)
    }

    /// The argv as a refusal displays it: the executable, or a note that it
    /// is unavailable instead of a command name another executable may
    /// answer, the words, and the configuration path rendered lossily.
    pub(crate) fn shown_argv(&self) -> Vec<String> {
        let mut argv = vec![self
            .executable()
            .unwrap_or_else(|_| "(executable unavailable)".to_owned())];
        argv.extend(self.words.iter().cloned());
        if let Some(config) = &self.config {
            argv.push("--config".into());
            argv.push(config.display.clone());
        }
        argv
    }

    /// Prefer a form within `budget` compact JSON bytes. Legacy consumers
    /// keep the transport-free suffix even when it exceeds that preference.
    /// Use `within_limit` when the caller requires a strict size guarantee.
    pub(crate) fn within(&self, budget: usize) -> Bounded {
        self.within_limit(budget).unwrap_or_else(|| Bounded {
            argv: json!(self.partial_suffix()),
            same_config: self.config.is_some(),
            same_executable: true,
        })
    }

    /// Return a complete or exactly restorable form within `budget` compact
    /// JSON bytes, or `None` when even the transport-free suffix is too large.
    pub(crate) fn within_limit(&self, budget: usize) -> Option<Bounded> {
        let suffix = self.partial_suffix();
        let needs_config = self.config.is_some();
        let config = self.config.as_ref().and_then(|config| config.exact.clone());
        let executable = self.executable().ok();
        let fits = |argv: &[String]| {
            serde_json::to_vec(argv)
                .expect("route argv is serializable")
                .len()
                <= budget
        };
        let bounded = |argv: Vec<String>, same_config: bool, same_executable: bool| Bounded {
            argv: json!(argv),
            same_config,
            same_executable,
        };
        if let Some(executable) = executable.as_ref() {
            let mut argv = vec![executable.clone()];
            argv.extend(suffix.iter().cloned());
            if let Some(config) = config.as_ref() {
                let mut complete = argv.clone();
                complete.push(config.clone());
                if fits(&complete) {
                    return Some(bounded(complete, false, false));
                }
            }
            if fits(&argv) {
                return Some(bounded(argv, needs_config, false));
            }
        }
        if let Some(config) = config.as_ref() {
            let mut with_config = suffix.clone();
            with_config.push(config.clone());
            if fits(&with_config) {
                return Some(bounded(with_config, false, true));
            }
        }
        fits(&suffix).then(|| bounded(suffix, needs_config, true))
    }

    /// The route as one shell line: every word quoted as one shell word, the
    /// executable named as unavailable when it cannot be resolved.
    pub(crate) fn shell_text(&self) -> String {
        let mut rest: Vec<String> = self.words.iter().map(|item| super::word(item)).collect();
        if let Some(config) = &self.config {
            rest.push("--config".into());
            rest.push(super::word(&config.display));
        }
        let rest = rest.join(" ");
        match &self.executable {
            Some(executable) => format!("{} {rest}", super::word(executable)),
            None => super::command_text(&rest),
        }
    }

    /// The route as a POSIX `exec` line for a generated script: the leading
    /// command words plain, a shell parameter (`$1`) double-quoted so the
    /// script passes its own argument, and every other value single-quoted.
    pub(crate) fn exec_line(&self) -> Result<String, String> {
        Ok(format!("exec {}", self.values_quoted_line()?))
    }

    /// The route for POSIX sh with the executable and every value
    /// single-quoted, the leading command words and options plain, and a
    /// shell parameter (`$1`) double-quoted.
    pub(crate) fn values_quoted_line(&self) -> Result<String, String> {
        let quote = crate::presentation::shell_quote;
        let mut line = quote(&self.executable()?);
        let mut leading = true;
        for word in &self.words {
            let parameter =
                word.len() == 2 && word.starts_with('$') && word.as_bytes()[1].is_ascii_digit();
            leading &= !word.is_empty()
                && word
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte == b'-');
            line.push(' ');
            if parameter {
                line.push_str(&format!("\"{word}\""));
            } else if leading {
                line.push_str(word);
            } else {
                line.push_str(&quote(word));
            }
        }
        if let Some(config) = &self.config {
            let exact = config
                .exact
                .as_deref()
                .ok_or("configuration path is not valid UTF-8")?;
            line.push_str(&format!(" --config {}", quote(exact)));
        }
        Ok(line)
    }

    /// The route with every word single-quoted (control characters shown
    /// as escapes), for a printed list of commands to copy.
    pub(crate) fn quoted_line(&self) -> Result<String, String> {
        Ok(self
            .full_argv()?
            .iter()
            .map(|word| crate::presentation::shell_quote(word))
            .collect::<Vec<_>>()
            .join(" "))
    }

    /// A run-ledger read for POSIX sh: the words, `--config=CONFIG`, then
    /// `-- OPERAND`; a value with control bytes is passed through a printf
    /// assignment so the shell receives its exact bytes.
    pub(crate) fn posix_operand_line(&self, operand: &str) -> String {
        let quote = crate::presentation::shell_quote;
        let executable = self.executable().map_or_else(
            |_| "(executable unavailable)".to_owned(),
            |exe| super::word(&exe),
        );
        let words: Vec<String> = self.words.iter().map(|word| super::word(word)).collect();
        let head = std::iter::once(executable)
            .chain(words)
            .collect::<Vec<_>>()
            .join(" ");
        let config = self
            .config
            .as_ref()
            .map_or("", |config| config.display.as_str());
        let control = |value: &str| value.chars().any(char::is_control);
        if control(config) || control(operand) {
            return format!(
                "{}; {}; {head} --config=\"$__sm_config\" -- \"$__sm_ledger\"",
                exact_assignment("__sm_config", config),
                exact_assignment("__sm_ledger", operand),
            );
        }
        format!("{head} --config={} -- {}", quote(config), quote(operand))
    }

    /// The process this route runs, for a route filled to run as printed.
    pub(crate) fn to_process(&self) -> Result<std::process::Command, String> {
        let argv = self.full_argv()?;
        let mut command = std::process::Command::new(&argv[0]);
        command.args(&argv[1..]);
        Ok(command)
    }
}

/// `NAME=<exact bytes>` through printf, so control bytes survive POSIX sh.
fn exact_assignment(name: &str, value: &str) -> String {
    use std::fmt::Write;
    let mut encoded = String::new();
    for byte in value.as_bytes() {
        write!(&mut encoded, "\\0{byte:03o}").expect("writing to String cannot fail");
    }
    format!("{name}=$(printf '%bX' '{encoded}'); {name}=${{{name}%X}}")
}

/// An unavailable route: nothing to run, and the reader must add both the
/// executable and the configuration.
pub(crate) fn unavailable() -> Bounded {
    Bounded {
        argv: Value::Null,
        same_config: true,
        same_executable: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_route_renders_complete_then_drops_config_then_executable_within_budget() {
        let route = Route::new(["work", "next", "smw_1"]).config_text("/c/exitbind.json");
        let exe = super::super::executable().unwrap();
        let full = route.full_argv().unwrap();
        assert_eq!(full[0], exe);
        assert_eq!(
            &full[1..],
            ["work", "next", "smw_1", "--config", "/c/exitbind.json"]
        );
        let wide = route.within(16 * 1024);
        assert_eq!(*wide.argv_value(), json!(full));
        assert!(!wide.needs_config() && !wide.needs_executable());
        let narrow = route.within(10);
        assert_eq!(
            *narrow.argv_value(),
            json!(["work", "next", "smw_1", "--config"])
        );
        assert!(narrow.needs_config() && narrow.needs_executable());
        let shortest = serde_json::to_vec(narrow.argv_value()).unwrap().len();
        assert_eq!(shortest, 34);
        assert!(route.within_limit(10).is_none());
        assert!(route.within_limit(shortest - 1).is_none());
        let exact = route.within_limit(shortest).unwrap();
        assert_eq!(exact.argv_json(), narrow.argv_json());
        assert!(route
            .shell_text()
            .ends_with(" work next smw_1 --config /c/exitbind.json"));
        assert_eq!(
            Route::reprinted(route.partial_suffix(), Path::new("/c/exitbind.json")).unwrap(),
            route
        );
    }

    #[test]
    fn displayed_typed_route_restores_only_known_transport_arguments() {
        let route =
            Route::new(["work", "next", "smw_1"]).config_text("/tmp/quoted path/config.json");
        let mut displayed = route.within(10).argv_json();
        complete_known(&mut displayed, Path::new("/tmp/quoted path/config.json"));
        assert_eq!(displayed["argv"], json!(route.full_argv().unwrap()));
        assert_eq!(displayed["sameConfigRequired"], false);
        assert_eq!(displayed["sameExecutableRequired"], false);
        let mut data = json!({"argv":["not a typed route"], "sameConfigRequired":true});
        let original = data.clone();
        complete_known(&mut data, Path::new("/tmp/config.json"));
        assert_eq!(data, original);
        let mut malformed = json!({"argv":["work", "next"], "sameConfigRequired":true,
            "sameExecutableRequired":true});
        assert!(!complete_known(
            &mut malformed,
            Path::new("/tmp/config.json")
        ));
        assert!(malformed.get("argv").is_none());
        assert_eq!(malformed["available"], false);
    }

    #[test]
    fn an_exec_line_keeps_command_words_plain_and_passes_shell_parameters() {
        let route = Route::new(["work", "file", "$1", "abc", "$2"])
            .config_text("/c/x.json")
            .run_by("/bin/x");
        assert_eq!(
            route.exec_line().unwrap(),
            "exec '/bin/x' work file \"$1\" 'abc' \"$2\" --config '/c/x.json'"
        );
    }

    #[test]
    fn a_printed_route_keeps_the_executable_it_names() {
        let printed = ["/bin/x".to_owned(), "work".to_owned(), "a b".to_owned()];
        let route = Route::printed(&printed).unwrap();
        assert_eq!(route.full_argv().unwrap(), printed);
        assert_eq!(route.shell_text(), "/bin/x work 'a b'");
        assert!(Route::printed(&[]).is_err());
    }
}
