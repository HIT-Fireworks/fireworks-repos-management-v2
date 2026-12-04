//! Registry classification consumer. No classification rules run in the manager.
use anyhow::{ensure, Context, Result};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;

pub const REPORT: &str = "classification-drift-report.json";
pub const CONFIGS: [&str; 3] = [
    "config/classification-taxonomy.v1.json",
    "config/plan-classification-rules.v1.json",
    "config/classification-overrides.v1.json",
];
pub const SCRIPTS: [&str; 5] = [
    "scripts/classify-curriculum.py",
    "scripts/classification_plan.py",
    "scripts/classification_course.py",
    "scripts/classification_drift.py",
    "scripts/classification_store.py",
];
const COLLECTIONS: [(&str, &str, &str); 3] = [
    ("plans", "curriculum_plans", "plan_id"),
    ("records", "curriculum_records", "record_id"),
    ("descriptors", "course_descriptors", "course_code"),
];

struct HashWriter(Sha256);
impl Write for HashWriter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.update(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
}

// Python's compact JSON spelling: integer/float identity is significant. Rust's
// shortest float representation uses the same digits, but different exponent
// thresholds and padding; normalize only the spelling, not the numeric value.
fn write_float(writer: &mut impl Write, number: f64) -> Result<()> {
    ensure!(number.is_finite(), "分类输入不接受非有限数值");
    let scientific = format!("{number:e}");
    let (mantissa, exponent) = scientific.split_once('e').context("浮点数格式无效")?;
    let exponent: i32 = exponent.parse()?;
    let negative = mantissa.starts_with('-');
    let digits = mantissa.trim_start_matches('-').replace('.', "");
    if negative { writer.write_all(b"-")?; }
    if !(-4..16).contains(&exponent) {
        writer.write_all(&digits.as_bytes()[..1])?;
        if digits.len() > 1 {
            writer.write_all(b".")?;
            writer.write_all(&digits.as_bytes()[1..])?;
        }
        write!(writer, "e{}{:02}", if exponent < 0 { '-' } else { '+' }, exponent.abs())?;
    } else {
        let point = exponent + 1;
        if point <= 0 {
            writer.write_all(b"0.")?;
            for _ in 0..-point { writer.write_all(b"0")?; }
            writer.write_all(digits.as_bytes())?;
        } else if point as usize >= digits.len() {
            writer.write_all(digits.as_bytes())?;
            for _ in digits.len()..point as usize { writer.write_all(b"0")?; }
            writer.write_all(b".0")?;
        } else {
            writer.write_all(&digits.as_bytes()[..point as usize])?;
            writer.write_all(b".")?;
            writer.write_all(&digits.as_bytes()[point as usize..])?;
        }
    }
    Ok(())
}

fn write_fact(writer: &mut impl Write, value: &Value, entity_root: bool) -> Result<()> {
    match value {
        Value::Object(object) => {
            writer.write_all(b"{")?;
            let mut first = true;
            // serde_json::Map is a BTreeMap (preserve_order is not enabled).
            for (key, value) in object {
                if entity_root && matches!(key.as_str(), "plan_traits" | "course_attributes") { continue; }
                if !first { writer.write_all(b",")?; }
                first = false;
                serde_json::to_writer(&mut *writer, key)?;
                writer.write_all(b":")?;
                write_fact(writer, value, false)?;
            }
            writer.write_all(b"}")?;
        }
        Value::Array(array) => {
            writer.write_all(b"[")?;
            for (index, value) in array.iter().enumerate() {
                if index != 0 { writer.write_all(b",")?; }
                write_fact(writer, value, false)?;
            }
            writer.write_all(b"]")?;
        }
        Value::Number(number) if number.is_f64() => write_float(writer, number.as_f64().unwrap())?,
        value => serde_json::to_writer(writer, value)?,
    }
    Ok(())
}

pub fn entity_digest(entity: &Value) -> Result<String> {
    ensure!(entity.is_object(), "分类输入实体必须是对象");
    let mut writer = HashWriter(Sha256::new());
    write_fact(&mut writer, entity, true)?;
    Ok(format!("{:x}", writer.0.finalize()))
}

fn entities<'a>(manifest: &'a Value, field: &str, identity: &str) -> Result<BTreeMap<&'a str, &'a Value>> {
    let rows = manifest.get(field).and_then(Value::as_array)
        .with_context(|| format!("分类输入缺少数组 {field}"))?;
    let mut result = BTreeMap::new();
    for row in rows {
        let id = row.get(identity).and_then(Value::as_str)
            .with_context(|| format!("{field} 缺少 {identity}"))?;
        ensure!(!id.is_empty() && !id.contains(['\t', '\n', '\r']), "分类实体身份无效：{identity}");
        ensure!(result.insert(id, row).is_none(), "分类输入身份重复：{field}/{id}");
    }
    Ok(result)
}

/// sha256(collection TAB id TAB sha256(compact fact JSON) LF), sorted by identity.
pub fn input_digest(manifest: &Value) -> Result<String> {
    let mut hash = Sha256::new();
    for (collection, field, identity) in COLLECTIONS {
        for (id, entity) in entities(manifest, field, identity)? {
            hash.update(collection.as_bytes());
            hash.update(b"\t");
            hash.update(id.as_bytes());
            hash.update(b"\t");
            hash.update(entity_digest(entity)?.as_bytes());
            hash.update(b"\n");
        }
    }
    Ok(format!("{hash:x}", hash = hash.finalize()))
}

pub fn strip_generated(manifest: &mut Value) {
    if let Some(object) = manifest.as_object_mut() { object.remove("classification"); }
    for (_, field, _) in COLLECTIONS {
        if let Some(rows) = manifest.get_mut(field).and_then(Value::as_array_mut) {
            for row in rows {
                if let Some(object) = row.as_object_mut() {
                    object.remove("plan_traits");
                    object.remove("course_attributes");
                }
            }
        }
    }
}

pub fn read_support_files(root: &Path) -> Result<BTreeMap<String, Value>> {
    std::iter::once(REPORT).chain(CONFIGS).map(|path| {
        Ok((path.to_owned(), crate::json_store::read(&root.join(path))
            .with_context(|| format!("分类产物缺少有效配套文件 {path}"))?))
    }).collect()
}

pub fn ruleset_digest(manifest: &Value) -> Result<&str> {
    let digest = manifest.pointer("/classification/ruleset_digest").and_then(Value::as_str)
        .context("尚未取得 Registry 分类产物；请先导出已审阅候选交由后台分类")?;
    validate_digest(digest)?;
    Ok(digest)
}

fn validate_digest(digest: &str) -> Result<()> {
    ensure!(digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
        "分类摘要必须是 64 位小写 SHA-256");
    Ok(())
}

fn string_list(value: Option<&Value>, label: &str) -> Result<()> {
    let list = value.and_then(Value::as_array).with_context(|| format!("{label} 必须是数组"))?;
    ensure!(list.iter().all(|v| v.as_str().is_some_and(|s| !s.is_empty())), "{label} 必须包含非空字符串");
    Ok(())
}

/// Check a reviewed artifact; this intentionally does not infer or repair traits.
pub fn validate(manifest: &Value, files: &BTreeMap<String, Value>, expected_ruleset: &str) -> Result<()> {
    validate_digest(expected_ruleset)?;
    let meta = manifest.get("classification").and_then(Value::as_object)
        .context("缺少 Registry 分类产物，禁止发布未分类候选")?;
    ensure!(meta.get("schema_version").and_then(Value::as_u64) == Some(1), "不支持的 classification.schema_version");
    ensure!(meta.get("mode").and_then(Value::as_str) == Some("candidate"), "shadow 分类产物仅供审阅，不能发布；请后台生成 candidate 模式产物");
    ensure!(ruleset_digest(manifest)? == expected_ruleset, "分类规则摘要不符，不能沿用旧规则结果");
    let expected_input = input_digest(manifest)?;
    ensure!(meta.get("input_digest").and_then(Value::as_str) == Some(&expected_input),
        "分类输入摘要不符：本批事实为 {expected_input}；必须重新分类，禁止沿用旧属性");
    for key in ["generator_version", "taxonomy_version"] {
        ensure!(meta.get(key).and_then(Value::as_str).is_some_and(|s| !s.is_empty()), "classification.{key} 缺失");
    }
    validate_ruleset_pin(manifest, expected_ruleset)?;
    ensure!(meta.get("drift_report").and_then(Value::as_str) == Some(REPORT), "分类漂移报告路径不受支持");
    let gate = meta.get("gate").context("classification.gate 缺失")?;
    string_list(gate.get("reasons"), "classification.gate.reasons")?;
    string_list(gate.get("approval_refs"), "classification.gate.approval_refs")?;
    ensure!(gate.get("status").and_then(Value::as_str) == Some("pass"),
        "分类门禁未通过（{}）：{}", gate["status"], gate["reasons"]);
    let report = files.get(REPORT).context("缺少同批 classification-drift-report.json")?;
    ensure!(report.get("schema_version").and_then(Value::as_u64) == Some(1), "不支持的分类报告版本");
    ensure!(report.pointer("/input/candidate_input_sha256").and_then(Value::as_str) == Some(&expected_input), "漂移报告输入摘要过期");
    ensure!(report.pointer("/ruleset/after_digest").and_then(Value::as_str) == Some(expected_ruleset), "漂移报告规则摘要过期");
    for key in ["generator_version", "taxonomy_version"] {
        ensure!(report.get("ruleset").and_then(|r| r.get(key)) == meta.get(key), "漂移报告 {key} 与清单不一致");
    }
    ensure!(report.get("gate") == Some(gate), "漂移报告门禁与清单不一致");
    for path in CONFIGS {
        ensure!(files.get(path).is_some_and(Value::is_object), "分类配置 {path} 缺失或无效");
    }
    for plan in entities(manifest, "curriculum_plans", "plan_id")?.values() {
        ensure!(plan.get("plan_traits").and_then(Value::as_object).is_some_and(|o| !o.is_empty()),
            "计划 {} 丢失 plan_traits，不能发布", plan["plan_id"]);
    }
    for descriptor in entities(manifest, "course_descriptors", "course_code")?.values() {
        let badges = descriptor.pointer("/course_attributes/display_badges").and_then(Value::as_array)
            .with_context(|| format!("课程 {} 缺少 course_attributes.display_badges", descriptor["course_code"]))?;
        for badge in badges {
            for key in ["id", "label"] {
                ensure!(badge.get(key).and_then(Value::as_str).is_some_and(|s| !s.is_empty()), "短标签缺少 {key}");
            }
            ensure!(badge.get("hint").is_some_and(|value| value.is_null() || value.is_string()), "短标签 hint 必须是字符串或 null");
            ensure!(badge.get("order").and_then(Value::as_i64).is_some(), "短标签 order 必须是整数");
            string_list(badge.get("evidence_refs"), "短标签 evidence_refs")?;
        }
    }
    Ok(())
}

/// Only generated fields are imported. Reviewed facts and routing remain owned by the manager.
pub fn attach(manifest: &mut Value, candidate: &Value, files: &BTreeMap<String, Value>, expected_ruleset: &str) -> Result<()> {
    validate(candidate, files, expected_ruleset)?;
    let digest = input_digest(manifest)?;
    ensure!(candidate.pointer("/classification/input_digest").and_then(Value::as_str) == Some(&digest),
        "分类产物不属于当前已审阅候选（期望输入 {digest}），请勿替换事实或归属");
    for (field, identity, generated) in [
        ("curriculum_plans", "plan_id", "plan_traits"),
        ("course_descriptors", "course_code", "course_attributes"),
    ] {
        let source = entities(candidate, field, identity)?;
        for row in manifest.get_mut(field).and_then(Value::as_array_mut).context("分类输入集合缺失")? {
            let id = row.get(identity).and_then(Value::as_str).context("分类实体身份缺失")?;
            let generated_value = source.get(id).and_then(|v| v.get(generated)).context("分类产物实体不完整")?.clone();
            row[generated] = generated_value;
        }
    }
    manifest["classification"] = candidate["classification"].clone();
    Ok(())
}

fn ruleset_identity<T: serde::Serialize>(files: &T, generator_version: &str) -> Result<String> {
    #[derive(serde::Serialize)]
    struct Identity<'a, T> {
        files: &'a T,
        generator_version: &'a str,
    }
    let mut writer = HashWriter(Sha256::new());
    serde_json::to_writer(&mut writer, &Identity { files, generator_version })?;
    Ok(format!("{:x}", writer.0.finalize()))
}

fn validate_ruleset_pin<'a>(manifest: &'a Value, expected: &str) -> Result<&'a serde_json::Map<String, Value>> {
    let hashes = manifest.pointer("/classification/ruleset_files").and_then(Value::as_object)
        .context("classification.ruleset_files 缺少完整分类源文件摘要")?;
    ensure!(hashes.len() == CONFIGS.len() + SCRIPTS.len(), "分类源文件摘要集合不完整或含未授权文件");
    for path in CONFIGS.into_iter().chain(SCRIPTS) {
        validate_digest(hashes.get(path).and_then(Value::as_str)
            .with_context(|| format!("分类源文件缺少摘要：{path}"))?)?;
    }
    let generator = manifest.pointer("/classification/generator_version").and_then(Value::as_str)
        .context("分类生成器版本缺失")?;
    ensure!(ruleset_identity(hashes, generator)? == expected, "分类源文件摘要集合与已核准规则摘要不一致");
    Ok(hashes)
}

/// Hash the three configs and five generator sources without executing them.
/// The files are required only at backend ingress and the frozen Registry
/// checkout, not in the end-user distribution.
pub fn verify_ruleset_files(root: &Path, manifest: &Value, expected: &str) -> Result<()> {
    let pinned = validate_ruleset_pin(manifest, expected)?;
    for directory in ["config", "scripts"] {
        ensure!(std::fs::symlink_metadata(root.join(directory))?.is_dir(), "分类源目录不是常规目录：{directory}");
    }
    let mut actual = BTreeMap::new();
    for relative in CONFIGS.into_iter().chain(SCRIPTS) {
        let path = root.join(relative);
        let metadata = std::fs::symlink_metadata(&path)
            .with_context(|| format!("分类源文件缺失：{relative}"))?;
        ensure!(metadata.is_file(), "分类源文件不是常规文件：{relative}");
        let mut file = std::fs::File::open(&path)?;
        let mut writer = HashWriter(Sha256::new());
        std::io::copy(&mut file, &mut writer)?;
        actual.insert(relative, format!("{:x}", writer.0.finalize()));
    }
    let generator = manifest.pointer("/classification/generator_version").and_then(Value::as_str).unwrap();
    let digest = ruleset_identity(&actual, generator)?;
    let changed = actual.iter().find(|(path, hash)| pinned[**path].as_str() != Some(hash.as_str()));
    ensure!(digest == expected && changed.is_none(),
        "分类源文件原始字节摘要不符：{}；实际规则摘要 {digest}，请固定正确规则后重新分类",
        changed.map(|(path, _)| *path).unwrap_or("generator_version"));
    Ok(())
}

/// Rule code/configuration is published by Registry, never silently overwritten by this consumer.
pub fn check_registry_rules(root: &Path, manifest: &Value, files: &BTreeMap<String, Value>) -> Result<()> {
    for path in CONFIGS {
        ensure!(root.join(path).is_file(), "Registry 尚未发布分类配置 {path}；请先由 Registry 后台发布规则");
        ensure!(crate::json_store::read(&root.join(path))? == files[path],
            "Registry 规则配置 {path} 已变化；请在 Registry 发布规则并重新分类，不覆盖远端配置");
    }
    verify_ruleset_files(root, manifest, ruleset_digest(manifest)?)?;
    let current_path = root.join("repository-manifest.json");
    if current_path.exists() {
        let current = crate::json_store::read(&current_path)?;
        if current.get("classification").is_some() {
            ensure!(ruleset_digest(&current)? == ruleset_digest(manifest)?,
                "Registry 规则版本已变化；请固定新基线后重新分类");
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "classification_tests.rs"]
pub(crate) mod tests;
