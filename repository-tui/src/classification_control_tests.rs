use super::*;

fn raw_preview(manager: &Manager) -> RepositorySyncPreview {
    let snapshot = crate::curriculum::baseline_snapshot(&manager.manifest).unwrap();
    let mut preview = manager.rebuild_from_snapshot(&snapshot, &BTreeMap::new()).unwrap();
    finalize_repository_preview(&mut preview, &manager.workspace_identity()).unwrap();
    preview
}

fn write_artifact(root: &Path, preview: &RepositorySyncPreview) {
    crate::json_store::write(&root.join("repository-manifest.json"), &preview.manifest).unwrap();
    for (path, value) in &preview.classification_files {
        crate::json_store::write(&root.join(path), value).unwrap();
    }
    classification::tests::write_fixture_sources(root);
}

#[test]
fn classification_unreviewed_preview_blocks_publish_and_local_write_before_remote_access() {
    let (temp, mut manager) = curriculum_rebuild_tests::fixture();
    manager.registry_remote = Some(temp.path().join("must-not-be-created.git").to_string_lossy().into_owned());
    let preview = raw_preview(&manager);
    let before = manager.disk_workspace_identity().unwrap();
    assert!(manager.plan_remote_sync(&preview).unwrap_err().to_string().contains("分类"));
    assert!(manager.apply_repository_sync_preview(&preview).unwrap_err().to_string().contains("分类"));
    assert_eq!(manager.disk_workspace_identity().unwrap(), before);
    assert!(!manager.operations_path.exists());
}

#[test]
fn classification_artifact_roundtrip_preserves_report_configs_and_future_publish_metadata() {
    let (temp, mut manager) = curriculum_rebuild_tests::fixture();
    let mut preview = raw_preview(&manager);
    let original_routes = preview.routes.clone();
    let expected_facts = classification::input_digest(&preview.manifest).unwrap();
    let handoff = temp.path().join("handoff");
    assert_eq!(manager.export_classification_input(&preview, &handoff).unwrap(), expected_facts);
    let mut classified = preview.clone();
    approve_fixture(&mut classified);
    let artifact = handoff.join("classified");
    write_artifact(&artifact, &classified);
    manager.attach_classified_candidate(&mut preview, &artifact, &classified.classification_ruleset_digest).unwrap();
    assert_eq!(preview.routes, original_routes);
    assert_eq!(classification::input_digest(&preview.manifest).unwrap(), expected_facts);
    let output = temp.path().join("distribution");
    manager.export_classified_manager_files(&preview, &output).unwrap();
    let mut installed = Manager::new(&output);
    installed.reload().unwrap();
    let next = installed.current_repository_sync_preview().unwrap();
    validate_publication(&next).unwrap();
    let tree = registry_dynamic_tree(&next).unwrap();
    assert_eq!(tree[classification::REPORT], classified.classification_files[classification::REPORT]);
    for path in classification::CONFIGS { assert_eq!(tree[path], classified.classification_files[path]); }
    for field in ["curriculum_plans", "course_descriptors"] {
        for entity in next.manifest[field].as_array().unwrap() {
            assert_eq!(&tree[entity["metadata_path"].as_str().unwrap()], entity);
        }
    }
    manager.apply_repository_sync_preview(&preview).unwrap();
    manager.apply_repository_sync_preview(&preview).unwrap();
    assert_eq!(manager.classification_files, classified.classification_files);
    let mut restarted = Manager::new(manager.workspace());
    restarted.reload().unwrap();
    validate_publication(&restarted.current_repository_sync_preview().unwrap()).unwrap();
}

#[test]
fn classification_changed_facts_clear_old_traits_and_require_new_backend_output() {
    let (temp, mut manager) = curriculum_rebuild_tests::fixture();
    let mut preview = raw_preview(&manager);
    approve_fixture(&mut preview);
    manager.apply_repository_sync_preview(&preview).unwrap();
    let unchanged = raw_preview(&manager);
    validate_publication(&unchanged).unwrap();
    let mut snapshot = crate::curriculum::baseline_snapshot(&manager.manifest).unwrap();
    snapshot.plans[0].courses[0]["credit"] = json!(6);
    let mut changed = manager.rebuild_from_snapshot(&snapshot, &BTreeMap::new()).unwrap();
    finalize_repository_preview(&mut changed, &manager.workspace_identity()).unwrap();
    assert!(changed.manifest.get("classification").is_none());
    assert!(changed.manifest["curriculum_plans"][0].get("plan_traits").is_none());
    assert!(changed.manifest["course_descriptors"][0].get("course_attributes").is_none());
    let artifact = temp.path().join("stale-artifact");
    write_artifact(&artifact, &preview);
    assert!(manager.attach_classified_candidate(&mut changed, &artifact, &preview.classification_ruleset_digest).unwrap_err().to_string().contains("当前已审阅候选"));
    assert!(manager.apply_repository_sync_preview(&changed).is_err());
    assert_eq!(manager.manifest["curriculum_records"][0]["credit"], 3);
}

#[test]
fn classification_tui_handoff_consumes_only_pinned_current_candidate() {
    let (_temp, mut manager) = curriculum_rebuild_tests::fixture();
    let mut baseline = raw_preview(&manager);
    approve_fixture(&mut baseline);
    manager.apply_repository_sync_preview(&baseline).unwrap();
    let mut snapshot = crate::curriculum::baseline_snapshot(&manager.manifest).unwrap();
    snapshot.plans[0].courses[0]["course_name"] = json!("新的正式课程名称");
    let mut preview = manager.rebuild_from_snapshot(&snapshot, &BTreeMap::new()).unwrap();
    finalize_repository_preview(&mut preview, &manager.workspace_identity()).unwrap();
    assert!(manager.prepare_classification_handoff(&mut preview).unwrap_err().to_string().contains("后台"));
    let digest = classification::input_digest(&preview.manifest).unwrap();
    let handoff = manager.operations_path.join("classification").join(&digest);
    let exported = manager.load_classification_preview(&handoff.join("manager-preview.json")).unwrap();
    assert_eq!(classification::input_digest(&exported.manifest).unwrap(), digest);
    let mut approved = preview.clone();
    approve_fixture(&mut approved);
    write_artifact(&handoff.join("classified"), &approved);
    manager.prepare_classification_handoff(&mut preview).unwrap();
    validate_publication(&preview).unwrap();
    assert_eq!(preview.manifest["curriculum_records"][0]["course_name"], "新的正式课程名称");
}

#[test]
fn classification_regeneration_does_not_become_an_official_curriculum_change() {
    let (_temp, manager) = curriculum_rebuild_tests::fixture();
    let mut before = crate::curriculum::baseline_snapshot(&manager.manifest).unwrap();
    before.plans[0].info["plan_traits"] = json!({"generated":"old"});
    let mut after = before.clone();
    after.plans[0].info["plan_traits"] = json!({"generated":"new"});
    after.plans[0].courses[0]["course_attributes"] = json!({"generated":"new"});
    let diff = crate::curriculum::diff_snapshots(before, after).unwrap();
    assert!(diff.changes.is_empty());
}

#[test]
fn classification_support_drift_and_dropped_attributes_stop_republication() {
    let (_temp, mut manager) = curriculum_rebuild_tests::fixture();
    let mut preview = raw_preview(&manager);
    approve_fixture(&mut preview);
    manager.apply_repository_sync_preview(&preview).unwrap();
    let mut next = manager.current_repository_sync_preview().unwrap();
    next.manifest["course_descriptors"][0].as_object_mut().unwrap().remove("course_attributes");
    finalize_repository_preview(&mut next, &manager.workspace_identity()).unwrap();
    assert!(manager.plan_remote_sync(&next).unwrap_err().to_string().contains("course_attributes"));
    let path = manager.workspace.join(classification::CONFIGS[0]);
    crate::json_store::write(&path, &json!({"changed":true})).unwrap();
    assert!(manager.require_current_workspace().unwrap_err().to_string().contains("分类报告或规则配置"));
}

#[test]
fn classification_remote_rule_drift_is_not_overwritten() {
    let (temp, manager) = curriculum_rebuild_tests::fixture();
    let mut preview = raw_preview(&manager);
    approve_fixture(&mut preview);
    let remote = temp.path().join("remote-checkout");
    write_artifact(&remote, &preview);
    classification::check_registry_rules(&remote, &preview.manifest, &preview.classification_files).unwrap();
    let path = remote.join(classification::CONFIGS[1]);
    let changed = json!({"new_rules":"must survive"});
    crate::json_store::write(&path, &changed).unwrap();
    assert!(classification::check_registry_rules(&remote, &preview.manifest, &preview.classification_files).unwrap_err().to_string().contains("不覆盖"));
    assert_eq!(crate::json_store::read(&path).unwrap(), changed);
    fs::remove_file(&path).unwrap();
    assert!(classification::check_registry_rules(&remote, &preview.manifest, &preview.classification_files).unwrap_err().to_string().contains("尚未发布"));
}

#[test]
fn classification_material_route_changes_cannot_reuse_old_approval() {
    let (temp, mut manager) = curriculum_rebuild_tests::fixture();
    let mut preview = raw_preview(&manager);
    approve_fixture(&mut preview);
    manager.apply_repository_sync_preview(&preview).unwrap();
    let disk_before = manager.disk_workspace_identity().unwrap();
    let mut routes = preview.routes.clone();
    let mut topology = preview.topology.clone();
    routes["course_code_routes"][0]["physical_repository_id"] = json!("changed-physical-owner");
    topology["repositories"]["COURSE-A"]["physical_repository_id"] = json!("changed-physical-owner");
    let changed = manifest_for_routes(&preview.manifest, &topology, &routes).unwrap();
    assert!(changed.get("classification").is_none());
    assert!(changed["course_descriptors"][0].get("course_attributes").is_none());
    let mut plan = json!({"operation_id":"synthetic-classification-operation",
        "core":{"workspace_identity":manager.workspace_identity()},
        "after":{"manifest":changed,"topology":topology,"routes":routes,"classification_required":true}});
    plan["core"]["plan_identity_sha256"] = json!(plan_identity_sha256(&plan));
    let mut operation = plan_result(PathBuf::new(), plan);
    assert!(manager.apply(&operation).unwrap_err().to_string().contains("Registry 分类产物"));
    let handoff = temp.path().join("material-handoff");
    let expected = manager.export_operation_classification_input(&operation, &handoff).unwrap();
    let mut approved = manager.operation_classification_preview(&operation).unwrap();
    approve_fixture(&mut approved);
    let artifact = handoff.join("classified");
    write_artifact(&artifact, &approved);
    manager.attach_classified_operation(&mut operation, &artifact, &approved.classification_ruleset_digest).unwrap();
    validate_classified_operation(&operation.plan).unwrap();
    validate_plan_identity(&operation.plan).unwrap();
    assert_eq!(operation.plan["after"]["manifest"]["classification"]["input_digest"], expected);
    assert_eq!(manager.disk_workspace_identity().unwrap(), disk_before);
    assert_eq!(manager.routes, preview.routes);
}

#[test]
fn classification_import_rejects_script_and_whitespace_only_rule_drift() {
    let (temp, manager) = curriculum_rebuild_tests::fixture();
    let original = raw_preview(&manager);
    let mut approved = original.clone();
    approve_fixture(&mut approved);
    for (index, path) in [classification::SCRIPTS[2], classification::CONFIGS[0]].into_iter().enumerate() {
        let artifact = temp.path().join(format!("drifted-artifact-{index}"));
        write_artifact(&artifact, &approved);
        let target = artifact.join(path);
        let mut bytes = fs::read(&target).unwrap();
        bytes.extend_from_slice(if index == 0 { b"# changed generator\n" } else { b"\n" });
        fs::write(&target, bytes).unwrap();
        let mut candidate = original.clone();
        let error = manager.attach_classified_candidate(&mut candidate, &artifact, &approved.classification_ruleset_digest).unwrap_err();
        assert!(error.to_string().contains(path), "{error:#}");
        assert_eq!(serde_json::to_value(&candidate).unwrap(), serde_json::to_value(&original).unwrap());
        let error = classification::check_registry_rules(&artifact, &approved.manifest, &approved.classification_files).unwrap_err();
        assert!(error.to_string().contains(path), "{error:#}");
    }
}
