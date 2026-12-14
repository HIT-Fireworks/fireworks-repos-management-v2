# 薪火仓库管理

这是 HIT-Fireworks 的完整仓库管理工具。普通用户不需要会写代码，不需要安装 Python 或 Rust，也不需要输入 JSON、仓库编号、哈希或确认口令。

## 下载和启动

1. 在 GitHub Releases 下载 `fireworks-repository-manager-windows.zip`；
2. 完整解压 ZIP；
3. 双击 `启动薪火仓库管理.cmd`；
4. 使用 `↑` / `↓` 选择、`Enter` 确认、`Esc` 返回。

## 首页功能

- **从教务系统更新数据**：默认核对全部培养方案版本、全部历史和当前入学年级、学院及专业；也可单独诊断指定范围；
- **查看和搜索资料**：按课程名或资料名浏览当前仓库；
- **管理远端仓库**：预览并同步 Registry、创建缺失仓库、修正描述/公开性/template/default branch、归档不再使用的空仓；
- **合并几份资料**：中文列表多选、填写结果名、预览后执行；
- **拆分一份资料**：按完整课程代码及名称、独立文件明确分配到目标仓库；共享文件关联的课程必须同仓；
- **查看任务记录**：恢复中断的教务更新、Registry/仓库同步、合并或拆分；
- **系统检查**：检查离线数据、Git 与 GitHub 登录状态；
- **退出**。

## 从教务系统更新数据

有些专业到大二、大三才敲定课程。只查最新入学年级，会漏掉旧年级改学分、换学期或调整毕业要求的情况。日常更新请保留“全量更新（默认）”。

![管理器首页](docs/screenshots/home.png)

![更新范围：默认核对两套完整目录，另有两项定向诊断](docs/screenshots/update-scope.png)

1. 首页选择“从教务系统更新数据”，确认“全量更新（默认）”后打开独立的 Microsoft Edge 或 Google Chrome 登录窗口；
2. 在该窗口完成哈尔滨工业大学统一身份认证。程序会自动检测登录结果，无需查看或复制 Cookie；
3. 登录窗口使用本机专用浏览器数据目录；Windows 下位于 `%LOCALAPPDATA%\FireworksRepositoryManager`。认证状态由 Edge/Chrome 管理并保留，不读取日常浏览器配置，也不另存明文 Cookie；
4. 全量更新自动读取本次可见的两套目录，逐一核对各学院、专业的所有培养方案版本和所有入学年级的执行教学计划。若只想排查某个专业，在登录前明确选择“定向诊断”，再选版本或年级、学院和专业。版本年份不是入学年级，定向结果不代表全校；
5. 审阅课程新增、移出、教学字段及方案要求的变化，逐条选择“接受教务变化”或“保留当前数据”。按 `V` 查看新旧字段，按 `A` 全部接受，按 `R` 全部保留；
6. 审阅决定自动保存在本机，可从“查看任务记录”恢复，无需重新登录。每个接受的新增课程代码都需要明确选择现有资料库或新建独立课程资料库；
7. 查看本地仓库变更预览，再检查远端。选择和预览不会立即创建仓库或修改生产数据；
8. 后台 Registry 分类完成并通过门禁后，最终确认依次同步 Registry、管理远端仓库、验证远端，再原子切换本地状态及同批分类报告/规则配置。未分类或旧摘要的预览不能发布。

全量指核对范围，不是覆盖写入。只审阅真实教学变化。采集时间、来源地址、相等学分的写法（`1` 和 `1.0`），以及与学院代码相符的名称前缀（如 `[52]未来技术学院` 中的 `[52]`）不算修改。原文保留。考试周、放假等校历安排只保留在计划中，不作为课程或待补课号，也不建仓。不能只凭名称把真实课程当成日程。

目录查询完成不等于每份计划都有课程。遇到学校确认的空表，程序记下是哪份计划，保留历史记录，继续查询下一份。只有非空计划计入本批候选；全部为空时不生成候选。没查到的旧计划不会被删除。请求失败或响应不完整时停止本批，不能当成空表或“没有变化”。

认证失效时，程序会识别 401/403、登录重定向、ATrust 或统一身份认证页面，并通过专用学校登录窗口受控刷新认证；仍不可用时提示重新登录，不会把登录页当成课程数据。登录时可按 `Esc` 取消并返回，后台会关闭自己启动的浏览器进程，专用浏览器数据目录仍保留在本机。

## 数据与仓库同步

更新过程维护：

- `curriculum_plans`、`curriculum_records`、`course_descriptors`；
- `indexes/by-plan.json`、`indexes/pending-course-code.json`；
- `repository-manifest.json`、`repository-topology.v4.json`、`repository-file-routes.v4.json`；
- Registry 的 `curriculum/plans`、`records`、`descriptors` 和 `history` 动态树；
- GitHub 仓库的创建、description、公开性、archive、template 和默认分支。

课程目录和资料归属分开维护。新课还没有资料时可登记为“待资源”（`pending_resources`）：保留完整课号、教学安排和分类，可以查到课程，但没有资料仓链接，不会触发建仓。同名只作为建议，不会获得旧文件。同一新代码出现在多个方案时只需决定一次。

已有资料归属的课号直接绑定唯一 `repo_id` 与 `physical_repository_id`，不存在资源组中间层。保留已有绑定；有资料要接入时明确选择目标，实际迁仓仍须核对原件、共享关系、文件树和审批。课程移出本次查询范围后保留历史记录和原有资料；未查询的方案保持不变。`course_groups` 与 `course_group_memberships` 仅表示教学计划导航关系，不是资源归属。

## 安全与恢复

- 操作前冻结本地状态、GitHub actor、Registry 和每个源/目标仓库的 exists/HEAD/tree；
- 计划和任务记录带内容身份，篡改后拒绝继续；
- Registry 先 clone、写固定动态树、commit、push 并校验；
- 仓库动作逐项记录，可在程序中断后恢复；
- 新仓库先保存 GitHub 不可变 ID，再等待模板初始提交和 README 就绪；中断后依据创建凭据续接，不重复创建或自动认领未知同名仓库；
- 更新课程 README 前核对冻结版本，写入时携带当前 SHA；连接中断后先检查远端结果，已经达到目标内容时不重复写入；
- 远端全部验证完成后，才原子切换本地 manifest/topology/routes 与同批分类报告和规则配置；
- split/merge 使用精确 Git blob→tree→commit，保持实际相对路径和原字节；资料使用预设中文分类，软件包和多文件文档保留必要内部结构。同路径或文件/目录冲突拒绝操作，先明确重命名、重新清点再预览；
- 任何本地或远端漂移都会停止。
- 每个源课程代码及已清点文件恰好去往一个目标；共享文件不能复制或跨仓拆散，显式文件选择不能违背课程归属；
- 预览读取冻结源树，未清点文件保留或明确随迁，无法确定去向就拒绝；仓库 README、LICENSE、repository.toml、workflow 不会被空树静默删除；
- split/merge 同步更新 descriptor、教学记录、仓库清单与课程路由，并通过同一个本地状态事务落盘，后续教务更新不恢复旧归属。

## 教务分类后台交接

全量核对、按变化更新。联合预览只计算实际核对的计划，沿用的历史计划不算本次已核实。审阅后由 Registry 自动分类：核对受影响的计划和新旧课号并集，聚合每个课号历年的全部安排，查看漂移报告。不要因为某份计划没有新课号，就漏掉课程性质或培养要求的变化。

分类规则只在 Registry 维护和运行；管理端只校验并接收已审阅产物，不另行判断身份，也不要求终端用户安装 Python。改变方案、原始记录、课程描述或课程归属后，旧分类不得沿用。旧的未分类安装包仍可浏览、审阅和导出候选，但不能同步发布教务数据。

在教务预览按 Enter 时，如果本批尚无分类产物，程序会保留正式状态，导出候选到任务目录下的 `classification/<输入摘要>/`，并显示路径。维护人员将其中的 `input/` 交给 Registry 受控分类作业。已使用同版规则的候选，可把后台的完整 `candidate` 产物放入该目录的 `classified/`，然后在管理端重试；首次接入或更换规则必须显式核准规则摘要。

维护人员也可使用原生命令完成交接（以下命令不发布、不修改正式三份数据）：

```sh
# --review 可重复，指向已经完成审阅及新课归属选择的任务文件；省略则导出当前状态。
薪火仓库管理 --workspace "$M" --export-classification-input "$HANDOFF" --review "$REVIEW"

# 后台输出目录包含完整 Registry 清单、同批报告、三份分类配置及五份分类器源文件。
# SHA256 为维护人员固定的 Registry 规则摘要，不从未知产物中自动信任。
薪火仓库管理 --workspace "$M" --classified-candidate "$CLASSIFIED" \
  --preview "$HANDOFF/manager-preview.json" --ruleset-digest "$SHA256" --output "$PREPARED"
```

`--output` 必须是不存在的隔离目录，结果包括三份管理文件、各自引用的分片、分类报告、三份配置及 `manager-preview.json`。分类导入仅附加标准属性，不能替换已审阅事实或资料路由。需执行远端同步时，维护人员另行显式调用 `--publish-classified-preview "$PREPARED/manager-preview.json"`；该命令仍核对本地/远端冻结基线、输入/规则摘要、`candidate` 模式及 `pass` 门禁。分类通过不代替资料迁移批准；已分类状态的拆合仓同样要接收与新归属一致的 Registry 产物，不能把旧属性带入新归属。

下次同步和 Windows 发行包必须一起携带 `classification-drift-report.json`、`config/classification-taxonomy.v1.json`、`config/plan-classification-rules.v1.json`、`config/classification-overrides.v1.json` 及其引用分片。缺失、摘要过期、shadow 模式或待审批结果均拒绝发布。后台产物导入及远端发布前，原生程序会从三份配置与五份分类器源文件的原始字节重算规则摘要，并核对 `classification.ruleset_files`；只改脚本或 JSON 空白也不能沿用旧批准。分类器源文件仅用于后台产物/远端完整性核验，不执行、不进入终端用户发行包。管理端不会覆盖远端已变化的规则配置；规则变更须先在 Registry 受控发布，再固定新基线重新生成候选。

## Windows 发行包

普通用户包只包含：

```text
薪火仓库管理.exe
启动薪火仓库管理.cmd
请先看我.txt
config/repository-topology.v4.json
config/repository-file-routes.v4.json
config/classification-taxonomy.v1.json
config/plan-classification-rules.v1.json
config/classification-overrides.v1.json
classification-drift-report.json
.fireworks-json/
data/repository-manifest.no-collection.v4.json
data/.fireworks-json/
config/.fireworks-json/
```

生产运行时是单一 Rust EXE；登录功能使用系统已安装的 Microsoft Edge 或 Google Chrome，不会读取日常浏览器配置。Python 不进入发行包。`scripts/fireworks_manager_core.py` 与 `scripts/repository_management.py` 已撤下命令行入口，函数仅供旧 fixture 的历史离线行为对照；不得导入这些函数操作当前 canonical 数据。`generate-repository-manifest.py`、`provision-repositories.py`、`validate-repository-manifest.py` 以及旧资源组配置是冻结迁移执行器/历史证据，不是当前生成、校验或生产管理入口。当前控制面使用上述 Rust 运行时、三份 canonical 文件及同批分类报告/规则配置（含其引用分片）。

全量教务数据使用内容寻址 JSON 分片保存，程序读取时会核验每片的 SHA-256 和字节数并还原完整数据。安装包中的 `.fireworks-json` 目录如存在，必须与对应 JSON 文件一起保留；只复制三份根 JSON 会导致数据不完整。

大规模预览校验采用借用式序列化和逐分片规范哈希，保持原有冻结身份不变，不为校验复制整份数据树。原始 GitHub 错误及退出状态保存在任务记录中，便于区分认证、参数和网络错误。

## 当前快照与分类规则

- 255 个受管仓库：251 个资料仓（其中 74 个已收录资料）、2 个控制仓和 2 个模板仓；
- 4,613 份培养方案及执行教学计划，分别保留方案版本和入学年级；
- 226,560 条原始记录、16,436 个完整课程代码描述，其中 16,431 个有课程记录；
- 593 份独立资料，共 9,118,314,052 字节。目录清点以资料仓默认分支的 Git Tree 为准；同仓改路径不改变课程归属。

使用 `教材/`、`笔记/`、`课件/`、`试卷/`、`作业/`、`实验/`、`软件/`、`教程/`、`模板/`、`项目/`、`其他/` 预设中文分类。维护者不得自行新增根级分类；需要新分类时须统一修改管理规则。根目录只保留仓库说明、许可证及配置。分类不是资源组，不绑定课程集合；真实软件包和多文件文档可在分类内保留内部目录。

## CI 与发行

资料与模板仓不独立启动 CI；Registry 集中验证分片与路由。本仓 `native-ci.yml` 仅在 Rust 代码等相关 PR 或手动运行时检查；Windows 包仅由 `manager-v*` Tag 或手动打包，包含全部引用的隐藏 JSON 分片。工作流使用缓存、超时与并发控制，避免每次资料变更都编译管理工具。

## 维护人员验证

```sh
cargo test --locked --manifest-path repository-tui/Cargo.toml
cargo run --quiet --locked --manifest-path repository-tui/Cargo.toml -- --check
python scripts/validate-registry.py --root .
```


Rust 测试覆盖两类教务 HTTP 请求、完整分页和查询范围、官方专业全名与培养类型、教学模块与毕业要求、认证失效刷新、Cookie 请求头、重复及无代码课程差异、审阅接受/保留、新课程显式归属、历史记录和旧文件保护、审阅跨重启恢复、篡改与状态漂移拒绝、Registry bare-remote、仓库生命周期、中文八项首页和 split/merge 状态机。
