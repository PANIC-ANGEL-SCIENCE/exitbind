# Continue after a known-ended check could not save its failure

When a check ends but storage is unavailable, Exitbind can retain its admission
without a durable result. Freeing space does not itself authorize another
execution. Inspect the existing Work with its compatible reader and configuration.
Do not start a replacement Work to reset accounting.

In 0.30.1, the configured Lead can recover a retained storage-failure response
whose process group and capture readers ended, whose cleanup is complete, and
whose partial capture bytes still exist. Preview first:

```sh
exitbind work recover-check WORK --json --config CONFIG
```

For an eligible known-ended storage failure, the read-only response supplies
`ownerDecision`. Preserve its exact
recovery request binding, admission snapshot, earlier observer identity and timeout.
This binding is specific to this preview, with the `check_recovery_request_v1`
domain, current Lead assignment and original admission. A general Work-detail
binding cannot substitute for it. Canonical readers reconstruct the request
binding from the pre-recovery state as well as checking the actual ledger prefix.
After confirming the retained failure belongs to that attempt, set `approved`
to true, supply the Lead's reason, put the complete saved response bytes in
`response`, and set `responseSha256` to their SHA-256. Pass that complete JSON
object through standard input:

```sh
exitbind work recover-check WORK --apply --current-binding BINDING --json --config CONFIG < APPROVED_DECISION.json
```

The decision is limited to 32 KiB. It binds the exact ledger prefix, configured
Lead, admission, original inputs, check policy and retained response. Each
partial capture must match its admitted operation, path, size and digest.
Changed inputs, missing captures, stale decisions, live or uncertain termination,
and incomplete cleanup refuse without launching a check. A lost apply reply can
reuse the identical decision only at its current recovered head; later repair
or another transition makes that replay unavailable.

Recovery records one **Lead-reported failed observation**. A saved process exit0
does not supply passing check evidence when its observation was not committed.
The decision is not an authenticated host observation: the configured Lead must
report the actual retained facts. Local records remain tamper-evident rather than
tamper-proof against their filesystem owner.

Follow fresh Work detail after recovery: the Lead decides repair, then the new
worker obtains its ordinary permit, returns its result, and completes fresh
checks, required review and acceptance. Recovery supplies no permit, check
credit, acceptance or accounting reset.

An ordinary Work's known-ended observed check can become stale when tested
inputs change. Follow current Work detail: a pending Reviewer may only rework or
block, never approve stale evidence; marked runs route rework through a real
Lead disposition, while legacy runs return to the same-Work Worker. That new
Worker result needs a new check, fresh review and Lead acceptance, without
replaying the old admitted check or resetting accounting; quarantine verification
remains one-check with no ordinary repair, and unknown termination stays blocked.

The distinct v8 recovery event requires a compatible 0.30.1 reader for the
affected Work's remaining lifecycle. Keep its original binary/configuration
and all unrelated Work pins. Older readers refuse this action without changing
saved bytes; switching a selector does not downgrade the record. If the complete
failure response or known-ended evidence is unavailable, this recovery route
leaves the outcome unresolved. The distinct lost-caller report below can record
a configured Lead's decision without treating it as a recovered observation.
Source changes, private launchers and hand-edited ledgers are not consumer steps.

For a durable failed observation with unknown termination whose Work is already
blocked, the `work recover-check` preview returns `historical_unknown_termination`.
This is an immutable diagnostic: it identifies the original admission, failure
and blocked head, reports the recorded process facts and separately describes
current input availability. It exposes no captures, recovery decision or apply
command. Changed source does not prevent this historical inspection. `--apply`
refuses; the original Work remains blocked with no check credit. A later process
listing cannot establish the missing original execution identity.

## Report a lost observation caller

When the observation caller is gone but its native outcome was not recorded,
the configured Lead can inspect a read-only preview:

```sh
exitbind work report-lost-caller WORK --json --config CONFIG
```

The preview supplies an `ownerDecision` and an exact apply route. Set `approved`
and a reason, and provide one to four `evidence` objects with `source`, the
retained UTF-8 `content`, and its exact `sha256`. These are Lead-supplied
incident records, not a native check response. Each text is at most 20 KiB and
the entire encoded decision is at most 32 KiB. Send the complete decision on
standard input using the emitted binding and route. Preview changes nothing.
The decision also binds the reporting executable's digest and producer; these
identify its bytes and claimed build metadata, not authenticated source or a
provider. The earlier admission's producer and observer digest remain separate.

New Linux admissions record hashes of host, boot and PID namespace context. A
report requires that available recorded context match the current context and
that the original caller be locally identifiable as ended. An unavailable or
mismatched context, matching live caller, missing start marker or uncertain
lookup refuses. The hashes are comparison aids, not authenticated identities.
On older admissions with no context, the Lead must explicitly set
`legacySameOriginAttested` to true and provide retained incident evidence. The
old host and boot remain historically unverified; an inaccurate Lead assertion
cannot be disproved from the old ledger. An attestation never overrides a
recorded mismatch. Hosts unable to supply the context cannot report a loss, and
the automatic dead-caller closure remains unavailable for their new admissions.

Use a compatible reader for a Work as soon as its admission records the new
observer context, before any lost-caller report is applied. The report event and
work-only protocol-3 marker also require compatible readers. An older reader
refuses these shapes, and a version number alone does not establish support;
retain and select the exact compatible executable for the affected lifecycle.
Admissions without the optional context retain their existing meaning.

The new event records `configured_lead_reported` and preserves the original
admission, producer and accounting. Execution, descendants, capture and cleanup
remain unknown. The report starts nothing, sends no signals, and gives no check
credit, mutation permit, retry, repair or acceptance. The same exact committed
decision can be replayed while its event remains current; changed or stale
decisions refuse. Use a separately reviewed isolation plan and the existing
quarantine route before any independent verification. An accepted implementation
Work in another worktree does not substitute for the same-root plan Work.

On Linux, new observations use a fresh exclusive observer process to own and
reap their checker descendants, including children that change session. The
caller never becomes a process-wide subreaper. Exact checker status and raw
streams remain separate from the private termination proof. The observer waits for normal background children to end within the observation
budget and sends no cleanup signal on that normal path. Timeout cleanup signals only currently owned children, remains bounded
and remains a failed observation even when all children are reaped. Missing or
incomplete proof keeps termination unknown. This does not retroactively resolve
an older unknown execution or provide a sandbox against hostile processes.

## Verify a separate artifact while preserving an unknown execution

An eligible Work whose current observation is durably failed with unknown
termination or has a configured-Lead lost-caller report, including a blocked
Work, can receive a separately authorized quarantine verification. The original
Work stays unknown and uncredited. This route does not retry, repair, supersede,
or reset the original execution. An unreported running observation is
ineligible. Earlier ended check history stays intact; eligibility is determined
by the current admission.

First obtain current acceptance of a separate feature Work that checks and reviews
the verification plan. Its Worker artifact is a JSON object with
`kind: "quarantine-verification-plan"`, `protocol: 1`, and a `plan` object containing
`environment`, `effectInventory`, `artifactSha256`, `inputsSha256`, `command`,
and an explicit typed `basis`. The accepted plan's basis is frozen as the new
verification Work's basis; the original Work's legacy basis is preserved as-is
and is never retrofitted.
The artifact hash identifies the exact bytes to return in the new verification;
it is distinct from the plan report's own hash. The environment and effect
inventory must describe the actual permitted execution. Their hashes are
commitments to that reviewed plan; Exitbind does not create an operating-system
sandbox from these declarations.

The configured Lead previews the separate admission using the original Work's
current binding:

```sh
exitbind work quarantine OLD_WORK --feature-config PLAN_CONFIG --feature-work PLAN_WORK --artifact-root state --artifact FROZEN_ARTIFACT --request-id ID --reason REASON --current-binding BINDING --json --config ORIGINAL_CONFIG
```

Use the emitted apply command with the same executable and configuration. The
plan Work may use a different configuration, but must share the product and state
roots and have compatible Lead and reviewer identities. Stale source, changed
artifacts, unaccepted plans, retained children, or conflicting Goal admissions
refuse the start. Preserve the original binary, configuration, ledger, captures,
and accounting.

To verify only the artifact without selecting or changing a native Goal, add
`--work-only` to the preview and follow its emitted apply command. This mode
does not claim whether the original Work has a Goal association. It keeps every
existing Goal journal unchanged and requires the same current configured Lead,
same roots, independently reviewed current plan and exact frozen inputs. Its
marker records `associationMode: "work_only"`; the original admission still
reserves only one verification across either mode. A work-only verification
cannot become a native Goal member or supply a Goal quarantine residual, even
if a Work is linked later. It gives no original check credit or repair authority.
An ordinary explicit result reference remains distinct from membership relief.
Work-only does not accept an owner-configuration option or a follow-up check.

If the original native Goal belongs to a separate project configuration, provide
`--owner-config OWNER_CONFIG` on the preview. It must resolve to that existing
fixed Goal owner in the current native session; Source keeps its original
configuration. The emitted apply command binds the owner configuration's digest
as well. This does not establish a new Goal or change its owner.

Admission reserves one stable verification Work for the original check admission.
Changing the request ID, artifact, or reason supplies no second allowance. After
a lost reply, refresh the original Work's current navigation and binding, then
replay the exact request; it reads back the existing Work without another start.
A recorded start whose Goal link failed exposes that existing Work's link recovery.

Follow the new Work's detail. Its Worker acknowledges the frozen artifact without
implementation changes. It allows one actual observed check, required independent
review, and a distinct Lead acceptance. It offers no mutation permit, replan,
reported-check substitution, check replacement, or repair allowance. An admitted
check is not rerun after an interrupted result; a committed identical request
can recover its recorded event without another execution.

Once a Goal-bound separate verification is currently accepted, the original
native Goal owner can preview `goal quarantine OLD_WORK --source-config ORIGINAL_CONFIG
--verification-work NEW_WORK --request-id ID --reason REASON --json`, then use
its emitted apply command. The new verification must be a real member of that
Goal. The original Work may be the original member or its exact validated
same-Goal successor; the residual preserves the original member and its actual
unknown endpoint.
The Goal retains the original as `quarantined_uncredited`, separately from
historical fixtures and current accepted results. Earlier accounting, unknown
facts and the observation's provenance stay intact. Every other original
outcome, admission, currentness check, and closure gate still applies.

## Keep a local Linux check running after the client leaves

The owner can declare eligible computers in `.exitbind/check-sites.json`
under the selected private StateRoot. Use a private file owned by the operator
with mode `0600` on Unix. Replace the file atomically when changing availability
or scope. Keep an opaque site ID for the same enrollment. A replacement machine
gets a new ID and fingerprint even if its label stays the same. Include
`expiresUnixMs` for a temporary enrollment. Set `revoked` to true to retain a
revoked entry, or remove it. The registry follows the project's existing local
filesystem authority.

Use `exitbind work check-site-identity --config CONFIG` on the declared host to
collect the comparison-only machine fingerprint, OS and architecture.
Transfer only those site facts through an existing authorized route. Use
`exitbind work check-sites --config CONFIG` to validate and list the registry.
Use private aliases for labels and keep the inventory out of project source
and public reports.

Replace the illustrative fingerprint and command digest with the values from
the identity and plan commands. Set Unix millisecond times after confirming
health, available resources and process and storage lifetimes.

```json
{
  "version": 1,
  "checks": {
    "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb": {
      "runtime": "rust",
      "expectedMs": 60000,
      "memoryMiB": 1024,
      "diskMiB": 512,
      "resultRetentionMs": 60000
    }
  },
  "sites": [{
    "id": "site-01",
    "label": "Linux builder",
    "hostSha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    "projectId": null,
    "callers": ["lead"],
    "checks": ["bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"],
    "os": "linux",
    "arch": "x86_64",
    "runtimes": ["rust"],
    "observation": {
      "health": "ready",
      "validUntilUnixMs": 0,
      "processUntilUnixMs": 0,
      "storageUntilUnixMs": 0,
      "memoryMiB": 2048,
      "diskMiB": 1024
    }
  }]
}
```

Use the configured project ID, or null for a portable project without one.
Caller names are configured agent keys. A plan lists registrations matching
that caller, project and command. The optional top-level `checks` table sets
requirements by command digest. The baseline resource requirements are
1 MiB of memory and 16 MiB of disk. Site observations record `ready`, `busy`,
`stalled`, or `unavailable` with a validity cutoff. An omitted observation is
unverified. Local selection also checks current available memory and
state-volume disk capacity. Declared remote capacity and runtime observations
support handoff planning under existing authority.

From a Work with a pending check:

```sh
exitbind work check-plan WORK --timeout-ms CHECK_MS --duration-ms CLIENT_WAIT_MS --json --config CONFIG
```

The planner shows the configured Lead's scope by default. Add `--agent NAME`
to preview another configured caller's view. A preview selects an inventory
view. The host's current native selector and verified Work Goal association
determine launch authority. The pending `work next` response offers a read-only
planner route when the context is supported and the complete route fits.
The client wait is an estimate for planning. Use the local launch command from
the Work's verified native owner session. A different session, including a
session that adopted the Goal for reading, must return to the owner session
for launch. Pending Work with uncertain ownership remains available through
the established synchronous route.

An ordinary unassociated Work with no native selector can use the existing
local operator scope when its committed no-native-admission proof is present
and valid. This scope trusts the operating-system owner of the private project
files and the host's native selectors. It supplies no OS or remote-agent
authentication. The plan binds the caller context. The launch and recorder
revalidate it alongside the selected site, frozen Work, policy, inputs and
executable.
A changed selection calls for a fresh plan from the current Work. An eligible
handoff uses an already authorized route before starting Work at the other
site. Enrollment does not grant network access, input transfer or credit on
another Goal. The synchronous `work check` remains available without enrollment.

A detached launch creates a Linux session for one recorder that owns admission,
the checker deadline, bounded captures and locked commit. The launch selection
binds the private registry revision and opaque site ID. Health, capacity and
labels are used to authorize and explain the launch. The durable admission
identifies the actual observer with host, boot and PID-namespace comparisons
and the exact Work, checker policy, input and execution budget bindings. It
carries no machine label or inventory. Read the Work for the durable admission
and outcome:

```sh
exitbind work check-status WORK --json --config CONFIG
exitbind work check-status WORK --event ADMISSION_SHA256 --duration-ms WAIT_MS --json --config CONFIG
```

Without an event selector, the reader finds the latest admission and keeps that
identity while waiting. The optional wait is limited to 60 seconds and leaves
the original deadline intact. Copy `observationEventSha256` to select the same
admission from another client. A verified reference requires the original
verdict, current bindings and both retained streams. A later result for the
same check slot can make the earlier verdict historical without erasing it.
A recorded exit code of one remains a checker failure. The reader starts nothing and makes no repair. A
missing admission or lost recorder leaves execution unresolved. Inspect the
original Work without replaying the launch. Process supervision uses the
original host's existing deadline and continuation controls. Ending the waiting
client leaves the recorder running. A host shutdown or recorder death can leave
termination or storage proof unavailable.

## Delegate one full check on an original Goal

Two registered Linux installations can exchange a signed admission and receipt
using an already authorized transfer path. Start with an open native named
Goal and its current Work on the original installation. The observing
installation uses a separate local-mode configuration, StateRoot and source
checkout. Both existing site registries need authorized entries for both
computers under the same project ID, caller and checker command digest. Add
this optional object to each participating site entry.

```json
{
  "delegation": {
    "publicKey": "ssh-ed25519 BASE64_PUBLIC_KEY_WITHOUT_COMMENT",
    "executableSha256": "EXACT_EXECUTABLE_SHA256",
    "configSha256": "EXACT_CONFIGURATION_SHA256"
  }
}
```

The signed admission binds the normalized per-check requirements from the
origin registry's `checks` entry for the selected command. This covers
`runtime`, `expectedMs`, `memoryMiB`, `diskMiB` and `resultRetentionMs`,
including the existing defaults. Configure the same requirements in the
recorder registry. The recorder checks the binding before reserving a
launch and during recording. The origin rechecks it before committing the
first result. Formatting and other check entries do not affect this binding.
Use an admission with this binding from a compatible producer.

Pin the public key and exact installed executable and configuration on each
computer. Use distinct authenticated operator keys for origin and recorder.
OpenSSH verification requires `/usr/bin/ssh-keygen` with support for
`-Y verify`. Keep private keys with the trusted operators or in separate
signing hardware. The recorder does not read or use a private key. Only sign
the exact output from the trusted Exitbind process. Do not sign checker output
or a receipt obtained from untrusted storage. A checker with the recorder
operator's OS permissions can affect that operator's files. The OS account,
installation, admitted checker and input/runtime provisioning are within the
recorder's trust boundary.

On the originating Goal owner's installation, admit one full check. Plan
enough time to move the admission before its absolute deadline and move the
result before the registered storage or authorization expires.

```sh
exitbind work check-delegate WORK ORIGIN_SITE OBSERVER_SITE \
  --timeout-ms CHECK_MS --config ORIGIN_CONFIG --json > admission.json
jq -j .payload admission.json > admission.txt
ssh-keygen -Y sign -n exitbind-check-admission-v1 -f ORIGIN_PRIVATE_KEY admission.txt
jq --rawfile signature admission.txt.sig '{payload, signature: $signature}' \
  admission.json > signed-admission.json
```

Transfer the signed admission to the recorder. Provision its checkout
independently, with the same covered files and checker bytes. The current
tested-input fingerprint covers included relative paths and their file bytes
or symlink target text. Executable modes, ignored or external files,
environment, services and time are outside that fingerprint. Provision
those dependencies under the existing check authority. Delegation grants
no access and performs no network transfer.

Run the observer in a process whose lifetime is independent of the waiting
client. A duplicate request retrieves the same retained outcome or reports
an admission with an unresolved result. It cannot restart the checker.
Keep the current attempt if the observer itself is lost.

```sh
exitbind work check-execute --config RECORDER_CONFIG --json \
  < signed-admission.json > receipt.json
jq -e 'has("payload")' receipt.json > /dev/null
jq -j .payload receipt.json > receipt.txt
ssh-keygen -Y sign -n exitbind-check-receipt-v1 -f RECORDER_PRIVATE_KEY receipt.txt
jq --rawfile signature receipt.txt.sig '. + {signature: $signature}' \
  receipt.json > signed-receipt.json
```

Transfer the signed receipt to the original computer. It carries the
terminal evidence and both captured streams for a completed process. An
observation failure or timeout carries its known termination status, with
any partial native capture retained on the recorder. Import verifies the exact
admission, current authority, inputs and captured bytes before commit.

```sh
exitbind work check-import WORK --config ORIGIN_CONFIG --json < signed-receipt.json
exitbind work check-status WORK --config ORIGIN_CONFIG --json
```

The owner still needs independent review, Lead acceptance and explicit Goal
closure on the original Work. The ordinary Reviewer detail identifies the
verified delegated receipt, its admission, the recorder's executable
digest and the producer that wrote the check event. The owner can inspect
the retained receipt and captures with the recorder offline.
`work check-status` reports stale evidence when the current tested inputs
differ, even after acceptance or Goal closure. It retains the historic
verdict and withholds a current receipt until the exact inputs return.
A conflicting receipt cannot replace the first result. A checker failure
retains its exit or signal. A timeout, loss of proof or unresolved execution
grants no pass or new launch.

To withdraw an active recording, revoke a participating entry in the
recorder's registry using the normal atomic registry update. The recorder
checks current local authority before launch and during controlled capture.
The same local supervisor handles termination. Keep an unobserved or
unconfirmed end unresolved. Also revoke the entry in the origin registry
to withhold further import. An offline recorder cannot see edits to the
origin registry. Send revocations through the authorized administration
path and keep the absolute deadline. A prior verified receipt retains its
historical provenance, while the Work still checks current inputs and proof.
A repeated import does not apply a new result.

Existing local and reported checks use their existing routes. This initial
delegation supports the full checker slot on an ordinary named native Work
with the marked observation protocol. It does not accept a preservation-only
slot, project continuation or an owned-output preparation policy. Use a
capable reader for a Work once it has a delegation event.
