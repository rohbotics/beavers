# Field Day and California QSO Party

Both packages are pinned to **2026** rules. New rule years require a new verified
snapshot; the logger does not assume that next year's rules are unchanged.

New logs retain the Lua package source, reference data, content hash and runtime
identifier in their immutable definition. Older native-engine logs remain native;
there is no silent conversion. See [activity engine details](activity-engine-api.md).

## Start and resume

Run `cargo run` (or choose `--database PATH`). A new empty log opens setup. Choose
**New log** to create a configured contest, then use the session selector to
switch. Earlier logs and parked drafts are retained. The last opened session is
remembered locally; `--session UUID` overrides it. Old prototype sessions remain
unconfigured logs and are never silently converted to a contest.

Setup collects the station's actual location, class/category, planned operator
callsigns, logger, maximum power/source, and optional submission contact details.
The resulting definition/configuration snapshot is immutable. Create another
session to change the contest/on-air setup. Submission name, email, address, club,
bonus documentation and off-times can be completed later in **Review & export**;
these have their own append-only local report history.

Every configured log supports scoring and submission-file export, including logs
used for rehearsal. There is no practice/official mode. Date mismatches (including
CQP off-times) appear in review as advisory warnings, without suppressing scores
or blocking export. Timestamps are preserved exactly; the operator decides which
files to submit. Other configuration, review, band/mode, attribution and file-format
checks remain in place. For historical paper logs, correct UTC in **Contact details**
while editing.

Older stored configurations may contain an obsolete `practice` field; it is ignored
when reading them. Original definitions are not rewritten. Old generated log names
are displayed without their former practice suffix.

## Field Day

Supported: one main station, fixed setup, classes A–F, phone/CW/digital, six contest
HF bands and 6m/2m/1.25m/70cm/33cm/23cm. Frequency and radio mode are manual. Phone
includes USB, LSB, AM and FM; all non-CW digital contacts share the digital scoring
category. The privilege overlay remains US 20m only and is advisory.

- Duplicate scope is callsign/band/contest-mode: USB and LSB are the same mode.
- Phone earns 1 point; CW and digital earn 2.
- The power multiplier uses the maximum power declared for the whole operation:
  5 for eligible battery/renewable QRP, otherwise 2 through 100 W, otherwise 1.
  Vehicle-charged batteries are treated as generator power, not renewable QRP.
- The 2026 maximum is 500 W for A/B/C, 100 W for D/E/F.
- Bonus quantities, class eligibility, caps and evidence descriptions are validated.
  Bonuses are added **after** the power multiplier. Nothing claims the web-entry
  bonus automatically: claim it only if actually submitting through the web app.
- The event window is June 27 1800 UTC–June 28 2100 UTC. The configured operating
  interval is 24 hours, or 27 with the operator's late-setup declaration.

Exports include a band/mode dupe sheet, a summary worksheet, ADIF, review notes and
an exact configuration/report/revision manifest. Complete the official ARRL entry
and attach the actual bonus documents yourself. The worksheet is not the official
ARRL summary form and generating files does not submit an entry.

GOTA, satellites, microwave bands above 23cm, separate bonus-station callsigns,
and multi-station coordination are not implemented. The UI states the main-station
scope. Unknown/unsupported bonus codes cannot silently add score. Site eligibility,
third-party operation, actual power sources, direct initiation, absence of repeaters,
and validity of supporting evidence require the operator's review.

## CQP

Supported: one fixed location/radio, **SO, SOA, MS**, California and outside-CA
entries. The physical radio location controls the entry, never the callsign prefix.
SO/SOA setup requires one person to operate and log; MS requires two planned
transmitting operators. Operators can hand off within the configured roster using
the operator/logger fields; these identities are retained in snapshots and source
revision attribution. MS's ten-minute operator rule and at least two actual
transmitting operators are checked during review.

- Exchange: positive serial plus county (CA) or state/province/DX (outside CA).
- The 58 official county codes and current US/Canadian codes are bundled offline.
  County name searches require explicit confirmation, like Field Day sections.
- **2026 CW and phone contacts both earn 3 points.** Digital is not eligible.
- Duplicate scope is callsign/band/mode, plus received CA county for county-changing
  stations. Each received county in a county-line exchange earns its own credit.
- CA entries work everyone; their multiplier is states/provinces (a CA county maps
  to CA), with DX contacts earning points but no multiplier. Counted multipliers
  cap at 58 despite 63 possible state/province regions. Outside CA, only California
  contacts earn credit and the multipliers are the 58 counties.
- Six HF bands only. US CW contacts in phone sub-bands are ineligible, except on
  160m. Non-US CW sub-band compliance is explicitly operator-reviewed; the logger
  does not pretend the US allocation profile applies worldwide.
- SO/SOA operating time is limited to 24 hours within the 30-hour event. Enter
  explicit off-times of at least 15 minutes in Review. Invalid/overlapping intervals
  and intervals containing contacts are flagged.

For a **received** county-line QSO, use `/` or `+` between counties (e.g.
`ALAM/SCLA`). The physical QSO remains one immutable contact; scoring and Cabrillo
expand it to county credits using the same serials. Operating from a county line,
mobile/expedition location changes, M/2 and M/M are not supported.

### Serial lifecycle

A serial is committed with its workspace **before** it appears in the sent
exchange on either display. It starts at 1 and increments across bands/modes for
this one-radio station. While correcting, the allocated current exchange is parked;
corrections show the historical sent serial. Saving consumes the reservation and
clears/restores the appropriate draft in one transaction.

**Abandon exchange** records abandonment and issues the next serial. Deletion does
not release an already-used number; undo restores its original serial. Restart and
backup restore recover an unfinished allocation. Retrying a failed save does not
allocate again. Known transmitted serials in immutable history also establish a
high-water mark if local allocation state is older than contact history. This is
local allocation, not a promise of globally consecutive numbers across offline
stations. Distinct owners' allocations and future peer transport remain separate.

Cabrillo 3.0 has no fabricated RST columns. Received county-line contacts expand to
one line per county. Duplicates remain in the file; exclusions use `X-QSO`.
Incomplete copied exchanges can be retained and explicitly reviewed for export,
following the organizer's instruction not to delete them. Invalid times, unsafe
field syntax, unsupported modes, unresolved source conflicts and session-level
category issues require correction before submission export. Organizer log checking
may produce a different final score.

## Corrections, review and interchange

**Notes / flags** stores notes, uncertain copy, and explicit score exclusion.
Corrections can edit UTC, frequency and mode without changing live radio state.
Uncertainty marks a provisional score for review; exclusions retain the record but
remove its points. Correcting, deleting and restoring a contact recomputes the
session's derived score and rule-based duplicate/multiplier feedback.

Review requires a fresh explicit acknowledgment before submission export. Generated
artifacts are new local directories beside the database, never overwriting an
existing export and never uploading files. The manifest records the exact rules,
report and selected contact revisions used for the result. A correction open during
review is identified as unsaved: export uses committed contacts.

ADIF 3.1.4 output includes standard identity/time/frequency/band/mode/serial fields.
An ASCII JSON application field retains the complete snapshot (including Unicode
notes and original exchange text) without breaking ADIF length framing. Generic
`Data` does not invent a specific ADIF protocol. ADIF import, conval loading, N1MM
UDC and network compatibility are separate later features. Native handlers were
chosen for these first two contests; county expansion, serial lifecycle, review and
submission mappings stay outside any future declarative rules adapter.

The deferred [embedded Lua package design](contest-packages.md) records the next
engine direction; the current native handlers remain in place through initial CAT
integration.

## Storage and validation

Schema 3 includes local active-session selection, stable person IDs, immutable
serial allocations/uses/abandonments and authored report revisions/heads. Contact
creation is a revision, with serial uses referencing its permanent revision ID.
Older prototype schemas/backups are rejected rather than migrated; current-schema
managed restore changes replica/incarnation while preserving authorship.
The local serial/report control records are not advertised as a peer protocol;
replication still exchanges contact source revisions under the existing proposal.

Tests cover both rules engines, power/mode/time boundaries, multiplier caps,
county lines, explicit off-times, leading zeros, incomplete exchanges, ADIF framing,
current-format backup/restore and older-schema rejection, serial commit rollback and idempotency, session
switching, and full headless setup → log → correct → review → export workflows.
Cabrillo fixtures are checked against the published field layout; no organizer
upload or external log-checker acceptance is claimed. Real desktop visual/scaling
and second-monitor verification remain manual because Xvfb socket binding is blocked
in the sandbox.

## Primary sources

- [ARRL Field Day 2026 rules, April revision](https://www.arrl.org/files/file/Field-Day/2026/2026-Field-Day-Rules.pdf)
- [ARRL Field Day entry app](https://field-day.arrl.org/fdentry.php)
- [CQP 2026 rules, July 19 revision](https://www.cqp.org/Rules.html)
- [CQP multipliers](https://www.cqp.org/cqp_multipliers.html)
- [CQP FAQ: county-line credit, serials and incomplete logs](https://www.cqp.org/FAQ.html)
- [CQP Cabrillo layout](https://www.cqp.org/logsubmit-main.html)
- [WWROF Cabrillo header](https://wwrof.org/cabrillo/cabrillo-v3-header/)
- [WWROF Cabrillo QSO data](https://wwrof.org/cabrillo/cabrillo-qso-data/)
- [ADIF 3.1.4](https://www.adif.org/314/ADIF_314.htm)
- [ARRL US band chart, January 2026](https://www.arrl.org/files/file/Regulatory/Band%20Chart/Hambands4_BW_11x8_5.pdf)
