# Consume the current command, then recover its result

## Native result text and inspection

Native `summary` and `reason` are single-line text without control characters.
Each is bounded to 8192 UTF-8 bytes; the summary cannot be empty. Keep multiline
evidence in its original artifact, using the required evidence references.
Never rewrite retained evidence to make a result valid.

`work act WORK --inspect --json` separates process exit and observed turn from
the retained result and safe next action. A provisional result has a bounded
`result.validation` diagnosis (`valid`, `invalid`, or `unavailable`) without
revealing its text. Other result states have null validation; null does not
mean valid. A valid result alone grants no retry: follow `nextAction` and the
current assignment. Live or uncertain effects, an advanced assignment, reviewer
ownership, and an already used bounded retry retain their existing refusals.
Preserve original invalid results and use supported readback for a lost reply.

Use the executable, configuration and project returned by the current action.
The configured coordinator owns the task's meaning and final user report. A
pending recipient identifies a particular role and assignment. It does not
change the parent session's identity. `displayName` is an owner-chosen human
label; the agent key, role, native name and rights retain their own meanings.
When asked your conversational name, answer briefly with the configured parent
coordinator's display or conversation name, if known, without an unrequested
platform preface. Answer actual host or model questions truthfully.

Capture a command's process status, complete stdout and stderr separately before
decoding. Keep private captures outside the project's tested inputs. A nonzero
status is a failed command. A decoding error after a successful mutation is an
inspection problem: read back the saved Work or result before another action.
Never repeat a successful begin, return, check or acceptance to repair a summary.
If a permit reply is lost, recover it with the exact same request ID.

| Operation | Successful stdout | Options and failure handling |
| --- | --- | --- |
| `version --json` | Flat JSON with version, commit and executable digest | It accepts no configuration option. Compare the digest with trusted executable evidence. |
| `init` | Human-readable setup report | Use `setup --json` for a structured setup preview. Do not parse init prose as JSON or repeat a successful initialization. |
| `work detail WORK --json` | Current recipient, context and action forms | `next` belongs to the next/resume response; detail carries `actionForms`. Use its declared fields. |
| `work permit` | JSON, including `allowed` | Execute the exact emitted argv. This operation does not accept an added `--json`. |
| Memory transitions | JSON event and current `nextAction` | Follow that command; inspection's `--json` option is distinct from transition output. |
| A refused operation | Nonzero status; some operations return a structured refusal on stdout, while argument/load errors use stderr | Preserve both channels and status, then inspect that operation's contract. Inspect effects when the caller cannot determine whether an operation completed. |

JSON values retain their declared types: a boolean is a boolean; an omitted or
null object cannot be iterated. Parse only the response for the specific
operation. There is no universal option suffix or shared next-action shape.

## Read complete instructions once, display only what is needed

A complete current detail supplies the current role profile, rules, task,
evidence and exact actions. Consume all required instructions. Preserve the
complete response through the host's normal protected capture or native
artifact when that capability exists. Display selected fields for a later
inspection instead of printing the same context, escaped evidence and action
forms again. Bound both each displayed item and their combined batch to the
host's output budget. A batch of individually valid responses can still exceed
that budget; serialize those reads or retain them before projecting a summary.

`begin --detail` returns the complete detail as the response itself. Ordinary
begin, return, check and permit responses may instead carry a current actor
projection in `currentDelivery`, with the current action alongside it. A
`work_actor_context` can have `complete: false` for the whole detail while
`requiredContentComplete: true` identifies the included current instructions.
Consume the applicable instruction, assignment and evidence bytes before the
next dependent action. A same-actor continuity or reuse marker is useful only
when the host has already read the matching content identity; it is not proof
that anyone read it. If the recipient or required content changed, or the host
cannot establish continuity, follow the emitted full-detail route and account
for that read. Do not treat an incomplete projection as complete detail.

For transferred Worker or Reviewer forms whose delivery is not verified in the
receiving session, follow the exact `recipientHandoff.command` first. Its
read-only `work detail WORK --context TOKEN --json` compares the current
assignment, recipient, subject, ledger head, inputs, instructions and evidence
before showing current forms. A changed or unavailable required fact refuses
without an effect. A separately optional session Goal can remain unavailable;
the read does not import its parent's values. When delivery is already verified
in the acting session, the current direct forms remain usable. A
`required_context_missing` handoff names the missing material and offers a
scoped read; dependent mutation and approval forms are withheld.

When grouped detail exceeds its output bound but the required content remains
readable, `section_reads_required` offers the current full-next route. Read all
pages of its assignment, evidence and recipient sections, and the task section
when applicable. Verify the Work, binding, offsets, lengths and hashes before
using its current forms. The route does not record a read or grant permission.

The actor projection keeps the selected guidance bodies and their identities
while omitting memory reference transport paths. Existing scoped read routes
remain available. Explicit `work detail` and `begin --detail` retain their
full-detail representation; native delivery proofs use the canonical
recipient. The recipient profile path and observed checker path in explicit
detail are typed instruction and preparation fields, not memory transport
references. If the required delivery or a complete command cannot fit the
readable response bound, the response says so and retains its supported
read-only recovery path.

Compact `work next` and `work resume` retain their 8 KiB response bound. An
ordinary mutation or readable detail can include a required actor body within
the existing 256 KiB readable bound. The recorded-result regression also
checks an independently verified actor body separately from the remaining
metadata's 8 KiB in its fixture. Its structural measurement substitutes fixed
fixture paths only for independently validated executable and configuration
operands in known typed route argv; the actual response remains unchanged and
its 256 KiB check counts every byte. That measurement is not a general 8 KiB
guarantee for every mutation's metadata. Count every emitted byte, both streams,
and any additional required acquisition when comparing a complete journey.

`beginPreparation` is an observation and, for an empty starter, an inert
boundary proposal. It does not execute the check or amend the configuration.
Review and explicitly select proposed paths and commands before applying them
through the supported setup or successor route.

The displayed `beforeEditing` form describes an advisory Work permit for a
direct host workspace. Mediated managed file effects and a selected controlled
launch use their existing grant and successful preflight requirements. A
displayed advisory label does not grant authority or bypass either check.

In grouped detail, `sections.assignment.projection.residualRecoveryAliases`
maps each removed equal `residual.context.recovery` field to its source field
in `residual.context`. Only fields actually removed appear in that map;
unequal and absent fields keep their original meaning. The scoped assignment
section route continues to provide the original section bytes. A reader that
used a fixed residual recovery path must follow this alias metadata or read the
scoped assignment section; an arbitrary fixed-key reader is not automatically
compatible with the presentation projection. Native proofs and historical raw
readers retain their own canonical content.

When details are incomplete or the host cannot retain a full response, follow
the exact public section/expansion routes. Section responses state the byte
count, encoding, hash, offset, completeness and next page. Decode and verify all
pages before treating that section as complete. Missing mandatory instructions
stay missing; an output limit never grants permission. Refresh a stale binding
through the supported current route. Do not invent a private launcher or edit
Exitbind source to finish an ordinary project.

If the first response has already been cut and cannot be parsed, use
`work next WORK --json` with the same executable/configuration when the Work
is known, or `work resume --json` when its handle was lost. These are read-only
recovery; do not repeat the original mutation. Follow `current.details` for
assignment, evidence, tasks and **recipient** independently when those section
routes are present. A current navigation step may instead provide a complete
`full.command`: execute its argv unchanged and compare its Work and binding.
That route returns `work_detail` with `actionForms` and `recipientContext`; it
does not return the `next` shape of `work next --full`. Exceptional or partial
responses can name another read-only recovery route; follow the route actually
emitted. The recipient section contains the current role profile, project rules
and selected lessons. Current v2 section routes page 4 KiB of exact content,
including profiles too large for inline detail. Verify every page's binding,
offset and final hash. Historical section routes retain their 24 KiB paging.
The host's output limit must still fit one page's encoded response; Exitbind
cannot recover text a host discarded or change that host's limit.

## Routine Lead decisions

After consuming the current required instructions and action, use
`work detail WORK --view action --json` when diagnostic inspection is needed.
Its navigation is bounded to 8 KiB, with separately bounded recipient guidance;
it is not a replacement for the complete delivery above. Each command that it
does expose is complete. When a whole command cannot fit, the view marks it
unavailable instead of emitting an argv prefix for the reader to repair.
The optional expert `fillRoute` is a `templatePrefix`, not an executable
`argv`: a choice and its documented values must be selected first. Ordinary
execution uses the complete command on the selected choice.
It also carries the guidance bodies and lessons delivered to the current
recipient for its phase, each with its read route; read them before dependent
work. It still marks instructions incomplete (profile, rules, assignment and
evidence stay behind section routes): this is navigation, never review or
acceptance evidence. Verify the current binding and applicable grant. When the
recipient or required instruction/evidence content changes, acquire and consume
the applicable complete current bytes before the next dependent effect. At
substantive review or acceptance, inspect complete relevant artifacts and
negative cases; earlier acquisition and an approval
label do not substitute for current evidence. Retain full responses through
protected host capture, then display the needed fields and one next command.
Without complete capture, use exact expansion pages and verify every required
byte. An ordinary step that already supplies all current required bytes and a
complete action needs no duplicate discovery read. Expand changed required
sections as needed. Never treat a truncated model-visible projection as complete
delivery.

For `work resume` in a Git worktree, the tested-input identity retains the
existing SHA-256 format. Exitbind can hash clean blob bytes from Git and reads
actual worktree bytes for changed or uncertain paths; staging or committing
unchanged content does not itself change that identity. This relies on the
normal trusted Git index and status observations, not a claim that a Git
SHA-1 object name has SHA-256 collision resistance. The non-Git walk limits
remain separate; Git listing, byte and request-time limits still apply.

Native `goal recover` may additionally select terminal blocked Source Works
for uncredited retirement. `--retirements` takes a JSON array whose objects
contain exact `work`, `reason`, and accepted `replacement` Work IDs, and the
owner must explicitly supply `--source-writers-quiesced`. This assertion means
that all writers of the selected Source Works, including older producers,
remain stopped through application and every later governed use. It is not an
OS fence and does not excuse an observable active or unknown operation, pending
admission, child, held result, changed claim, or unavailable evidence. If that
condition cannot be maintained, obtain a fresh owner selection. Preview and
apply use the exact emitted binding; the Source membership and the retired
Work's unaccepted ledger and accounting remain unchanged. The replacement's
recorded acceptance is a selection basis, not credit for the old Work, and a
current checked and reviewed integration is still required.

For a Goal with several explicitly selected foreign source groups, add
`--upsert-group` and the exact canonical absolute `--source-config` path to
the read-only preview and repeat the emitted apply route.
For a named-requirement Goal this explicit version-2 route is also required
for one foreign group; each contributor must already have current passing
checked evidence, independent review and Lead acceptance. Named recovery
retains every member and refuses historical, retirement and uncredited
owner-correction selections. It does not map foreign acceptance to an owner
requirement. Finish owner mappings before the Source integration freezes the
shared Goal inputs.
The exact source project, state, roots and local identity select one group;
an alias cannot establish a separate group. The complete Goal head binds the
preview and apply, and same-request replay retains its original binding. Each
group's current integration binds that group's selected decision and shared
Goal/journey inputs and the current owner configuration, independently of
additions to the group collection. Existing v1 integrations have no prior
owner-configuration stamp; their version-2 binding starts at migration.
Other groups and original Work/accounting history are preserved. An existing
retirement selection remains bound to its original group. Version-1 recovery
records read unchanged; the first explicit group upsert writes version 2, so
the same session needs a verified compatible reader and Stop hook before any
such record is activated. See [native Goal recovery](../REFERENCE.md#native-goal-recovery).

The selection is an optional top-level Goal record field. Older readers retain
their known fields, but cannot validate a new subset integration; a historical
closed display is not a current readiness decision. If an old writer removes
the optional field, the latest absence wins: a later reader requires a fresh
selection rather than restoring authority from an older event. With no
selection, the earlier recovery request and integration digests are unchanged.
If an older recovery writer carries the same well-formed selection into a
different recovery decision, the raw field remains history but is ineffective:
it supplies no retirement or accepted credit. To use that route for closure,
the owner must make a fresh current selection and complete a checked integration.
The selection also binds the Goal text; an update that changes that text drops
the selection and requires a new explicit owner decision, even if the Goal ID
is unchanged. Same-Goal category updates preserve it.
Goal status and ordinary display projection use the existing cooperative
observation limits and report unavailable currentness when they cannot
establish the evidence. These limits do not cover every read-only command or
owner-bootstrap path and are not a hard operating-system latency guarantee.
After owner verification, SessionStart
does not revalidate previous task progress: it shows Goal metadata with unknown
currentness and omits current task counts until an actual observation is
performed. If the owner cannot be verified, the recovery context reports that
it is unresolved and preserves any previous non-authoritative human display
cache; that cache is not a current readiness decision.

For a compact completion response, close the whole conversation Goal with
`goal close --direct --goal-id ID --view event --json`. The response carries the
completion event and `presentation.terminal`; direct completion has no `EXIT
READY`. If the close reply is lost, read `goal status --view event --json` once
to recover the same event ID and terminal text without changing the journal.
On a repeated close, the event view is idempotent and omits the terminal.

## Report the requested outcome

Start the human report with the useful result and the checks actually completed,
in the user's language. If a permitted recovery finished the work, explain its
meaningful tool incident briefly after that result. An optional export or
display failure does not reopen completed project work. Preserve that failure
in the technical record. Required review, permission, inputs or uncertain
effects remain concrete unfinished user outcomes. Do not fabricate acceptance
or a whole-goal terminal; forward only the current producer's actual terminal.

## Contributor checks

Discover an unknown path once, then reuse the actual repository and task roots.
Inspect the package's actual targets. List test names before choosing an exact
filter, and use `scripts/assert-test-ran.sh` for a one-test coverage claim.
Exit zero with zero tests is insufficient. Format, type-check and exercise the
changed boundary before the required complete native pipeline.

Run `scripts/ci-local.sh --preflight` with the intended target, fixture and log
roots, and launch its dependent pipeline only when preflight succeeds. A shell
caller can use `preflight-command && dependent-command`; two unrelated tool
calls must likewise inspect the first status before launching the second.
Keep one heavy local pipeline. A held target lock, foreign cache or failed
preflight preserves existing files and stops admission.

Inspect the owned native handle, process group, saved status and boot/process
identity before any retry or lock cleanup. An absent old PID after a restart is
insufficient. Remove only an owned lock whose operation is known to have ended;
retain unknown outcomes and use the Work's supported recovery. A returned
binary alone is not a complete-suite pass. A timeout is neither termination nor
permission to replay. These controls cannot prevent every future caller error
or a host reboot.
