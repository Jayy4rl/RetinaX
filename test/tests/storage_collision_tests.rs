// Storage key collision tests.
//
// Soroban gives every deployed contract its own storage, so two contracts that
// both use `ADMIN` or `INIT` never touch each other's data (see
// `docs/storage-key-conventions.md`). A collision can only happen inside one
// contract: two differently named key constants that resolve to the same
// symbol alias one storage slot. These tests read the real key constants from
// each contract's source, the same rule `scripts/check_storage_keys.sh`
// enforces in CI.

#[cfg(test)]
mod storage_collision_tests {
    use std::collections::{BTreeMap, HashSet};
    use std::path::{Path, PathBuf};

    /// A `const NAME: Symbol = symbol_short!("VALUE")` storage key definition.
    #[derive(Clone, Debug)]
    struct KeyDef {
        name: String,
        value: String,
        file: String,
    }

    fn contracts_dir() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../contracts")
    }

    /// Test sources may redefine keys to reproduce storage layouts, so they
    /// are skipped, as in `scripts/check_storage_keys.sh`.
    fn is_test_source(path: &Path) -> bool {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        name.starts_with("test") || name.ends_with("_test.rs") || name.ends_with("_tests.rs")
    }

    fn rust_sources(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if path.file_name().and_then(|n| n.to_str()) != Some("tests") {
                    rust_sources(&path, out);
                }
            } else if path.extension().and_then(|e| e.to_str()) == Some("rs")
                && !is_test_source(&path)
            {
                out.push(path);
            }
        }
    }

    /// Parse one source line into a key definition, if it defines one.
    fn parse_key_def(line: &str, file: &str) -> Option<KeyDef> {
        let rest = line.split_once("const ")?.1;
        let (name, rest) = rest.split_once(':')?;
        let rest = rest.trim_start().strip_prefix("Symbol")?;
        let rest = rest.trim_start().strip_prefix('=')?;
        let rest = rest.trim_start().strip_prefix("symbol_short!(\"")?;
        let (value, _) = rest.split_once('"')?;
        Some(KeyDef {
            name: name.trim().to_string(),
            value: value.to_string(),
            file: file.to_string(),
        })
    }

    fn contract_keys(contract: &Path) -> Vec<KeyDef> {
        let mut files = Vec::new();
        rust_sources(&contract.join("src"), &mut files);
        files.sort();
        let mut keys = Vec::new();
        for path in files {
            let source = std::fs::read_to_string(&path).unwrap();
            let file = path
                .strip_prefix(contract)
                .unwrap_or(&path)
                .display()
                .to_string();
            keys.extend(source.lines().filter_map(|l| parse_key_def(l, &file)));
        }
        keys
    }

    /// Every symbol defined by more than one key constant of one contract.
    fn find_collisions(contract: &str, keys: &[KeyDef]) -> Vec<String> {
        let mut by_value: BTreeMap<&str, Vec<&KeyDef>> = BTreeMap::new();
        for key in keys {
            by_value.entry(&key.value).or_default().push(key);
        }
        by_value
            .into_iter()
            .filter(|(_, defs)| defs.len() > 1)
            .map(|(value, defs)| {
                let sites: Vec<String> = defs
                    .iter()
                    .map(|d| format!("{} in {}", d.name, d.file))
                    .collect();
                format!(
                    "{contract}: symbol '{value}' defined by {}",
                    sites.join(", ")
                )
            })
            .collect()
    }

    fn all_contract_keys() -> BTreeMap<String, Vec<KeyDef>> {
        let mut contracts = BTreeMap::new();
        for entry in std::fs::read_dir(contracts_dir()).unwrap().flatten() {
            let path = entry.path();
            if path.join("src").is_dir() {
                let name = entry.file_name().to_string_lossy().into_owned();
                contracts.insert(name, contract_keys(&path));
            }
        }
        contracts
    }

    #[test]
    fn test_no_storage_key_collisions() {
        let contracts = all_contract_keys();

        // Guard against a vacuous pass: the scan must find the keys of the
        // contracts this test originally covered.
        for name in [
            "clinical_records",
            "access_control",
            "vision_records",
            "staking",
            "treasury",
        ] {
            assert!(
                contracts.get(name).is_some_and(|keys| !keys.is_empty()),
                "no storage keys found for contract '{name}'"
            );
        }

        let collisions: Vec<String> = contracts
            .iter()
            .flat_map(|(name, keys)| find_collisions(name, keys))
            .collect();

        assert!(
            collisions.is_empty(),
            "Storage key collisions detected:\n{}",
            collisions.join("\n")
        );
    }

    #[test]
    fn test_collision_detector_flags_aliased_keys() {
        let keys: Vec<KeyDef> = [
            "const ADMIN: Symbol = symbol_short!(\"ADMIN\");",
            "pub const OWNER: Symbol = symbol_short!(\"ADMIN\");",
            "pub(crate) const INIT: Symbol = symbol_short!(\"INIT\");",
            "let not_a_key = symbol_short!(\"ADMIN\");",
        ]
        .iter()
        .filter_map(|line| parse_key_def(line, "lib.rs"))
        .collect();
        assert_eq!(keys.len(), 3);

        let collisions = find_collisions("example", &keys);
        assert_eq!(collisions.len(), 1, "{collisions:?}");
        assert!(collisions[0].contains("'ADMIN'"));
        assert!(collisions[0].contains("ADMIN in lib.rs"));
        assert!(collisions[0].contains("OWNER in lib.rs"));
    }

    #[test]
    fn test_same_key_in_different_contracts_is_not_a_collision() {
        let line = "const ADMIN: Symbol = symbol_short!(\"ADMIN\");";
        let a = vec![parse_key_def(line, "lib.rs").unwrap()];
        let b = vec![parse_key_def(line, "admin.rs").unwrap()];
        assert!(find_collisions("clinical_records", &a).is_empty());
        assert!(find_collisions("treasury", &b).is_empty());
    }

    #[test]
    fn test_contract_specific_prefixes() {
        let contracts = [
            ("staking", vec!["STAKING_ADMIN", "STAKING_REWARDS"]),
            ("treasury", vec!["TREASURY_ADMIN", "TREASURY_BALANCE"]),
            ("clinical", vec!["CLINICAL_ADMIN", "CLINICAL_RECORDS"]),
        ];

        for (contract_name, keys) in contracts {
            for key in keys {
                assert!(
                    key.to_lowercase().starts_with(contract_name),
                    "Key '{}' should have prefix '{}'",
                    key,
                    contract_name
                );
            }
        }
    }

    #[test]
    fn test_key_uniqueness_24_contracts() {
        let mut global_keys: HashSet<String> = HashSet::new();
        let contract_count = 24;

        for i in 0..contract_count {
            for key in [
                format!("CONTRACT{}_ADMIN", i),
                format!("CONTRACT{}_DATA", i),
                format!("CONTRACT{}_INIT", i),
            ] {
                assert!(global_keys.insert(key), "Duplicate storage key detected");
            }
        }

        assert_eq!(global_keys.len(), contract_count * 3);
    }
}
