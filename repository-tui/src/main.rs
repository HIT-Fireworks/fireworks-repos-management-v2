use std::path::PathBuf;

use anyhow::{bail, Context, Result};
use repository_tui::{run, run_headless, Manager};

fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let mut workspace: Option<PathBuf> = None;
    let mut check = false;
    let mut export = None;
    let mut classified = None;
    let mut preview_path = None;
    let mut output = None;
    let mut ruleset = None;
    let mut publish = None;
    let mut reviews = Vec::new();
    while let Some(argument) = args.next() {
        match argument.to_string_lossy().as_ref() {
            "--workspace" | "--root" => workspace = Some(PathBuf::from(args.next().context("--workspace 缺少路径")?)),
            "--check" => check = true,
            "--export-classification-input" => export = Some(PathBuf::from(args.next().context("缺少候选输出目录")?)),
            "--classified-candidate" => classified = Some(PathBuf::from(args.next().context("缺少 Registry 分类产物目录")?)),
            "--preview" => preview_path = Some(PathBuf::from(args.next().context("缺少已冻结的 manager-preview.json")?)),
            "--output" => output = Some(PathBuf::from(args.next().context("缺少同步输出目录")?)),
            "--ruleset-digest" => ruleset = Some(args.next().context("缺少已核准规则摘要")?.to_str().context("规则摘要不是 UTF-8")?.to_owned()),
            "--review" => reviews.push(PathBuf::from(args.next().context("缺少已保存审阅路径")?)),
            "--publish-classified-preview" => publish = Some(PathBuf::from(args.next().context("缺少已分类 manager-preview.json")?)),
            "-h" | "--help" => {
                println!(
                    "薪火仓库管理 [--workspace PATH] [--check]\n\n\
                     普通使用请直接双击启动，无需参数。\n\
                     --workspace PATH  维护人员指定数据目录\n\
                     --check           检查安装包及已发布分类是否完整\n\
                     后台分类交接（均不调用 Python）：\n\
                     --export-classification-input DIR [--review FILE ...]\n\
                       导出当前或已审阅联合候选，保留正式数据不变\n\
                     --classified-candidate REGISTRY_DIR --ruleset-digest SHA256\n\
                       [--preview FILE] --output DIR\n\
                       校验同批 candidate/pass 产物并准备同步管理文件，不发布\n\
                     --publish-classified-preview FILE\n\
                       显式执行已分类预览的远端同步及本地状态事务"
                );
                return Ok(());
            }
            unknown => bail!("未知参数：{unknown}"),
        }
    }
    let modes = usize::from(check) + usize::from(export.is_some()) + usize::from(classified.is_some()) + usize::from(publish.is_some());
    if modes > 1 { bail!("检查、导出、导入与发布不能同时执行") }
    if (!reviews.is_empty() && export.is_none())
        || ((preview_path.is_some() || output.is_some() || ruleset.is_some()) && classified.is_none()) {
        bail!("审阅参数仅用于导出；预览、规则摘要与输出参数仅用于分类导入")
    }
    let workspace = match workspace {
        Some(path) => path,
        None => Manager::discover()?.workspace().to_path_buf(),
    };
    if export.is_some() || classified.is_some() || publish.is_some() {
        let mut manager = Manager::new(&workspace);
        manager.reload()?;
        if let Some(destination) = export {
            let preview = if reviews.is_empty() {
                manager.current_repository_sync_preview()?
            } else {
                let mut sessions = reviews.iter().map(|path| manager.resume_curriculum_review(path)).collect::<Result<Vec<_>>>()?;
                manager.materialize_curriculum_updates(&mut sessions)?
            };
            let digest = manager.export_classification_input(&preview, &destination)?;
            println!("候选输入：{digest}\n后台交接目录：{}\n未修改正式状态或远端。", destination.display());
        } else if let Some(root) = classified {
            let ruleset = ruleset.context("分类导入必须显式提供 --ruleset-digest")?;
            let destination = output.context("分类导入必须提供隔离的 --output 目录")?;
            let mut preview = match preview_path {
                Some(path) => manager.load_classification_preview(&path)?,
                None => manager.current_repository_sync_preview()?,
            };
            manager.attach_classified_candidate(&mut preview, &root, &ruleset)?;
            manager.export_classified_manager_files(&preview, &destination)?;
            println!("已准备同批管理文件：{}\n未修改正式状态或远端。", destination.display());
        } else if let Some(path) = publish {
            let preview = manager.load_classification_preview(&path)?;
            let remote = manager.plan_remote_sync(&preview)?;
            let journal = manager.execute_remote_sync(&preview, &remote)?;
            println!("{}", serde_json::to_string_pretty(&journal)?);
        }
        return Ok(());
    }
    if check {
        let dashboard = run_headless(workspace)?;
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "health": dashboard.health,
                "repository_count": dashboard.repositories.len(),
                "file_route_total": dashboard.routes.file_total,
                "file_routes_loaded": dashboard.routes.file_routes.len(),
                "course_code_route_total": dashboard.routes.course_code_total,
                "course_code_routes_loaded": dashboard.routes.course_code_routes.len(),
                "plan_count": dashboard.plans.len(),
                "journal_count": dashboard.journals.len(),
                "query": dashboard.query,
                "logs": dashboard.logs
            }))?
        );
        return Ok(());
    }
    run(workspace)
}
