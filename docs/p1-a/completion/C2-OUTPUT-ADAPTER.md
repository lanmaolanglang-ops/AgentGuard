# Candidate C2 output adapter

`tools/verify_c2_candidate.py` executes the frozen `probes/i05-c2/run.py`
module's original `main`, negative fixture path and `exercise`. The frozen
probe file is unchanged. The adapter explicitly copies only its `build`
function, with the two narrow differences described below.

The repository's SQLite configuration disables extension loading. On a
Windows installation with Chinese MSVC resources, the build-script output
can include a GBK-encoded D9025 diagnostic alongside ASCII Cargo directives.
The frozen probe interprets that entire output file as strict UTF-8 before
searching for `cargo:rustc-link-lib=static=sqlite3`; this can raise a decoding
error even though the required directive is present. The candidate adapter
searches for that same complete ASCII byte sequence in the raw bytes. The
requirement for exactly one output file remains unchanged. No replacement
decoding, warning filtering, build-flag removal or looser success assertion is
used. Cargo command stdout/stderr still use the original command helper.

Immediately after discovering the Cargo output file(s), the adapter copies
their exact bytes into the requested evidence directory. It writes
`adapter-provenance.json` and adds its same contents at
`build.candidate_adapter` in the original probe's stdout JSON. This records
the frozen wrapper SHA-256, adapter SHA-256, original temporary output path,
retained output path, byte count and SHA-256. The diagnostic bytes remain
available after the original build temporary directory is removed. Evidence
is retained even if the subsequent static-link assertion fails. Earlier
build failures retain the original failure behavior and do not produce this
post-build evidence.

Before any build, a static AST comparison verifies that the copied function
matches the original after accounting for only the exact byte-read assertion,
the output-retention call and the added provenance field. It checks the whole
function, including version, registry, lockfile, source and script hashes,
commands, timeouts, binary fingerprint and all original metadata. This
comparison does not compile or execute rewritten source. The actual module
import and explicit function assignment are the only dispatch adaptation.

Run the focused tests without Cargo:

```powershell
python -B tools/test_verify_c2_candidate.py
```

Run C2 with a new output directory (an existing directory is rejected):

```powershell
python -B tools/verify_c2_candidate.py --output .work/completion/c2-build-evidence
```

Successful adapter execution is equivalent C2 evidence for the tested
candidate, with the adaptation explicitly identified. It does not assert
that running the unmodified historical wrapper directly succeeds in a
mixed-encoding toolchain environment. A full acceptance decision must bind
the resulting JSON, retained raw output and script hashes to the same
candidate HEAD as the remaining gates.
