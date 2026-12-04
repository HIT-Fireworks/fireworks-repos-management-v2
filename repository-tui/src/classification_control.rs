use super::*;
use crate::classification;

pub(super) fn validate_publication(preview: &RepositorySyncPreview) -> Result<()> {
    if preview.classification_files.len() != classification::CONFIGS.len() + 1 {
        bail!("缺少完整 Registry 分类报告与规则配置；请先完成后台分类交接")
    }
    classification::validate(&preview.manifest, &preview.classification_files, &preview.classification_ruleset_digest)
}

pub(super) fn validate_classified_operation(plan: &Value) -> Result<()> {
    let manifest = plan.pointer("/after/manifest").context("资料操作缺少目标清单")?;
    if plan.pointer("/after/classification_required").and_then(Value::as_bool) == Some(true)
        || manifest.get("classification").is_some() {
        let files = serde_json::from_value(plan.pointer("/after/classification_files")
            .cloned().context("资料归属已改变分类输入；执行前须导出候选并接收 Registry 分类产物")?)?;
        let digest = plan.pointer("/after/classification_ruleset_digest").and_then(Value::as_str)
            .context("资料操作缺少已审阅分类规则摘要")?;
        classification::validate(manifest, &files, digest)?;
    }
    Ok(())
}

impl Manager {
    pub(super) fn classification_for_candidate(&self, manifest: &mut Value) -> Result<(BTreeMap<String, Value>, String)> {
        if let Some(input) = self.manifest.pointer("/classification/input_digest").and_then(Value::as_str) {
            if input == classification::input_digest(manifest)? {
                let ruleset = classification::ruleset_digest(&self.manifest)?;
                classification::attach(manifest, &self.manifest, &self.classification_files, ruleset)?;
                return Ok((self.classification_files.clone(), ruleset.to_owned()));
            }
        }
        // A preview with changed facts is deliberately unclassified, never a
        // mixture of fresh records and yesterday's attributes.
        classification::strip_generated(manifest);
        Ok((BTreeMap::new(), String::new()))
    }

    /// Consume the controlled Registry job's output, without running Python or
    /// replacing the manager's reviewed facts, repository inventory or routes.
    pub fn attach_classified_candidate(&self, preview: &mut RepositorySyncPreview, registry_root: &Path, expected_ruleset_digest: &str) -> Result<()> {
        self.require_current_workspace()?;
        validate_repository_preview(preview)?;
        if preview.baseline != self.workspace_identity() { bail!("分类预览不属于当前管理数据基线") }
        let candidate = crate::json_store::read(&registry_root.join("repository-manifest.json"))?;
        let files = classification::read_support_files(registry_root)?;
        classification::verify_ruleset_files(registry_root, &candidate, expected_ruleset_digest)?;
        classification::attach(&mut preview.manifest, &candidate, &files, expected_ruleset_digest)?;
        preview.classification_files = files;
        preview.classification_ruleset_digest = expected_ruleset_digest.to_owned();
        finalize_repository_preview(preview, &self.workspace_identity())
    }

    /// Produce an isolated input tree for the Registry backend, plus the frozen
    /// manager preview needed to reattach the result. No canonical files change.
    pub fn export_classification_input(&self, preview: &RepositorySyncPreview, destination: &Path) -> Result<String> {
        self.require_current_workspace()?;
        validate_repository_preview(preview)?;
        self.write_classification_input(preview, destination)
    }

    fn write_classification_input(&self, preview: &RepositorySyncPreview, destination: &Path) -> Result<String> {
        if preview.baseline != self.workspace_identity() { bail!("候选预览基线已变化") }
        if destination.exists() { bail!("候选输出目录必须不存在：{}", destination.display()) }
        let digest = classification::input_digest(&preview.manifest)?;
        let files = registry_dynamic_tree_refs(preview)?;
        for (relative, value) in files {
            crate::json_store::write(&destination.join("input").join(relative), value.as_ref())?;
        }
        crate::json_store::write(&destination.join("manager-preview.json"), &serde_json::to_value(preview)?)?;
        crate::json_store::write(&destination.join("classification-request.json"), &json!({
            "schema_version":1, "input_digest":digest,
            "ruleset_digest":self.manifest.pointer("/classification/ruleset_digest"),
            "baseline":preview.baseline,
            "required_mode":"candidate", "required_gate":"pass"
        }))?;
        Ok(digest)
    }

    pub fn load_classification_preview(&self, path: &Path) -> Result<RepositorySyncPreview> {
        let preview: RepositorySyncPreview = serde_json::from_value(crate::json_store::read(path)?)?;
        validate_repository_preview(&preview)?;
        if preview.baseline != self.workspace_identity() { bail!("保存的候选基线已变化，请重新审阅") }
        Ok(preview)
    }

    /// Write synchronized distribution files for the release owner to review.
    /// These are not installed or published by this method.
    pub fn export_classified_manager_files(&self, preview: &RepositorySyncPreview, destination: &Path) -> Result<()> {
        self.require_current_workspace()?;
        validate_repository_preview(preview)?;
        validate_publication(preview)?;
        if preview.baseline != self.workspace_identity() { bail!("候选预览基线已变化") }
        if destination.exists() { bail!("同步输出目录必须不存在：{}", destination.display()) }
        for (relative, value) in [(DEFAULT_MANIFEST, &preview.manifest), (DEFAULT_TOPOLOGY, &preview.topology), (DEFAULT_ROUTES, &preview.routes)] {
            crate::json_store::write(&destination.join(relative), value)?;
        }
        for (relative, value) in &preview.classification_files {
            crate::json_store::write(&destination.join(relative), value)?;
        }
        crate::json_store::write(&destination.join("manager-preview.json"), &serde_json::to_value(preview)?)
    }

    /// TUI ingress: export once, then consume only the matching reviewed backend
    /// output in <handoff>/classified. An unknown ruleset requires explicit
    /// maintenance import rather than trusting an artifact's self-declaration.
    pub fn prepare_classification_handoff(&self, preview: &mut RepositorySyncPreview) -> Result<()> {
        self.require_current_workspace()?;
        validate_repository_preview(preview)?;
        if preview.manifest.get("classification").is_some() { return validate_publication(preview); }
        let digest = classification::input_digest(&preview.manifest)?;
        let handoff = self.operations_path.join("classification").join(&digest);
        if !handoff.exists() { self.export_classification_input(preview, &handoff)?; }
        let request = crate::json_store::read(&handoff.join("classification-request.json"))?;
        if request.get("input_digest").and_then(Value::as_str) != Some(&digest)
            || request.get("baseline") != Some(&preview.baseline) {
            bail!("后台分类交接基线已变化，请重新导出候选")
        }
        let artifact = handoff.join("classified");
        if artifact.join("repository-manifest.json").is_file() {
            let expected = self.manifest.pointer("/classification/ruleset_digest").and_then(Value::as_str)
                .context("首次分类须由维护人员显式核准规则摘要后导入，不能信任产物自报版本")?;
            if request.get("ruleset_digest").and_then(Value::as_str) != Some(expected) {
                bail!("后台分类请求的规则摘要已变化")
            }
            return self.attach_classified_candidate(preview, &artifact, expected);
        }
        bail!("尚未发布：已审阅候选已交接至 {}。请维护人员在 Registry 后台生成 candidate/pass 产物，放入 classified 后重试；终端用户无需安装 Python。", handoff.display())
    }

    /// Material operations keep their existing approval/frozen-tree workflow;
    /// changing hashed course bindings additionally requires Registry output.
    pub fn operation_classification_preview(&self, operation: &PlannedOperation) -> Result<RepositorySyncPreview> {
        self.require_current_workspace()?;
        validate_plan_identity(&operation.plan)?;
        if operation.plan.pointer("/core/workspace_identity") != Some(&self.workspace_identity()) {
            bail!("资料操作不属于当前数据基线")
        }
        let mut preview = RepositorySyncPreview {
            manifest: operation.plan.pointer("/after/manifest").cloned().context("资料操作缺少清单")?,
            topology: operation.plan["after"]["topology"].clone(),
            routes: operation.plan["after"]["routes"].clone(),
            ..Default::default()
        };
        // Unresolved repository heads are material-operation evidence, not
        // curriculum facts; export still uses the operation's frozen routes.
        finalize_repository_preview(&mut preview, &self.workspace_identity())?;
        Ok(preview)
    }

    pub fn export_operation_classification_input(&self, operation: &PlannedOperation, destination: &Path) -> Result<String> {
        let preview = self.operation_classification_preview(operation)?;
        validate_state(&preview.topology, &preview.routes, true)?;
        self.write_classification_input(&preview, destination)
    }

    pub fn attach_classified_operation(&self, operation: &mut PlannedOperation, registry_root: &Path, expected_ruleset_digest: &str) -> Result<()> {
        let mut preview = self.operation_classification_preview(operation)?;
        let candidate = crate::json_store::read(&registry_root.join("repository-manifest.json"))?;
        let files = classification::read_support_files(registry_root)?;
        classification::verify_ruleset_files(registry_root, &candidate, expected_ruleset_digest)?;
        classification::attach(&mut preview.manifest, &candidate, &files, expected_ruleset_digest)?;
        let mut plan = operation.plan.clone();
        plan["after"]["manifest_sha256"] = json!(canonical_sha256(&preview.manifest));
        plan["after"]["manifest"] = preview.manifest;
        plan["after"]["classification_required"] = json!(true);
        plan["after"]["classification_files"] = json!(files);
        plan["after"]["classification_ruleset_digest"] = json!(expected_ruleset_digest);
        plan["core"]["plan_identity_sha256"] = json!(plan_identity_sha256(&plan));
        *operation = plan_result(PathBuf::new(), plan);
        Ok(())
    }

    pub(super) fn persist_classified_state(&self, manifest: &Value, topology: &Value, routes: &Value, files: &BTreeMap<String, Value>) -> Result<()> {
        if manifest.get("classification").is_none() {
            if !files.is_empty() { bail!("未分类状态不能携带旧分类报告") }
            return atomic_json_many(&[(&self.manifest_path, manifest), (&self.topology_path, topology), (&self.routes_path, routes)]);
        }
        classification::validate(manifest, files, classification::ruleset_digest(manifest)?)?;
        let paths = std::iter::once(classification::REPORT).chain(classification::CONFIGS)
            .map(|path| self.workspace.join(path)).collect::<Vec<_>>();
        let mut replacements = vec![(&self.manifest_path, manifest), (&self.topology_path, topology), (&self.routes_path, routes)];
        for (path, relative) in paths.iter().zip(std::iter::once(classification::REPORT).chain(classification::CONFIGS)) {
            replacements.push((path, files.get(relative).context("分类配套文件缺失")?));
        }
        atomic_json_many_inner(&replacements, &paths)
    }
}

#[cfg(test)]
pub(super) fn approve_fixture(preview: &mut RepositorySyncPreview) {
    // Synthetic reviewed Registry response for control-flow fixtures; no rules
    // run here, and no test data enters canonical trees.
    let (source_hashes, ruleset) = classification::tests::fixture_ruleset("fixture");
    for plan in preview.manifest["curriculum_plans"].as_array_mut().unwrap() {
        plan["plan_traits"] = json!({"program_kind":{"value":"unknown","status":"unknown","rule_id":"fixture","scope":{},"evidence_refs":[]}});
    }
    for descriptor in preview.manifest["course_descriptors"].as_array_mut().unwrap() {
        descriptor["course_attributes"] = json!({"display_badges":[]});
    }
    let input = classification::input_digest(&preview.manifest).unwrap();
    let gate = json!({"status":"pass","reasons":[],"approval_refs":[]});
    preview.manifest["classification"] = json!({"schema_version":1,"mode":"candidate","input_digest":input,
        "ruleset_digest":ruleset,"ruleset_files":source_hashes,"generator_version":"fixture","taxonomy_version":"1","drift_report":classification::REPORT,"gate":gate});
    preview.classification_files = classification::CONFIGS.into_iter().map(|p| (p.to_owned(), json!({"synthetic":true}))).collect();
    preview.classification_files.insert(classification::REPORT.into(), json!({"schema_version":1,
        "input":{"candidate_input_sha256":input},"ruleset":{"after_digest":ruleset,"generator_version":"fixture","taxonomy_version":"1"},"gate":gate}));
    preview.classification_ruleset_digest = ruleset;
    preview.identity_sha256 = repository_preview_identity(preview).unwrap();
}

#[cfg(test)]
#[path = "classification_control_tests.rs"]
mod tests;
