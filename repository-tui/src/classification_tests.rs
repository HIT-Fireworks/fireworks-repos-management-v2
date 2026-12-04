use super::*;
use serde_json::json;

pub(crate) const CONFIG_BYTES: &[u8] = b"{\n  \"synthetic\": true\n}\n";
pub(crate) const SCRIPT_BYTES: &[u8] = b"# synthetic classification source fixture\n";

pub(crate) fn fixture_ruleset(generator: &str) -> (BTreeMap<&'static str, String>, String) {
    let hashes = CONFIGS.into_iter().chain(SCRIPTS).map(|path| {
        let bytes = if CONFIGS.contains(&path) { CONFIG_BYTES } else { SCRIPT_BYTES };
        (path, format!("{:x}", Sha256::digest(bytes)))
    }).collect::<BTreeMap<_, _>>();
    let digest = ruleset_identity(&hashes, generator).unwrap();
    (hashes, digest)
}

pub(crate) fn write_fixture_sources(root: &Path) {
    for path in CONFIGS.into_iter().chain(SCRIPTS) {
        let bytes = if CONFIGS.contains(&path) { CONFIG_BYTES } else { SCRIPT_BYTES };
        let target = root.join(path);
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::write(target, bytes).unwrap();
    }
}

fn fixture() -> (Value, BTreeMap<String, Value>, String) {
    let mut manifest = json!({
        "curriculum_plans":[{"plan_id":"synthetic/方案~1","major_name":"测试专业",
            "plan_traits":{"program_kind":{"value":"unknown","status":"unknown","rule_id":"synthetic","scope":{},"evidence_refs":[]}}}],
        "curriculum_records":[{"record_id":"synthetic-r","source_plan":"synthetic/方案~1","credit":0.0}],
        "course_descriptors":[{"course_code":"SYNTHETIC","course_attributes":{"display_badges":[]}}]
    });
    let (source_hashes, ruleset) = fixture_ruleset("synthetic");
    let digest = input_digest(&manifest).unwrap();
    let gate = json!({"status":"pass","reasons":[],"approval_refs":[]});
    manifest["classification"] = json!({"schema_version":1,"mode":"candidate","input_digest":digest,
        "ruleset_digest":ruleset,"ruleset_files":source_hashes,"generator_version":"synthetic","taxonomy_version":"1","drift_report":REPORT,"gate":gate});
    let mut files: BTreeMap<_, _> = CONFIGS.into_iter().map(|p| (p.to_owned(), json!({"synthetic":true}))).collect();
    files.insert(REPORT.into(), json!({"schema_version":1,"input":{"candidate_input_sha256":digest},
        "ruleset":{"after_digest":ruleset,"generator_version":"synthetic","taxonomy_version":"1"},"gate":gate}));
    (manifest, files, ruleset)
}

#[test]
fn classification_digest_matches_python_float_and_unicode_vector() {
    let value: Value = serde_json::from_str(r#"{"plan_id":"synthetic/方案~1","floats":[0.0,-0.0,1.0,0.00001,0.0001,1e15,1e16,1.2345678901234567,5e-324,1.7976931348623157e308],"nested":{"plan_traits":{"retain":true}},"text":"中文\t\n\\\""}"#).unwrap();
    // hashlib.sha256(json.dumps(value, sort_keys=True, ensure_ascii=False,
    // separators=(',', ':'), allow_nan=False).encode()).hexdigest()
    assert_eq!(entity_digest(&value).unwrap(), "6fadcc4b9ef3038416ff5ef37dc75ac70865993cdd9b6445814f293c83f9071a");
    let mut integer = value.clone();
    integer["floats"][0] = json!(0);
    assert_ne!(entity_digest(&integer).unwrap(), entity_digest(&value).unwrap());
}

#[test]
fn classification_digest_matches_fixed_registry_record() {
    // Public Registry record REC-480DCD84122BC862, provided as a cross-language
    // encoding vector, not as evidence for any semantic classification.
    let value = json!({
        "academic_year":"1","assessment_method":"考查","attachment_repo_id":"COURSES-RA-63F4418CCB8D",
        "campus":"hit","course_category":"思政","course_code":"22AD11001","course_name":"思想政治理论实践课",
        "course_nature":"必修","credit":2,"department_code":"01","descriptor_id":"course-code:22AD11001",
        "identity_status":"coded","major_code":"01041","major_full_name":"自动化【本】","major_name":"自动化",
        "metadata_path":"curriculum/records/REC-480DCD84122BC862.json","metadata_repo_id":"fireworks-course-registry-v2",
        "offering_college":"学生工作部（处）/团委","physical_repository_id":"physical-course-atomic-b21c1602a18d192b",
        "plan_version":"2022版","program_type":"本","recommended_year_semester":"第一学年秋季",
        "record_id":"REC-480DCD84122BC862","repo_id":"COURSES-RA-63F4418CCB8D","repo_type":"course",
        "school_name":"航天学院","semester":"秋季","source_kind":"curriculum","source_ordinal":0,
        "source_plan":"hit:2022%E7%89%88:01:01041",
        "source_plan_file":"hit%3A2022%25E7%2589%2588%3A01%3A01041_自动化.json",
        "source_section":"curriculum-main","status":"mapped","total_hours":32
    });
    assert_eq!(entity_digest(&value).unwrap(), "633bc56f59854d39fc1be2276d7d5a9ab3034b7450cae6fb5cb915ab63e71ec6");
}

#[test]
fn classification_digest_ignores_generated_fields_but_not_nested_facts_or_binding() {
    let (mut manifest, _, _) = fixture();
    manifest["curriculum_records"].as_array_mut().unwrap().push(json!({"record_id":"synthetic-second","source_plan":"synthetic/方案~1"}));
    let digest = input_digest(&manifest).unwrap();
    manifest["curriculum_records"].as_array_mut().unwrap().reverse();
    manifest["curriculum_plans"][0]["plan_traits"] = json!({"replacement":"generated"});
    manifest["course_descriptors"][0]["course_attributes"] = json!({"replacement":"generated"});
    assert_eq!(input_digest(&manifest).unwrap(), digest);
    manifest["curriculum_records"][0]["nested"] = json!({"plan_traits":"source fact"});
    assert_ne!(input_digest(&manifest).unwrap(), digest);
    manifest["curriculum_records"][0].as_object_mut().unwrap().remove("nested");
    manifest["course_descriptors"][0]["repo_id"] = json!("another-binding");
    assert_ne!(input_digest(&manifest).unwrap(), digest);
}

#[test]
fn classification_rejects_duplicate_identity_and_ambiguous_framing() {
    let (mut manifest, _, _) = fixture();
    let record = manifest["curriculum_records"][0].clone();
    manifest["curriculum_records"].as_array_mut().unwrap().push(record);
    assert!(input_digest(&manifest).unwrap_err().to_string().contains("重复"));
    manifest["curriculum_records"].as_array_mut().unwrap().pop();
    manifest["curriculum_plans"][0]["plan_id"] = json!("tab\tidentity");
    assert!(input_digest(&manifest).is_err());
}

#[test]
fn classification_rejects_changed_facts_dropped_fields_and_wrong_rules() {
    let (manifest, files, ruleset) = fixture();
    validate(&manifest, &files, &ruleset).unwrap();
    let mut changed = manifest.clone();
    changed["curriculum_records"][0]["credit"] = json!(1.0);
    assert!(validate(&changed, &files, &ruleset).unwrap_err().to_string().contains("输入摘要"));
    for (field, generated) in [("curriculum_plans", "plan_traits"), ("course_descriptors", "course_attributes")] {
        let mut changed = manifest.clone();
        changed[field][0].as_object_mut().unwrap().remove(generated);
        assert!(validate(&changed, &files, &ruleset).is_err());
    }
    assert!(validate(&manifest, &files, &"b".repeat(64)).unwrap_err().to_string().contains("规则摘要"));
}

#[test]
fn classification_rejects_shadow_review_blocked_and_mismatched_report() {
    let (manifest, files, ruleset) = fixture();
    let mut shadow = manifest.clone();
    shadow["classification"]["mode"] = json!("shadow");
    assert!(validate(&shadow, &files, &ruleset).unwrap_err().to_string().contains("shadow"));
    for status in ["review_required", "blocked", "unknown"] {
        let mut changed = manifest.clone();
        changed["classification"]["gate"]["status"] = json!(status);
        assert!(validate(&changed, &files, &ruleset).unwrap_err().to_string().contains("门禁"));
    }
    for pointer in ["/input/candidate_input_sha256", "/ruleset/after_digest", "/ruleset/generator_version", "/gate/status"] {
        let mut changed = files.clone();
        *changed.get_mut(REPORT).unwrap().pointer_mut(pointer).unwrap() = json!("stale");
        assert!(validate(&manifest, &changed, &ruleset).is_err());
    }
    let mut missing = files.clone();
    missing.remove(CONFIGS[0]);
    assert!(validate(&manifest, &missing, &ruleset).is_err());
}

#[test]
fn classification_attachment_is_fact_preserving_and_failure_leaves_input_intact() {
    let (candidate, files, ruleset) = fixture();
    let mut raw = candidate.clone();
    strip_generated(&mut raw);
    raw["private_inventory"] = json!({"must":"survive"});
    let digest = input_digest(&raw).unwrap();
    attach(&mut raw, &candidate, &files, &ruleset).unwrap();
    assert_eq!(raw["private_inventory"]["must"], "survive");
    assert_eq!(input_digest(&raw).unwrap(), digest);
    assert_eq!(raw["curriculum_plans"][0]["plan_traits"], candidate["curriculum_plans"][0]["plan_traits"]);
    let before = raw.clone();
    let mut other = candidate;
    other["curriculum_records"][0]["credit"] = json!(4);
    assert!(attach(&mut raw, &other, &files, &ruleset).is_err());
    assert_eq!(raw, before);
}

#[test]
fn classification_ruleset_pin_matches_python_and_rejects_forged_file_manifest() {
    let (manifest, files, ruleset) = fixture();
    assert_eq!(ruleset, "228e4ec901bc5cdc77a134ebe7b6b23803d01ff6b3865f3da9d5c920bf9dc08a");
    let mut changed = manifest.clone();
    changed["classification"]["ruleset_files"][SCRIPTS[0]] = json!("b".repeat(64));
    assert!(validate(&changed, &files, &ruleset).unwrap_err().to_string().contains("已核准规则摘要"));
    let mut missing = manifest.clone();
    missing["classification"]["ruleset_files"].as_object_mut().unwrap().remove(SCRIPTS[0]);
    assert!(validate(&missing, &files, &ruleset).unwrap_err().to_string().contains("集合不完整"));
    let mut version = manifest;
    version["classification"]["generator_version"] = json!("changed-generator");
    assert!(validate(&version, &files, &ruleset).unwrap_err().to_string().contains("已核准规则摘要"));
}

#[test]
fn classification_required_badge_accepts_null_hint_without_inventing_text() {
    let (mut manifest, files, ruleset) = fixture();
    manifest["course_descriptors"][0]["course_attributes"]["display_badges"] = json!([{
        "id":"required","label":"必修","hint":null,"order":10,"evidence_refs":[]
    }]);
    validate(&manifest, &files, &ruleset).unwrap();
    let mut raw = manifest.clone();
    strip_generated(&mut raw);
    attach(&mut raw, &manifest, &files, &ruleset).unwrap();
    assert!(raw["course_descriptors"][0]["course_attributes"]["display_badges"][0]["hint"].is_null());
    manifest["course_descriptors"][0]["course_attributes"]["display_badges"][0]["hint"] = json!(7);
    assert!(validate(&manifest, &files, &ruleset).unwrap_err().to_string().contains("hint"));
}
