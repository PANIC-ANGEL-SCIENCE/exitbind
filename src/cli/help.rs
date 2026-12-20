// Renders general and command-specific CLI help.
// Unknown command paths have no scoped usage; see `src/cli/mod.rs`.
use super::VERSION;

pub(super) fn print_help() {
    let product = if crate::producer::exitbind_surface() {
        "Exitbind"
    } else {
        "Soulmate"
    };
    let command = if crate::producer::exitbind_surface() {
        "exitbind"
    } else {
        "soulmate"
    };
    println!(
        "{product} {VERSION}\n\nUsage: {command} <command> [options]\n\nCore: setup, init, brief, work, check, activity\n  setup previews approved project facts; --apply assembles them into managed setup.\n  init prepares portable project setup and reviewable agent configuration.\n  brief presents one bounded task to an existing agent host.\n  work drives a checked task through opaque next actions and managed evidence.\n  activity codex runs and privately records a direct small task from standard input.\n  check validates configuration, profiles, and declared boundaries; the host runs project tests and reports their result.\n\nRun '{command} benchmark' for the model-free checked-work demonstration.\nRun '{command} help advanced' for work/run actions, recovery, migration, hooks, receipts, and optional surfaces.\nRun '{command} context reduce|checkpoint|seal' for replayable bounded context state."
    );
}

pub(super) fn print_advanced_help() {
    let product = if crate::producer::exitbind_surface() {
        "Exitbind"
    } else {
        "Soulmate"
    };
    let command = if crate::producer::exitbind_surface() {
        "exitbind"
    } else {
        "soulmate"
    };
    let help = format!(
        "{product} {VERSION}\n\nDo the next change\n  {command} setup --root ROOT (preview approved project facts)\n  {command} init --mode portable --root ROOT\n  {command} brief worker --task TASK --config CONFIG\n  {command} run start WORKFLOW --goal GOAL --ledger LEDGER [--check-command COMMAND]\n  {command} run next LEDGER [--text]\n  {command} run submit AGENT LEDGER --outcome OUTCOME --artifact ARTIFACT [--event-id]\n  {command} run record-check LEDGER --target EVENT_SHA --check-command COMMAND --exit-code CODE [--duration-ms MS]\n\nWhen work fails or changes\n  {command} run status LEDGER\n  {command} run explain LEDGER [--event PROTECTION_EVENT_SHA]\n  {command} run report LEDGER [LEDGER ...]\n  {command} run inspect LEDGER\n  {command} run supersede OLD_LEDGER --workflow WORKFLOW --goal GOAL --ledger NEW_LEDGER\n  {command} project advance form --json (inspect bounded project-continuation fields)\n  {command} project advance amend WORK --reason TEXT --request-id ID [--current-binding SHA --apply] (explicit time-only amendment; original Work and clock remain frozen)\n  --text prints a readable pending assignment; --event-id prints the submitted event hash.\n  Each output flag conflicts with --json; default JSON is unchanged.\n\nOptional surfaces\n  Advanced commands: bind, doctor, plan, verify, profile, migrate, memory (resolve/inspect/lifecycle), away, host, hooks, project graph, session recovery, hook-protocol, hook-run, statusline, version.\n  Project continuation: project advance.\n  Direct small task: {command} activity codex < PROMPT; inspect the private record with activity show ID.\n  '{command} host status' reports the managed bootstrap skill installed for each supported host; '{command} host install' reinstalls or refreshes it. Installation and update manage it for you.\n  Run value proof: the host executes the configured check, then reports its actual result with 'run record-check'; use 'run status', 'run explain', and 'run report' for bounded evidence views.\n  Run '{command} migrate layout --config CONFIG' to inspect a legacy profile migration, then repeat with --apply. Use 'migrate paths' for canonical harness and state directories.\n  Use '{command} run supersede OLD_LEDGER --workflow WORKFLOW --goal GOAL --ledger NEW_LEDGER' only when you want a successor bound to changed configuration, profile, memory, boundary, or harness inputs."
    );
    let value_help = if crate::producer::exitbind_surface() {
        "Run value proof: new v8 runs may observe the frozen check locally with 'run observe-check' or record a host report with 'run record-check'; historical v3-v7 runs remain readable. Use 'run status', 'run explain', and 'run report' for bounded evidence views."
    } else {
        "Run value proof: new v4 runs may observe the frozen check locally with 'run observe-check' or record a host report with 'run record-check'; historical v3 runs are reported-only. Use 'run status', 'run explain', and 'run report' for bounded evidence views."
    };
    println!(
        "{}",
        help.replace(
            "Run value proof: the host executes the configured check, then reports its actual result with 'run record-check'; use 'run status', 'run explain', and 'run report' for bounded evidence views.",
            value_help,
        )
    );
    println!(
        "  Checked {} runs may use: {command} run observe-check LEDGER --target EVENT_SHA [--timeout-ms MS]",
        if crate::producer::exitbind_surface() {
            "v8"
        } else {
            "v4"
        }
    );
    println!("  Local observation defaults to a 1,800,000 ms (30 minute) timeout; --timeout-ms must be positive.");
    println!("Run '{command} update' to explicitly install the newest allowed release.");
    println!("Run '{command} version --json' for the build commit and executable SHA-256 to compare with release evidence.");
}

pub(super) fn scoped_help(command: &str, positional: &[String]) -> Option<String> {
    let path = std::iter::once(command)
        .chain(positional.iter().map(String::as_str))
        .collect::<Vec<_>>();
    let usage = match path.as_slice() {
        ["goal", "quarantine"] => "goal quarantine OLD_WORK --source-config CONFIG --verification-work NEW_WORK --request-id ID --reason TEXT [--current-binding SHA --apply] [--json] (owner-context only; preserves the old unknown execution as quarantined_uncredited after a separately authorized verification has current check, review and acceptance)",
        ["goal", "recover"] => "goal recover --source-config PATH [--upsert-group] [--historical-fixtures WORK_ID,...] [--endpoint-configs JSON] [--retirements JSON --source-writers-quiesced] --request-id ID --reason TEXT [--current-binding SHA --apply] [--json] (owner-context only; --upsert-group explicitly preserves other selected source groups; each needs its own current checked and reviewed integration; retirement is explicit, uncredited and requires continued source-writer quiescence; apply repeats the exact preview; replay the same request ID and binding after a lost reply)",
        ["goal", "correct-owner"] => "goal correct-owner --target-config PATH --relocations JSON --request-id ID --reason TEXT --old-writers-quiesced [--uncredited-members JSON --source-writers-quiesced] [--current-binding SHA --apply|--abort] [--json] (original native owner only; explicitly select every retained Work for no credit, attest that Goal and selected Work writers are stopped, and apply or abort the exact preview)",
        ["statusline"] => "statusline (Claude Code statusLine command: reads the host JSON on stdin and prints the session's Goal line from its display file, or nothing; display only: it can show the last projected project's Goal, and another session's return appears at the next Goal or Work command or SessionStart)",
        ["init"] => "init [--mode local|portable|auto] [--root ROOT] [--project-id ID] [--control-root ROOT] [--state-root ROOT] [--skip-skills | --refresh-skills] [--with-coffee] (creates project configuration and managed guidance; review placement and boundaries before use)",
        ["update"] => "update (checks for a stable release and may replace the current executable; an existing regular binary is required for rollback)",
        ["work"] => {
            "work next WORK | work detail WORK | work closeout WORK | work continuation WORK | work resume [--history] | work link-session WORK [--json] | work supersede WORK --reason TEXT | work replace-check WORK ... | work focus WORK | work bind WORK ... | work child WORK ASSIGNMENT ... | work record WORK < JSON | work validate WORK --packet FILE | work expand WORK REFERENCE | work fill WORK --current-binding BINDING --choice LABEL ... | work usage WORK [--json] | work <child> --help"
        }
        ["work", "begin"] => "work begin WORKFLOW (--goal GOAL | --goal-preparation SHA) --check-command COMMAND [--review-policy required|omitted] [--pre-return-command COMMAND [--pre-return-timeout-ms MS] [--pre-return-capture-bytes BYTES]] [--detail] [--standalone] [--journey-integration --artifact CHECKER] [--goal-id ID --requirement IDs [--artifact CHECKER] [--scope integration] [--project-goal]] [--basis JSON] (use --goal-preparation from the current goal prepare route; an available native-host identity links ordinary Work context to the current conversation Goal; --standalone opts out; --journey-integration freezes accepted conversation tasks for a final-current checker; --project-goal selects a project-local named contract; --detail delivers current recipient context; after an interrupted native association, inspect status/detail and use work link-session only for the exact recorded admission and actual Work start; never repeat begin)",
        ["work", "link-session"] => "work link-session WORK [--config CONFIG] [--json] (recovers only a matching native-session Goal admission after verifying the actual immutable Work start; performs no Work, check, acceptance, or provider mutation)",
        ["work", "act"] => "work act WORK [--inspect] [--resume [--operation ASSIGNMENT]] [--model MODEL] [--reasoning-effort EFFORT] [--controlled-effects]",
        ["work", "next"] => "work next WORK [--json] [--full]",
        ["work", "continuation"] => {
            "work continuation WORK [--json] [--section NAME [--index N [--history-index N]]] [--config CONFIG]"
        }
        ["work", "record"] => "work record WORK [--config CONFIG] < JSON",
        ["work", "bind"] => {
            "work bind WORK --context TOKEN --host HOST --session SESSION --host-version VERSION"
        }
        ["work", "child"] => {
            "work child WORK ASSIGNMENT --context TOKEN --native-child ID [--result TEXT] < RESULT"
        }
        ["work", "child", "prepare"] => {
            "work child prepare WORK SHORT_ASSIGNMENT [--context TOKEN] [--agent-type NAME] [--perspectives JSON] [--current-binding SHA] [--retry-of INTENT] (without --context: the native session that holds the Work; work next prints this route as next.prepareChild)"
        }
        ["work", "child", "context"] => "work child context WORK INTENT [--view result] | work child context WORK --view results [--index N] (result expands an exact uncredited host observation; results pages its metadata)",
        ["work", "child", "recover"] => {
            "work child recover WORK INTENT [--context TOKEN] (without --context: a child the native session holding the Work prepared)"
        }
        ["project", "graph"] => "project graph enable|disable [--config exactconfig] [--json] | query --query TEXT [--config exactconfig] [--json] (validated project target; indexing requires explicit enable)",
        ["memory", "query"] => "memory query WORK --query TEXT [--scope source|derived|combined] [--json] (literal search with frozen recipient rights; diagnostics distinguish complete no match, incomplete or unavailable sources, and denied scope; use --query=TEXT when TEXT is also a CLI option)",
        ["project"] => "project context [lead-profile BINDING OFFSET --json | memory ITEM_ID | guidance ITEM_ID] [--task GOAL] [--json] | project route --task TASK --purpose PURPOSE --role ROLE --host HOST [--agent NAME] [--json] | project agents [--apply] [--json] | project architecture [check] [--json]",
        ["project", "advance"] => "project advance form|propose|select|amend|admit|status|recover|stop ... (amendment compares the frozen claim's original specification directly with the selected revision; only approved time fields may change)",
        ["project", "route"] => "project route --task TASK --purpose PURPOSE --role worker|reviewer|adviser --host codex|claude [--agent NAME] [--json] [--config CONFIG] (read-only configured eligibility and qualified agent-owned snapshot; ambiguity stays with the Lead; the native host owns execution)",
        ["project", "capabilities"] => "project capabilities [--task GOAL] [--host codex|claude] [--json] | project capabilities select DESCRIPTOR --decision reviewed --reason TEXT (preview emits exact apply; existing Work stays frozen; live refresh is pending next launch)",
        ["project", "capabilities", "select"] => "project capabilities select DESCRIPTOR --decision reviewed --reason TEXT [--current-binding SHA --apply] [--json] [--config CONFIG]",
        ["project", "context"] => "project context [lead-profile BINDING OFFSET --json | memory ITEM_ID [--agent AGENT --task GOAL --expected-sha256 SHA [--host codex|claude]] | guidance ITEM_ID --agent AGENT --expected-sha256 SHA] [--task GOAL] [--json] [--config CONFIG] (follow the emitted lead-profile page commands to read the current configured Lead profile; guidance reads return one agent's own declared phase guidance body; recipient memory reads revalidate current role rights, task, item and source; contextual selections also require and validate host; task-specific lessons require the supplied relevant goal)",
        ["project", "architecture", "select"] => "project architecture select SOURCE --decision reviewed --reason TEXT [--current-binding SHA --apply] [--json] [--config CONFIG] (preview returns the exact apply command)",
        ["project", "architecture"] | ["project", "architecture", "check"] => "project architecture [check] [--json] [--config CONFIG] | project architecture select SOURCE --decision reviewed --reason TEXT",
        ["memory", "form"] => "memory form [SOURCE] --scope project-lessons.v1|specialist.AGENT.v1|contextual.v1 [--json] [--config CONFIG] (SOURCE validates exact inactive lesson/specialist bytes without qualification; contextual.v1 accepts no SOURCE and describes the configured task-context shape; lessons: 2048 source bytes/512 fact bytes; specialist: 4096 source bytes, guards are path/sha256 objects, prose belongs in preconditions)",
        ["memory", "choose"] => "memory choose AGENT [ITEM_ID ...] --task TASK --host codex|claude --reason LEAD_REASON [--previous DIGEST|absent] [--apply --expected-sha256 PREVIEW_DIGEST] [--json] [--config CONFIG] (version 2 contextual policy: machine-prepared task choice; zero items records explicit no-adoption; preview then exact replay-safe apply)",
        ["memory", "choice"] => "memory choice AGENT --task TASK [--request-id PREVIEW_DIGEST] [--json] [--config CONFIG] (read current choice or recover its exact recorded request, without launch or adoption)",
        ["memory", "candidates"] => "memory candidates AGENT [ITEM_ID] --task TASK --host codex|claude [--json] [--config CONFIG] (read-only bounded eligible metadata; ITEM_ID expands exact source data for Lead assessment, without activating guidance or changing rights)",
        ["memory", "propose"] => "memory propose AGENT SOURCE --scope SCOPE --ledger LEDGER --expires-at UTC_TIME [--config CONFIG] (project-lessons.v1: source <=2048 UTF-8 bytes, fact <=512; use memory form before proposal)",
        ["memory", "revalidate"] => "memory revalidate LEAD [LEDGER...] --from-config ORIGINAL_CONFIG --reason REVIEWED_REASON [--apply] [--json] (with no LEDGER, --apply only keeps ORIGINAL_CONFIG under its hash when lesson events or journey members were stamped with it)",
        ["memory", "correct-policy"] => "memory correct-policy LEDGER --from-config ORIGINAL_CONFIG --reason OWNER_REASON [--owner-decision APPROVED_DECISION --apply] [--json] [--config CONFIG] (preview returns the exact-item decision; apply records only the approved policy lineage and preserves source, expiry and Work pins)",
        ["setup"] => "setup [--apply] [--json] --mode local|portable --root ROOT [--project-id ID --control-root ROOT --state-root ROOT] --scope lead,worker,reviewer [--observe PATHS] [--write PATHS] [--commands FACTUAL_COMMAND] [--check-command CHECK_COMMAND] [--pre-return-command COMMAND [--pre-return-timeout-ms MS] [--pre-return-capture-bytes BYTES]] [--verification-preparation owned-outputs] [--goal GOAL] [--review-policy required|omitted] [--task-card PATH [--goal-id ID] [--first-work IDS]] [--lessons-from PREVIOUS_CONFIG] [--hosts codex,claude] [--skip-skills] (local mode requires project ID, ControlRoot and StateRoot; --task-card registers `Done when` step rows or `Observable completion` unit rows with --apply and prints goal cover, goal prepare and work begin; --first-work selects registered row IDs; --lessons-from carries eligible lessons through the existing lifecycle)",
        ["work", "permit"] => "work permit WORK ASSIGNMENT --operation OPERATION [--request-id ID]",
        ["work", "replan"] => {
            "work replan WORK ASSIGNMENT [--hypothesis TEXT | --replan-file PATH|-]"
        }
        ["work", "evidence"] => "work evidence WORK ASSIGNMENT --artifact PATH",
        ["work", "sensor-request"] => "work sensor-request WORK ASSIGNMENT",
        ["work", "sensor-result"] => {
            "work sensor-result WORK ASSIGNMENT --assessment VALUE --input-digest HEX"
        }
        ["work", "return"] => {
            "work return WORK ASSIGNMENT --outcome OUTCOME [--reason TEXT] [--result-ref HELD_REFERENCE] [--current-binding BINDING] [--json] (send a new result on stdin; --result-ref resumes a pending Worker completion. --artifact belongs to work evidence; --artifact-file belongs to work fill)"
        }
        ["work", "disposition"] => {
            "work disposition WORK ASSIGNMENT --decision repair|defer|reject|supersede|environmental --reason TEXT [--repair-boundary TEXT --regression TEXT] [--successor-basis JSON] [--current-binding BINDING] (repair and supersede require both repair terms; environmental names the current failed observed checks and makes the same target's check pending again)"
        }
        ["work", "check"] => "work check WORK [--timeout-ms MS] [--review-receipt] (1..86400000; default 1800000. With required review, --review-receipt selects the checker's entire stdout, up to 4096 bytes, as the receipt. Send diagnostics to stderr)",
        ["work", "recover-check"] => "work recover-check WORK [--apply --current-binding BINDING < APPROVED_JSON] [--json] (read-only preview or blocked unknown-termination diagnostic; configured Lead attests exact known-ended storage failure only; never reruns a check)",
        ["work", "report-lost-caller"] => "work report-lost-caller WORK [--apply --current-binding BINDING < APPROVED_JSON] [--json] (configured-Lead preview and explicit report of a lost observation caller; execution stays unknown and receives no check credit)",
        ["work", "recover-pre-return"] => "work recover-pre-return WORK [--apply --current-binding BINDING < APPROVED_JSON] [--json] (read-only preview or exact configured-Lead reconciliation of an unfinished pre-return; no check credit is granted)",
        ["work", "quarantine"] => "work quarantine OLD_WORK --feature-config CONFIG --feature-work WORK --artifact PATH [--artifact-root state|product] [--owner-config OWNER_CONFIG | --work-only] --request-id ID --reason TEXT --current-binding SHA [--apply] [--json] (Lead-owned preview; accepted current isolation plan authorizes one separate verification; work-only preserves all Goal journals and cannot supply Goal membership or residual)",
        ["work", "quarantine-followup"] => "work quarantine-followup FIRST_WORK --feature-config CONFIG --feature-work WORK --artifact PATH [--artifact-root state|product] [--owner-config OWNER_CONFIG] --request-id ID --reason TEXT --current-binding SHA [--apply] [--json] (one strict follow-up only after the first quarantine Work records one observed nonzero check with retained known-ended result; unknown or repeated failures refuse)",
        ["work", "replace-check"] => "work replace-check WORK (--check-command COMMAND | --pre-return-command COMMAND [--pre-return-timeout-ms MS] [--pre-return-capture-bytes BYTES]) --reason TEXT --classification defective-contract --current-binding BINDING [--successor-scope standalone [--scope-decision-sha256 SHA]] [--apply [--recover-partial]] (previews by default; standalone applies only to a positively verified unbound current caller and requires the preview's exact scope-decision SHA on apply; recover-partial completes only an existing saved claim; preserves predecessor and spent accounting)",
        ["work", "supersede"] => "work supersede WORK --reason TEXT [--json] (continue a verified native Goal Work; retain the exact reason for interrupted-request recovery)",
        ["work", "usage"] => "work usage WORK [--json] [--config CONFIG] | work usage WORK --apply [--json] [--config CONFIG] < NUMERIC_JSON",
        ["work", "file-serve"] => "work file-serve SESSION --config CONFIG (host-owned stdio MCP transport)",
        ["work", "file"] => "work file prepare WORK ASSIGNMENT | work file read|refresh|edit|inspect SESSION PATH (native workers receive a bound edit tool)",
        ["work", "validate"] => "work validate WORK --packet FILE [--json]",
        ["work", "expand"] => "work expand WORK REFERENCE [--json] (for a check receipt, use the exact command with --recipient from the current Reviewer detail through its authorized host)",
        ["work", "closeout"] => "work closeout WORK [--export | --output PATH | --receipt PATH] [--json] (read-only unless export is explicitly requested)",
        ["work", "challenge"] => "work challenge [prepare] WORK --question QUESTION [--probe-command COMMAND --probe-source PROJECT_FILE] [--json] | work challenge validate WORK < REPORT_JSON (read-only bounded preparation/current-identity validation; no agents or probes launched)",
        ["work", "detail"] => "work detail WORK [--view action] [--json] (action gives current decision metadata, bound commands, the guidance bodies and lessons delivered to the current recipient with read routes, and complete section routes; profile, rules and evidence stay behind those routes)",
        ["work", "fill"] => "work fill WORK --current-binding BINDING --choice LABEL [FILL_OPTION VALUE ...] [--artifact-file PATH] [--config CONFIG] (runs one current printed form unedited with each placeholder filled by its printed option, e.g. --reason TEXT, and its result artifact read from --artifact-file; refuses a changed binding, an unfilled placeholder or an unused option before running)",
        ["work", "resume"] => "work resume [--json] [--full]",
        ["work", "classify"] => {
            "work classify --material-consequence true|false --promotion-required true|false"
        }
        ["activity", "codex"] => {
            "activity codex [--model MODEL] [--reasoning-effort EFFORT] < PROMPT"
        }
        ["activity", "show"] => "activity show ACTIVITY_ID",
        ["run", "start"] => "run start WORKFLOW --goal GOAL --ledger LEDGER [--pre-return-command COMMAND [--pre-return-timeout-ms MS] [--pre-return-capture-bytes BYTES]]",
        ["run", "pre-return", "read"] => "run pre-return read WORK_OR_LEDGER ATTEMPT_ID [--stream stdout|stderr] [--config CONFIG] (read-only retained diagnostic metadata or exact stored bytes; never executes a check)",
        ["run", "next"] => "run next LEDGER [--text]",
        ["run", "submit"] => "run submit AGENT LEDGER --outcome OUTCOME --artifact ARTIFACT",
        ["run", "review-policy"] => "run review-policy AGENT LEDGER --decision required|omitted",
        ["run", "record-check"] => {
            "run record-check LEDGER --target EVENT_SHA --check-command COMMAND --exit-code CODE"
        }
        ["run", "observe-check"] => "run observe-check LEDGER --target EVENT_SHA",
        ["run", "status"] => "run status LEDGER [--themed]",
        ["run", "inspect"] => "run inspect LEDGER [--event EVENT_SHA] [--json]",
        ["run", "report"] => "run report LEDGER [LEDGER ...]",
        ["run", "explain"] => "run explain LEDGER [--event EVENT_SHA] [--themed]",
        ["run", "supersede"] => {
            "run supersede OLD_LEDGER --workflow WORKFLOW --goal GOAL --ledger NEW_LEDGER [--owner-recovery STATE_ARTIFACT_PATH]"
        }
        ["goal"] => "goal incorporate --goal-id ID --goal TEXT [--project] | goal prepare --goal-id ID --requirement IDS [--artifact CHECKER] --check-command COMMAND [--project] | goal require --goal-id ID --requirement ID --obligation EXACT_TEXT --artifact SOURCE [--project] | goal cover --goal-id ID [--project] | goal assign --goal-id ID --requirement IDs --result-ref WORK [--project] | goal status [--project] [--json] | goal close --goal-id ID --result-ref REF [--project] | goal recover --source-config PATH [--historical-fixtures WORK_ID,...] [--endpoint-configs JSON] [--retirements JSON --source-writers-quiesced] --request-id ID --reason TEXT [--current-binding SHA --apply] [--json] | goal correct-owner --help | goal adopt --session-key KEY | goal usage --goal-id ID [--json] | goal <child> --help",
        ["goal", "prepare"] => "goal prepare --goal-id ID --requirement IDS [--artifact PROJECT_CHECKER] --check-command COMMAND [--scope integration] [--basis TEXT] [--project] [--json] (read-only named coverage and checker preparation before Work begin; without --artifact the checker is the tested project file the command names, directly or through one outside script it runs; emits a separate begin route carrying that checker)",
        ["goal", "incorporate"] => "goal incorporate --goal-id ID --goal TEXT [--project] [--decision QUESTION --disposition accepted --result-ref REF --expected-event-sha256 HASH] (--expected-event-sha256 atomically checks the current Goal, event and open decision; --project selects the configured project's legacy Goal journal; otherwise a valid native host identity selects its conversation Goal)",
        ["goal", "require"] => "goal require --goal-id ID --requirement ID --obligation EXACT_TEXT --artifact SOURCE [--project] [--json] (records or corrects an agreed requirement; correction retains history and invalidates old support)",
        ["goal", "cover"] => "goal cover --goal-id ID [--project] [--json] [--view summary] (Lead confirms the agreed finite set; the summary keeps exact source expansion; this does not prove complete interpretation of natural language)",
        ["goal", "assign"] => "goal assign --goal-id ID --requirement IDs --result-ref WORK [--project] [--disposition add|replace] [--json] (IDs are comma-separated; replace retires old contributors for these IDs without removing requirements)",
        ["goal", "close"] => "goal close --goal-id ID [--result-ref REF] [--direct] [--project] [--view event --json] (when closure is current, event view returns compact completion; after a lost reply, read once with goal status --view event --json; direct completion has no EXIT READY)",
        ["goal", "status"] => "goal status [--project] [--json] [--themed] [--expected-sha256 EVENT [--expected-scope-sha256 SCOPE]] [--view event --json] (expected SHA verifies the current Goal event; an emitted native scope SHA also verifies its journal before expansion; event view is read-only recovery for the same current completion after a lost close reply; under a native host identity this reads the conversation Goal unless --project is supplied)",
        ["goal", "adopt"] => "goal adopt --session-key KEY [--json] (a new native session continues this project's one open Goal from an earlier session; run the route goal status prints)",
        ["goal", "usage"] => "goal usage --goal-id ID [--json] [--config CONFIG] | goal usage --goal-id ID --apply [--json] [--config CONFIG] < NUMERIC_JSON",
        ["context", "reduce"] => "context reduce --events FILE",
        ["context", "checkpoint"] => "context checkpoint --state FILE --proposal FILE",
        ["context", "sensor-request"] => "context sensor-request --state FILE",
        ["context", "seal"] => "context seal --event FILE",
        ["host"] => "host status [--hosts HOSTS] | host install [--hosts HOSTS] | host <child> --help",
        ["host", "status"] => "host status [--hosts HOSTS]",
        ["host", "install"] => "host install [--hosts HOSTS]",
        ["session"] => "session recovery show [--json] | session recovery record --config OWNER_CONFIG --step TEXT | --decision TEXT | < JSON (private hint; no authority)",
        ["session", "recovery", "show"] => "session recovery show [--json] (works without launch config; reports full saved hint, freshness and exact read routes)",
        ["session", "recovery", "record"] => "session recovery record --config OWNER_CONFIG --step TEXT | --decision TEXT | < JSON (the Lead's pause: step, decisions; Goal owner only; refs revalidated)",
        ["hooks", "plan"] => "hooks plan --hosts HOSTS",
        ["hooks", "apply"] => "hooks apply --hosts HOSTS",
        ["hooks", "status"] => "hooks status --hosts HOSTS",
        ["hooks", "remove"] => "hooks remove --hosts HOSTS",
        _ => return None,
    };
    let command_name = crate::compatibility::profile().caller;
    let mut help = format!("Usage: {command_name} {usage}");
    if matches!(path.as_slice(), ["work", "permit"]) {
        help.push_str(&format!(
            "\n\nOPERATION must contain non-whitespace text, contain no NUL, and use at most {} UTF-8 bytes. Example: --operation \"Update import parsing\". Obtain allowed:true before editing; a permit grants no host permission. Recover a lost response using the same request ID and the current Work readback.",
            crate::run::OPERATION_MAX_BYTES
        ));
    }
    if matches!(path.as_slice(), ["goal", "usage"] | ["work", "usage"]) {
        help.push_str("\n\nInspect an existing goal or Work; --apply records one prospective observation (JSON on stdin, at most 8192 bytes). It launches no model and does not change task acceptance.\nExample for unavailable root counters (replace id for each distinct observation):\n{\"id\":\"root-setup-1\",\"source\":\"host_reported\",\"scope\":\"root\",\"phase\":\"setup\",\"status\":\"missing\",\"semantics\":\"delta\",\"lifetime\":\"invocation\"}\nMissing counters stay unknown. For actual non-overlapping invocation deltas, use status observed and values with inputTokens, cachedInputTokens and outputTokens. Cached input is part of input; total is input plus output. Never derive tokens from bytes or assume provider snapshots are additive.\nCounter lifetimes, cumulative baselines and parent/child overlap: REFERENCE.md, prospective usage observations in the goal section.");
    }
    Some(help)
}

#[cfg(test)]
#[path = "help/tests.rs"]
mod tests;
