# Contract hardening notes: issues #592, #595, #601, #602

## #592 — event payload tests

Indexers depend on exact topics and field order. Add a test per state-changing
entry point in `vision_records` and `staking` that compares the decoded topics
and data from `env.events().all()` with the table in `docs/indexer.md`. A
renamed topic or reordered field must fail a named test.

## #595 — access review report

Maintain a bounded index of role holders in `access_control`. Expose a
paginated `list_role_holders(offset, limit)` view returning `role`, `source`
and `expiry` for each holder. Keep the index in sync in `assign_role` and
`revoke_role`, and document the view in `docs/compliance/hipaa-mapping.md`.

## #601 — multisig administration

`key_manager` currently allows a single admin full control. Route
`create_master_key` and policy changes through `common::multisig`: propose,
collect threshold approvals, then execute. Preserve single-admin mode until a
multisig configuration exists, matching the migration path used by `staking`
and `vision_records`.

## #602 — configurable rate limits

Apply `common::rate_limit` to `derive_key` and `use_key`. Read the limit from
the key policy so operators can tune per key; default to a conservative cap.
A rejected call must emit an audit entry without revealing key material.
