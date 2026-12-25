# Complete a goal with several requirements

## Native conversation Goal and Work context

For selected material work spanning a whole-session outcome, incorporate the
accepted Goal before dependent actions and retain later refinements in it.
Answer side requests in commentary while continuing the unfinished Goal. Close
through its emitted route only after every selected outcome and check is
satisfied, including publication or installation when requested. The completion
event's terminal is only the room card; it has no `EXIT READY` suffix.

Native Stop hooks can ask the owning session to continue an open Goal. A genuine
owner-only question is explicitly recorded as an open decision with
`goal incorporate --goal-id ID --goal TEXT --decision QUESTION`; emit that exact
question when waiting. A question mark alone does not declare a wait. The host's
repeat flag bounds re-entry, and missing or unverifiable native ownership is
silent. Registration, native hook trust and observed execution are distinct;
Codex users review exact definitions with `/hooks`. Continuation grants no new
permission and does not prove the model understood or completed the task.
When a verified legacy owner and its existing journal are identifiable but the
journal cannot be read, the compatible Stop hook refuses with a bounded request
to inspect the owner and journal. For a corrected owner marker it requires a
validated host/session marker and a sealed initial Goal envelope; this is a
stop-only precaution, not a determination of effective ownership. A marker
alone or a session with no identifiable Goal is insufficient.

When recording an answer to a decision bound to an earlier external request,
the owning Lead can pass `--expected-event-sha256 HASH` with the exact Goal,
`--decision QUESTION`, `--disposition accepted`, and `--result-ref REF` to
`goal incorporate`. The journal lock checks that the Goal text and identity,
event hash, and open decision still match before appending. A mismatch writes no
event. The guarded form cannot be combined with `--direct` or other Goal items.
It does not prove that an external client accepted the answer; inspect that
effect separately before recovery or retry.

When Exitbind runs with one unambiguous host-reported native session identity,
Goal operations use that conversation's canonical Goal journal. Codex
`CODEX_THREAD_ID` or `CODEX_SESSION_ID` and Claude Code
`CLAUDE_CODE_SESSION_ID` are treated as correlation locators. If multiple
selectors are present they must identify one host, and the Codex selectors
must agree; a conflict or malformed selector declines native lookup. Claude
Code's own `CLAUDE_CODE_SESSION_ID` names the current session, so it is used
when an exported `EXITBIND_NATIVE_SESSION_ID` still names an earlier one. These values identify a journal;
they do not authenticate the caller or grant host authority. Session journals
are private user-state data, separate from configured project Work/evidence
state, and are owned by the project that first incorporates the Goal unless
the explicit owner correction below is applied.

With no recognized native identity, Goal commands keep their existing
configured-project behavior. Under a native identity, use `goal ... --project`
to explicitly select that project's legacy Goal journal. Native lookup never
falls back to the project journal when the session Goal is absent, closed, or
unavailable. A project other than the fixed owner may read a bounded
context-only Goal preview, but cannot edit its requirements, map named
coverage, evaluate owner evidence, or close it.

An open named native Goal can be corrected to another project with `goal
correct-owner`. From the original session and current owner config,
provide the canonical absolute `--target-config PATH`, `--request-id ID`, `--reason TEXT` and
`--relocations JSON`. Each relocation is an object with `originalRef`,
`recordedSha256`, and `targetPath`: select every current Goal and requirement
source, including distinct recorded versions of one original path. Each target
must be a regular, symlink-free file inside the target project with exactly the
recorded bytes. The original source references and Goal history remain intact.

Before using `--old-writers-quiesced`, the Lead must establish that old-version
writers of this Goal have stopped. The marker cannot fence a writer that already
ran old code. Preview with that attestation, then use its exact `applyArgv`.
If the reader barrier is installed but the Goal event is not committed, retry
that argv or use the exact `abortArgv`; abort preserves the original owner and
Goal event but leaves a version-2 owner record in place. After commit, another
bound correction is the supported reversal while the Goal still meets the
empty-Work conditions. The version-2 owner record is intentionally unreadable
to older versions, even after abort: use a version supporting this correction
to read the Goal. Existing version-1 owner records remain readable. The
correction transfers no Work check, review, acceptance, or grant.

After commit, edits to the selected configuration preserve Goal ownership when
its canonical path and project and state-root identities remain the same.
Existing Work and evidence still follow their own currentness rules.

If the Goal already has context-only journey members in recorded projects,
select their complete exact Work handle set with `--uncredited-members JSON`
and add `--source-writers-quiesced` to the preview. The JSON value is an array
of Work handles, for example `["smw_..."]`. Before attesting, establish that
the old-owner Goal writers and the Work writers in every selected source
project have stopped. Keep them stopped until apply finishes. The correction
reads each member through the canonical configuration path, configuration
bytes, project identity and state root bound to its admission. Every member
must have its exact consumed admission, start and private context companion.
The path refuses an incomplete selection, unrelated Work, pending admissions,
named Work mappings, integrations, adoption, recovery and quarantine. It
supports ordinary linked starts. Successor starts require a different recovery
path.
At most 30 members may be selected, leaving two of the existing 32 journey
admission slots for the fresh validation and integration Works.

The preview seals the exact member identities and sources together. For an
eligible Goal without historical Work, omitting `--uncredited-members` records a
version-1 decision. An empty JSON selection is refused. A valid selection
records a version-2 decision only when every member's recorded binding matches
the target's canonical configuration path and bytes, project and local
identities, and product and state roots. If any selected binding differs, the
decision is version 3, including when the same project uses separate
configuration files.
Use a reader with the applicable decision support for the Goal and any pending
recovery. Once committed, the correction can be read from the sealed Goal
history with the original Work sources archived.

This decision retains each original member and Work ledger as history without
giving that Work, its successor, or its result reference credit toward closure.
For a corrected Goal, use the exact `smw_` Work handle for current category
evidence. Event head hashes are historical observations and do not establish
category currentness, even for fresh Work. Work handles retain the ordinary
currentness checks. Earlier Goal decisions remain in the journal and can be
explicitly reassessed through the current Goal decision route. After applying
the exact preview, start and accept a fresh target-owned named validation Work,
map the current requirements, then start a fresh named integration with
`--journey-integration`. That integration must have current checks, independent
review and Lead acceptance before it can close the Goal; its frozen contract
binds the exact correction and accepted current members. The Goal remains open
while no such integration is current.

Goal usage observations remain in the state root that recorded them. When the
correction changes state roots, the target's `goal usage` does not include
observations from the old root. Review and preserve the old usage report before
applying; do not treat the target report as a complete cross-root total or sum
reports without checking for overlapping observations.

A new session of the same host (after `/clear` or a restart) has no Goal of
its own. When the project's Work records name exactly one open Goal journal of
the same project, every UNAVAILABLE Goal surface (`goal status`, the
SessionStart hook, `work next`, `work resume`) prints one full
`goal adopt --session-key KEY` route. Running it records the adoption in that
journal (one new revision) and in the new session's own owner record; from
then on both sessions read and write the same journal. A journal of another
project, a closed Goal, a session that already owns a Goal, or two reachable
open journals are refused with nothing written; then no route is printed.

An ordinary `work begin` in a native conversation links the new Work to the
current conversation Goal when one exists, even if the Work belongs to a
different configured project or has a narrower task scope. Before starting the
Work, Exitbind records a bounded pending admission under the Goal's journal
lock. The admission reopens an earlier closure and blocks a new whole-journey
terminal until the exact immutable Work start and context link are verified.
It is an unresolved intention, never evidence that a Work started or finished.
Work checks and evidence remain in the Work's configured project. Without a
usable native identity or a current conversation Goal, the Work starts without
a session link; a Goal created later does not retroactively attach it. Existing
single-Work continuations are not claimed by new ordinary Works. Same-Goal
updates retain admissions; a successor Goal carries the same conversation's
members and unresolved admissions with their original Goal bindings.

Use `work begin ... --standalone` when a Work should not receive conversation
context. `--standalone` cannot be combined with the explicit named-requirement
contract options (`--goal-id`, `--requirement`, `--artifact`, or `--scope`).
Those options retain frozen admission and explicit assignment behavior. By
default, a named contract selects the conversation Goal when a valid native
identity is present. Add `--project-goal` to select a project-local named
contract while keeping the ordinary conversation context link. Named mappings
and their evidence always stay within the selected contract's configured
project boundary.

The owner Goal record stores context links under the versioned
`workAssociationProtocol: 1` extension and journey membership/admissions under
`journeyMembershipProtocol: 2`. Both use bounded exact Work and start identities.
Membership protocol 1 remains historically readable, but it cannot establish
admission coverage or whole-journey readiness. Each linked Work also gets an
immutable private locator bound to its exact start. The locator helps resolve
the owner journal; it grants no authority. An unknown or malformed Goal
extension is refused. Older readers may ignore these fields, and an older
writer may drop them; mixed-version mutation is unsupported. Work start records
remain unchanged, so older readers can still read the Work but will not display
the new session context.

Native journey membership is a closure dependency: each admitted task must have
an accepted, current result or be covered by a separately selected, final-
current journey integration. A context-only link does not satisfy a named
requirement, create a mapping, or import another project's acceptance. Named
requirement coverage remains explicit and project-bound.

An owner may explicitly connect an already current, checked, reviewed and
accepted foreign context-only member through a version-2 `goal recover
--upsert-group` selection. Keep all members and use a separate current,
observed and reviewed Source journey integration. Named requirements still need
their own owner-local frozen coverage and accepted validation. Finish the
owner mappings before Source integration, since changes to named requirements,
mappings or journey members invalidate its shared binding. This named path
does not accept v1 recovery, historical fixture or retirement selections, or
uncredited owner-correction members. See [native Goal recovery](../REFERENCE.md#native-goal-recovery).

Each journey member keeps the configuration sha256 it was recorded under and
is never restamped. When the configuration changes later, the member stays
integrable only on proof by those stamped bytes: the copy kept under their
hash beside the lesson ledgers (`MEMORY_ROOT/stamped-config-*.json`, which
needs a memory policy), whose agent authority and read rights equal the
current ones, so only `profile`, `nativeName`, `displayName` or
`phaseGuidance` changed. The member's acceptance is then read under the
stamped bytes. The configuration writer (`setup --apply` and the other
product writers) keeps that copy when a journey member of the owner's Goal
carries the hash. After a hand edit the product never saw, `goal prepare`
omits `--journey-integration`, `work begin --journey-integration` refuses and
`goal status` marks the members unavailable, each with one route
`memory revalidate LEAD --from-config <PREVIOUS_CONFIG> --reason <REASON>
--apply` naming the members; run with the owner's copy of the earlier bytes,
it keeps them under their hash (with no lesson ledger listed, keeping is all
it does). A file whose hash is no stamp refuses and keeps nothing. Any other
difference (another project, session, owner or root, or an authority or
read-right change) refuses as before.

The `exitbind.session-journey-integration.*` basis constraints are reserved for
the explicit `--journey-integration` path. Do not copy or author these markers
in `--basis`; Exitbind rejects caller-supplied reserved markers before starting
the Work or recording its admission. Pending admissions reserve slots within
the existing 32-member journey bound, so a Work is not started when no member
slot remains.

If a begin reply reports an unresolved native admission, inspect Goal status and
the exact Work detail. Run `work link-session WORK` only after the actual Work
start exists. This recovery verifies the current host-reported session, fixed
owner, configured project and immutable start, then writes only the missing
context link; repeated exact recovery is idempotent. It does not repeat begin,
check, accept, grant a permit, or contact a provider. An absent or invalid Work
start remains unresolved and blocks whole-journey closure. This release has no
automatic cancellation or withdrawal for a no-start admission.

Give your lead the goal in your usual conversation. The lead keeps the agreed
source and each accepted meaning, then assigns useful work. One Work can cover
several requirements, and several Works can contribute to the same requirement.
A mapping records an assignment; it becomes current support only after actual
checks, the selected review and Lead acceptance. The pre-existing project-local
named-requirement path is included in the stable v0.31.37 installation; the
native conversation linkage described above is also included in the stable v0.31.37 installation.

## Inspect and continue

Use `exitbind goal status --json` in the selected Goal journal. Its `requirements`
view shows the exact goal revision, source references, requirement IDs/revisions,
active mappings, supporting subject, check/event identities, observed acquisition,
acceptance and the next available action. States distinguish `unmapped`, `pending`,
`failed`, `stale`, `unknown` and `current`. Historical closure and current readiness
are separate. A fresh CLI process can inspect this same saved state; it does not
renew a grant or change a Work's review choice.

`goal cover --view summary` reports the number of omitted requirement rows.
Run its `original.command` to read the whole record at the expected event.
Restore the executable and configuration value from the original invocation
only when `sameExecutableRequired` or `sameConfigRequired` asks for it.
When `sameConfigDiscoveryRequired` is true, use the original working directory
and configuration discovery environment.
The route explicitly selects a project Goal, including when the cover command
selected that scope by default. A conversation Goal route binds its original
owner and journal, including the journal's storage location. Expansion refuses
a changed event or selection even if another journal has identical Goal bytes.

The Goal's short text (`goalProgress.systemText`, also printed by Work
commands, the `setup --apply` response as `goalText`, and the SessionStart
hook) ends with two facts. For a native conversation Goal it states the
journey: its member count, how it closes (each member accepted and current,
or one final `--journey-integration` Work; a stale accepted member needs the
integration Work), and the read route for members not yet current. Once the
Goal is closed it states only the member count and that the journey closed
with the Goal, and the SessionStart hook prints one line saying the Goal is
closed with nothing to resume. It always
states the project-lesson state: `Lessons: none configured` or
`Lessons: N deliverable`.

`goal status` also returns the current disposition for each of the five Goal
categories, the valid category states, and the valid item dispositions in a
bounded list with exact Lead-decision routes for unresolved categories and
items. Empty categories offer their own `none-applicable` choice; status never
marks every category on the Lead's behalf. Before Work freezes a mapping,
`requirements.preFreezePreparation` and `goal prepare` show the named IDs,
checker identity and separate begin route. Preparation creates no Work and
does not change prior coverage. Without `--artifact`, `goal prepare` and the named
`work begin` route use the tested project file the check command names,
directly or through one outside script it runs (`sh /abs/check.sh` whose
text runs `./scripts/ci-local.sh`); zero or several candidates is an error
that asks for `--artifact`. The emitted begin route carries the checker it
found and binds the current Goal event, owning context and named checker.
Fill the indicated review choice and run the route in that context. A prepared
project begin records named coverage in the project journal and leaves any
ambient conversation Goal unchanged. A changed event, scope or checker requires
a fresh preparation before starting Work. When setup prints a separate convenience
`work begin --goal` command, that command uses ordinary begin behavior. To use the
event-bound start, take the `beginRoute` returned by `goal prepare`.
A close route appears only when the same
journey, coverage, integration, evidence and category predicates used by
`goal close` currently pass; otherwise status keeps repair or integration
actions visible without claiming readiness.

Status also identifies stale or unavailable evidence attached to an additional
Goal category. If that evidence alone blocks an otherwise current close, its
route names the exact category item and disposition for an explicit Lead
re-evaluation. A direct item records a new Lead observation against current
project inputs; a result-backed item requires the Lead to select an accepted
Work that supports that item. Neither route starts another integration Work,
refreshes evidence automatically, or changes an earlier accepted Work.

For a project-local requirement contract, retain the agreed request in a
regular project file and explicitly select the project journal with
`--project`. For example:

```sh
exitbind goal incorporate --project --goal-id import --goal 'Import names safely and show a count' \
  --none-applicable findings,blockers,decisions,externalActions
exitbind goal require --project --goal-id import --requirement R1 \
  --obligation 'Reject invalid input before persistence.' --artifact request.txt
exitbind goal require --project --goal-id import --requirement R2 \
  --obligation 'Persist each valid name only once.' --artifact request.txt
exitbind goal require --project --goal-id import --requirement R3 \
  --obligation 'Show the number of distinct imported names.' --artifact request.txt
exitbind goal cover --project --goal-id import
exitbind goal status --project --json
```

The three texts must be exact excerpts of `request.txt`. `goal cover` records the
Lead's judgment that the finite set covers the agreed scope. An exact excerpt
or digest does not establish that no natural-language meaning was omitted.
Keep any additional findings, blockers, decisions or external actions in the
existing goal categories; they remain closure conditions.

A configured project checker must exercise the declared behavior. This example
assumes `check.sh` checks R1 and R2:

```sh
exitbind work begin change --goal 'Validate input and duplicate-safe persistence' \
  --goal-id import --requirement R1,R2 --artifact check.sh \
  --check-command 'sh check.sh R1 && sh check.sh R2' \
  --review-policy required --project-goal --detail
```

Follow the returned current context and action forms for scope, implementation,
actual checks, review and Lead acceptance. Coverage is frozen before execution. `--scope integration` declares that the checker tests the final composition; listing all IDs alone does not make that declaration.
`goal assign` cannot convert an unrelated successful Work into support. A lost
begin reply is recovered with `work resume` or the known `work detail` route;
do not repeat begin. `goal require`, `goal cover` and repeated identical mappings
have no duplicate effect. A new Work is a new assignment, not an idempotent retry
of begin.

## Validate the final integration

Passing the separate parts does not establish correct composition. Create a
legitimate validation Work on the current integrated inputs, covering all agreed
IDs and exercising their interaction:

```sh
exitbind work begin change --goal 'Validate the complete import behavior' \
  --goal-id import --requirement R1,R2,R3 --artifact check.sh \
  --check-command 'sh check.sh all' --scope integration --review-policy required --project-goal --detail
```

After its actual checks, selected review and Lead acceptance, use the returned
Work identifier as `NEW_ACCEPTED_WORK` below. When it replaces earlier validation
contributors, make that decision explicit:

```sh
exitbind goal assign --project --goal-id import --requirement R1,R2,R3 \
  --result-ref NEW_ACCEPTED_WORK --disposition replace
exitbind goal close --project --goal-id import --result-ref NEW_ACCEPTED_WORK
exitbind goal status --project --json
```

Replacement retires the selected items' earlier active mappings and retains
history. It never removes requirements or reopens accepted Work. Without
replacement, every active contributor remains required. Correct a meaning with
`goal require` using the same ID and its new agreed source excerpt: the revision
increases, old meaning remains in history, coverage needs confirmation, and old
support cannot satisfy the new revision.

Exitbind automatically supplies the completion block in `presentation.terminal`
on existing goal and bound Work responses only after current whole-goal checks,
selected review, final integration and explicit Lead closure. Finishing a part
does not emit it. Ordinary `goal close` and `goal status` print only the block
when this named goal is currently complete; `--json` retains structured evidence
and the same product-owned block. No extra display command or model call is
needed. Stale or unknown evidence suppresses it without erasing historical
closure.

Currentness conservatively covers tracked and non-ignored project files, or all
walked files outside Git, excluding Exitbind state. A shared input or checker
change invalidates prior support even when its result artifact stays unchanged.
Ignored/external files, environment, remote services and time are not covered.
The declared checker must be a regular non-ignored project file named by the
check command. The freeze covers that project file and the bytes of the one
outside script the command names; the script's environment and the files it
sources are not frozen (a sourced tracked project file is still covered as a
product input), so a per-Work input such as the comparison base belongs
there or in a ref resolved at run time, never as a literal in the script.
This relationship and checked evidence are observable; whether
that checker adequately tests the requirement remains a review judgment.
Project identity includes the canonical root path: recovery in the same project
is supported, while moving this goal to another path requires new validated
work. This is not a cross-path portability claim.

A native Goal may follow an exact, recorded same-Goal Work successor created
under a changed configuration when the saved member configuration and the
explicitly selected endpoint configuration both validate the original project,
state root, and session owner. Exitbind checks every recorded supersession
claim and only recognizes configurations whose identities are available from
that saved member or the selected endpoint; it does not search for missing
intermediate configurations. If any link or identity cannot be verified, the
member remains unresolved and cannot support current closure.

## Reproduce the process scenario

From this source checkout, run:

```sh
cargo test --locked --features repository-checks --test goal_basis_requirements \
  goal_requirements::three_requirements_multiple_works_interruption_drift_composition_and_closure -- --exact --nocapture
```

The packaged CLI creates an isolated import example with a shared format file
and a retained names file. Repeated imports check the saved bytes for duplicates;
rejected input must leave those bytes unchanged.
It shows partial observed checks with one unmapped item, recovery in new CLI
processes, shared-format drift, passing individual checks with failing
composition, a new integrated validation Work, explicit closure and stale
readiness after a later change. Normal CI runs this target. Its role decisions
are deterministic fixtures: the scenario proves process and evidence behavior,
not an independent semantic review, live-model handoff, human adoption or a
quality/token advantage. No private helper or raw goal-ledger editing is needed.

This bounded path allows at most 32 requirements, 128 mappings and 32 corrections
per requirement. The agreed source is at most 32 KiB; an exact meaning is at most
1024 bytes. These limits keep the local representation finite. Existing ordinary
multi-obligation goals and older single-Work continuation records retain their
supported behavior.
