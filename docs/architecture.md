# 传奇助手 · 原理与架构地图

> **版本**：V2「墨金」· 定稿
> **日期**：2026-12-12
> **范围**：传奇助手主程序（`apps/shotspace`）+ 密钥中心（`apps/keygen`，仅到授权接口边界）
> **设计基准**：`E:\设计图\传奇游戏辅助\V2\legend-assist-ink.pen` 主页面「墨金 · 重设计」；`keygen-ink.pen` 为独立签发工具设计
> **代码基准**：`main`（业务代码：`apps/shotspace/host/src/{plan,runtime}/`、`db.rs`、`tray.rs`、`entity/`；坐标层 `crates/legend-coords`）
> **状态**：共享理解定稿；UI、运行态模型、方案持久化与托盘已建；方案页临时窗口扫描与坐标录制 OCR 已建；运行时扫描 / 识别 / 执行、客户端授权尚未实现
> **图例**：✅ 代码已实现 · 🎯 设计稿明确 · 🧭 已确认决策 · 🚧 待建/待验证

---

## 0. 阅读说明

- 本文件描述的是 **「原软件原理 + V2 目标架构」**，不是当前代码现状。
- 现状已有方案域模型、运行态模型、方案 SQLite 持久化、托盘，以及方案页临时窗口扫描与坐标录制 OCR；其余部分来自设计稿与 40+ 项确认。
- 设计稿「备选版本 · 墨金」页已作废，以主页面为准。
- 设计稿中的坐标、序列号、窗口尺寸等数值均为占位示例，不是真实参数。
- §5 的行号仅供快速定位，代码改动后会漂移。

---

## 1. 一句话原理

传奇助手是 **Windows 本地多开挂机工具**：用窗口匹配规则自动接管最多 5 个传奇客户端，在 **前台时分复用**下按「方案 → 路线 → 环节 → 步骤」执行录制的键鼠/地图格坐标动作，用 **地图模板 + OCR/模板匹配** 读取 HP、地图、人物坐标等状态，支持顺序/随机轮转、回城、日志与托盘；授权走 **机器码绑定 + 离线 Ed25519 验签**。keygen 是本地签发/核销工具。

---

## 2. 产品原则（不可违背）

1. 全本地、离线验签、不采集账号数据。
2. 无安装向导 / 欢迎页 / 环境检测；运行库与识别模型随包；首次打开直接进入未激活页。
3. 一个实例只绑定一个方案；方案参数共享；窗口命中规则即自动接管。
4. 改动即时生效、自动保存；成功可撤销、失败给原因、危险操作二次确认。
5. 识别项数据类型固定且优先于识别方式；ROI 只能圈选，不手填。
6. 必录 4 项（当前地图、人物坐标、自动挂机、自动捡物）缺一不可启动。
7. 离线授权无法实时吊销；「吊销」只在 keygen 本地库作废，客户端靠到期 / 换号感知。
8. AI 自动择优暂缓；轮转只保留顺序 / 随机。
9. **实例隔离**：除前台键鼠输入必须串行外，实例之间不共享可变运行态，故障不扩散，资源不互相饿死。

---

## 3. 现状快照

### 3.1 工程结构

| 部分            | 现状                                                                                                                                                                                                                                                                                                |
| --------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Cargo workspace | `apps/shotspace/host`（Tauri 2 主程序壳）、`apps/keygen/host`（授权签发）、`crates/license-core`（离线序列号）                                                                                                                                                                                      |
| 前端            | React 19 + Rsbuild 2 + Chakra 3 + TanStack + React Flow；pnpm workspace                                                                                                                                                                                                                             |
| shotspace 前端  | ✅ Chakra 墨金主题 + 23 个设计界面与弹窗；方案库 / 地图模板已接 Tauri 命令，工作台与授权仍为演示数据                                                                                                                                                                                                |
| keygen 前端     | ✅ overview / generate / keys / customers 四个功能区完整                                                                                                                                                                                                                                            |
| shotspace host  | ✅ `plan/` 域模型、`runtime/` 运行态、`db.rs` 方案持久化、`tray.rs` 托盘；命令层含方案 CRUD；未依赖 `license-core`                                                                                                                                                                                  |
| keygen host     | ✅ SeaORM 2 + sqlx-sqlite + 8 个业务命令 + 签发/导入导出/验签                                                                                                                                                                                                                                       |
| license-core    | ✅ HMAC-SHA256 + 机器码 + 套餐（待换 Ed25519）                                                                                                                                                                                                                                                      |
| 测试            | 230 个默认运行的 Rust（shotspace 177：plan 55 / runtime 37 / db 20 / tray 3 / window_scan 6 / ocr 5 / recognition 7 / commands 15 / roi_pipeline 16 / recognition_cache 3 / template_store 3 / persistent_capture 7；legend-coords 33；license-core 10；keygen 10）；前端 21 keygen + 120 shotspace |

### 3.2 已声明但未落地

`xcap`、`image`、`rusto-rs` 已用于**方案页配置期链路**：坐标录制识别人物坐标锚点；地图模板页圈选后 OCR 填入测试值，再按解析规则求值。`capture` 负责整窗截图与区域编码，`ocr::OcrPool` 负责 OCR；人物坐标由模板「人物坐标」识别项的解析规则先得到 `X:Y` 文本，`PlayerCoordinateProcessor` 只做坐标转换。该链路不参与运行时识别调度。仅声明未引用的能力：`rustautogui` / `enigo` / `playact`（输入与行为树）、`winit`（叠加层）。Tauri 插件中 `clipboard-manager` / `dialog` / `fs` / `store` / `log` 已初始化并写入 capability；`updater` / `autostart` 待接入。

OCR 模型资源已就位并已接入配置期识别：`apps/shotspace/host/resources/ocr/ppocrv6_*.rten`。

识别管线 `roi_pipeline` 固定为：一次整窗截图 → 按 ROI 基准矩形切分 → 每个 ROI 交给各自的 `RoiRecognizer` 并行识别 → 等全部完成后返回 `Map<ROI 标识, RawRecognition>`。OCR 实现 `OcrRecognizer` 使用共享 `OcrPool`，逐 ROI 灰度化、放大编码后识别；可挂 `RecognitionCache`（`recognition_cache`），按方案 / 模板 / 窗口 / 识别项 / ROI 组合键与像素指纹缓存原始文本，指纹未变时跳过灰度、编码与 OCR。`recognize_template_rois` 支持 `rois` 覆盖：配置期批量测试可用未保存的草稿 ROI 覆盖已保存配置，被覆盖的识别项会从模板匹配集合中剔除以避免重复 ROI；前端一次「测试识别」会把所有可 OCR 的草稿合并成一次截图 + 一批任务。`ocr_region`、人物坐标录制链路 `read_player_anchor` / `resolve_step_coordinate` 也都使用带缓存的 `OcrRecognizer`。模板匹配实现 `TemplateMatchRecognizer` 各自持有模板图、相似度阈值与颜色兜底，不占用 OCR 池。`RoiTask` 把矩形与识别实现绑定，因此同一批次可以混用不同实现。`recognize_template_rois` 会加载模板图并为模板匹配项构造独立实现；任一 ROI 失败时整批返回带标识的错误。管线只产出原始识别结果，解析与类型转换仍由 `recognition` / `plan` 完成。

模板图通过 `choose_template_image` 选择并复制到应用数据目录 `template-images/`，配置只保存文件名；`read_template_image` 供前端预览，`test_template_match` 在游戏窗口 ROI 上返回命中与相似度。颜色取值使用 Chakra UI 的 `ColorPicker` 弹层（色域 + 色相 + 预设色块 + 屏幕取色）。吸管优先使用浏览器 EyeDropper；`bundle.windows.minimumWebview2Version` 设为 `120.0.2210.0`，运行时低于该版本或页面不是安全上下文时，降级为自建 `color-pick-overlay` 透明叠层（覆盖所有显示器，支持点击取色、Esc / 右键 / 取消按钮退出），由 `pick_screen_color` 调用 Win32 `GetCursorPos` + `GetPixel` 读取像素。选中的 `#RRGGBB` 随模板配置一起保存。

PP-OCRv6 检测配置固定为 `limit_type = "max"`、`limit_side_len = 960`：小 ROI 不再被放大到短边 960 再检测（默认 `min` 会把 236×46 的小图放大到约 4930×960）。本机 debug 构建同帧对比（不含截图）：单 ROI 生产管线约 34.5 ms（旧整图灰度方案约 64.9 ms），14 个 ROI 约 433 ms（旧方案约 460 ms）。

release 构建实测（窗口 1539×1193，同帧热态）。移除 5 个识别项后当前方案共 **11 个识别项**：9 个 OCR（`currentMap`、`characterPosition`、`hp`、`maxHp`、`mp`、`maxMp`、`level`、`reviveAvailable`、`isDead`）+ `autoGrind` / `autoLoot` 两个模板匹配。默认使用纯 Rust `rusto-nn` 会话后端，OCR 池容量 **12**：9 个 OCR 项生产管线 **82.4–90.4 ms**、单 ROI **15–17 ms**、缓存首次 **70.7–74.7 ms**、二次 **1.1–1.2 ms**、首次 OCR 引擎初始化 **27–29 ms**。池容量 12 沿用移除前的调优结果；当前 9 个 OCR 任务可一次覆盖。旧 16 项全 OCR 压测（池 2 约 200 ms、池 14 约 123–140 ms）仅作历史参考。

若把 11 项全部按 OCR 压测（含两个模板匹配项）：生产管线 **90.9–103.2 ms**、缓存首次 **82.7–87.9 ms**、内存约 **183–185 MB / 306–309 MB**。曾 A/B RTen（旧 16 项）快 10–20% 但 14 引擎多占约 90 MB，已回退纯 Rust。当前 9 个 OCR 项中 `currentMap`/`characterPosition`、`hp`/`maxHp`、`mp`/`maxMp`、`reviveAvailable`/`isDead` 四对 ROI 几乎重叠；若按共享 ROI 去重，9 次 OCR 可降为 5 次（尚未实现）。

持久 WGC 捕获把截图中位数从上版约 59.4 ms 降到 **1.3–1.6 ms**（约 42 倍），单 ROI 端到端 `capture_and_recognize` 从约 71.7 ms 降到 **15–17 ms**；9 个 OCR 项端到端约 **84–92 ms**，11 项全 OCR 压测端到端约 **92–105 ms**。捕获会话首次启动是一次性开销（约 229–289 ms，含 WGC / D3D 初始化与首帧）；窗口扫描 / 聚焦时会在后台预热捕获会话，隐藏这次冷启动。

ROI 拼图策略也做了实测：把全部 ROI 灰度图纵向拼成一张图只调用一次 OCR，11 项全 OCR 压测中位数 **146.9 ms**（同次逐 ROI 为 103.2 ms），更慢且拼接后的文本与逐 ROI 结果不一致；单 ROI 时二者相当。逐 ROI Otsu 在该次压测为 94.7 ms，但有 9 个识别项的文本与生产不一致，不采用。因此批量识别仍采用逐 ROI 并行 OCR。

启用 `RecognitionCache` 后同一帧 9 个 OCR 项首次约 **70.7–74.7 ms**、二次约 **1.1–1.2 ms**；11 项全 OCR 压测首次 **82.7–87.9 ms**、二次 **1.1 ms**；稳定画面端到端约 **2.5–3 ms**（截图 + 缓存命中）。缓存按方案 / 模板 / 窗口 / 识别项 / ROI 组合键与像素指纹命中，画面未变时跳过灰度、编码与 OCR；配置期批量测试、`ocr_region` 与人物坐标录制链路都走该缓存。共享 ROI 去重尚未实现。

内存实测（`GetProcessMemoryInfo`，release 多次运行）：基线工作集 **11.1 MB**；启动持久捕获会话后 **66.4 MB**（峰值 73.4 MB），主要是 WGC / D3D / DXGI 运行时映射与一帧 1539×1193 RGBA 缓冲；首个 OCR 引擎后约 **75 MB**（峰值约 92 MB）；连续截图 10 次后约 **82 MB**（峰值约 105 MB，分配器保留，不再线性增长）；9 个 OCR 引擎 + 识别缓存就绪后工作集 **166–168 MB**、峰值 **270–272 MB**；11 项全 OCR 压测为 **183–185 MB / 306–309 MB**。池容量 12，但引擎按需创建，9 个 OCR 任务只会建 9 个引擎。持久捕获最多同时保持 5 个窗口会话，超出时按最近使用时间淘汰。

批量时编码与 OCR 是主要耗时，逐 ROI 灰度只省掉整图灰度这一步。逐 ROI 灰度与旧方案文本一致；逐 ROI Otsu 会把坐标 `138` 误读为 `133` 并影响多个识别项。

### 3.3 系统上下文

```
┌──────────────────────────────┐
│ React 19 + Chakra 3 前端      │
│ 工作台 / 方案 / 授权 / 设置    │
└──────────────┬───────────────┘
               │ Tauri 2 IPC（command / event）
┌──────────────▼─────────────────────────────────────────┐
│ Rust Host（单进程）                                     │
│  plan 域模型 │ 窗口扫描/匹配 │ 前台租约调度              │
│ 截图(WGC 持久会话) │ 识别管线 │ 行为树执行(playact)         │
│  存储(JSON+SQLite+logs) │ 授权客户端 │ 更新器 │ 托盘     │
└──────┬────────────────┬────────────────┬───────────────┘
       │ Win32 API       │ 本地文件/SQLite │ HTTPS
  游戏客户端窗口      本地数据         更新清单/增量包
┌──────────────────────────────┐
│ Keygen（Tauri + SQLite）      │
│ 客户 / 密钥 / 签发 / 核销      │
└──────────────────────────────┘
```

---

## 4. 运行时架构

### 4.1 启动与授权

- **状态机**：未激活（锁定）→ 激活 → 有效；到期 → 宽限只读 7 天 → 锁定。工作台、方案、窗口控制随状态解锁 / 降级。
- **激活**：机器码（硬件指纹哈希）→ 多行粘贴序列号或导入 `.lic` → 本地 Ed25519 验签（约 1 秒）→ 进入工作台。
- **套餐**：体验 7 天（限一次）/ PRO 365 天；窗口额度 5 个；换号不换机，本地数据保留。
- **验签**：keygen 用独立私钥签发 `SS2` 授权码，客户端内置 Ed25519 公钥；授权内容包含设备码、套餐、窗口额度和到期日。旧 HMAC 序列号不再被客户端接受。
- **存储**：签名授权码保存在 `resources/data/license.lic`；启动服务和运行周期内重新验签、核对设备码与到期日。序列号不写日志。
- **keygen**：本地 Tauri + SQLite；签发绑定「机器码 + 套餐 + 窗口数 + 有效期」的序列号 / 许可证；吊销只在本地库作废，客户端离线无法实时感知。

### 4.2 窗口扫描与实例分配

- 每 60 秒扫描；匹配字段：进程名 / 窗口标题 / 进程路径 / 应用名 / 窗口类名 / 窗口句柄 / 窗口尺寸；运算符：前缀 / 包含 / 正则（60 ms 超时）。
- 规则组间 OR、组内 AND/OR 可配置（旧数据默认 AND）；命中后二次确认：≥1024×768、窗口可见、未最小化、进程未挂起、标题不含「更新」。
- **冲突** 🧭：按方案库顺序首个命中者接管；保存时提示规则重叠；手动分配可覆盖自动结果，按窗口指纹记忆。
- **指纹**：`hash(进程路径 + 窗口类名 + 标题中的区服 / 账号)`，不用 PID / 句柄，保证重启、改名后仍可识别。
- 排除名单：加入后立即停止控制；额度按已绑定窗口计算。
- **实例状态**：`Idle`（待运行）/ `Starting` / `Running`（运行中）/ `Frozen`（冻结）/ `Stopping` / `Abnormal`（异常）；UI 的「只读 / 已锁定」由授权覆盖在 `InstanceStatus` 上，不进入实例状态机。
- **临时扫描**：方案页的窗口扫描使用 Win32 枚举 + 规则匹配，包含隐藏与最小化窗口；设置游戏根目录时只保留目录下的进程。该扫描仅用于窗口绑定配置预览，不写入 `runtime/`、不影响调度或实例状态；运行时扫描后续接入。
- **圈选叠层**：圈选前先激活第一个命中规则的窗口；主窗口保持显示，透明叠层只覆盖该窗口客户区，鼠标仅在叠层内生效；没有匹配窗口时提示先启动游戏并检查规则。
  - **模板 ROI**：叠层像素按视口比例换算为 1024×768 虚拟画布坐标与宽高后保存，与窗口尺寸 / DPI 无关。拖动时以 4px 金色虚线框和 9px 角点实时预览，松开鼠标即完成并关闭叠层；Esc 取消。顶部居中显示紧凑录制状态条（录制项 · 模板 · 识别方式），状态条不拦截鼠标。
  - **事件隔离**：圈选与坐标录制叠层显式关闭鼠标穿透（`setIgnoreCursorEvents(false)`），阻止指针 / 键盘事件透传到游戏窗口；结束事件处理后再关闭叠层，避免点击落到游戏。
  - **坐标录制十字标**：打开叠层前先按所选模板读取人物坐标锚点；十字标实时显示「地图格坐标」与「客户区坐标」，点击后再由后端重新 OCR 并按比例换算最终地图格坐标。
  - **步骤点击坐标**：叠层点击先按视口比例归一化为 0..1，再由后端按所选模板的「人物坐标」识别项截图、OCR 并解析出 `X:Y` 锚点，经 `internal_to_map` 换算为地图格坐标保存。窗口尺寸 / DPI 变化只会改变叠层像素，不改变比例与地图格结果。

### 4.3 前台租约调度（核心）

- **5 个实例 = 逻辑并发 + 前台时分复用**：同一时刻只有一个窗口接收真实键鼠输入；截图、识别、等待都在后台。
- **步骤级租约** 🧭：实例只在需要输入时申请前台；一次租约执行一个完整步骤（若客户端失焦会关闭弹窗，则覆盖整个不可分割的交互组）；等待 / 识别 / 加载期间释放。
- **租约上限 + 看门狗**：防止卡死；异常（死亡、回城、验证码）可插队；用户操作优先。
- **前台切换**：`SetForegroundWindow` + `AttachThreadInput` / 模拟按键；切换后校验活动窗口；失败重试 → 实例异常。🚧 需原型验证（部分客户端用 DirectInput / raw input，可能拒绝合成输入）。
- **执行单元**：方案模型编译成的 playact 行为树；步骤 = 动作节点 + 可选条件节点；重试 / 失败在环节级。

**两层开关** 🧭：

| 层级     | 字段                                    | 语义                                                                                                              |
| -------- | --------------------------------------- | ----------------------------------------------------------------------------------------------------------------- |
| 总开关   | `AppRuntime.master_switch`（持久化）    | 关 = 停止扫描 + 停止全部实例（会话内保留实例列表为「待运行」，重启后重建）；开 = 重新扫描，实例默认解冻并参与运行 |
| 实例开关 | `Instance.frozen`（仅运行时，不持久化） | 临时冻结：停止输入 / 执行，但不关闭窗口、不移出队列、不销毁实例；解冻后原位置继续                                 |

**有效运行条件**：
`license.can_run() && master_switch && plan.enabled && !instance.frozen && route eligible && quota available`

**三层动作**：

| 动作               | 效果                                             |
| ------------------ | ------------------------------------------------ |
| 冻结（实例开关关） | 停止输入，保留实例与队列位置，可随时解冻         |
| 停止               | 终止实例任务、退出当前轮转队列，窗口回「待运行」 |
| 加入排除名单       | 从候选列表移除，并按指纹阻止再次接管             |

**状态迁移** 🧭：

- 运行时：`Stopped → Starting → Running → Pausing → Paused → Running → Stopping → Stopped`；运行态可转 `Error`，`Error` 可回 `Stopped / Starting`。
- 实例：`Idle → Starting → Running ⇄ Frozen`；`Running → Stopping → Idle`；`Running → Abnormal → Idle / Starting`。

### 4.4 截图与识别

**管线** 🧭：抓窗口图 → 预处理（OCR 走灰度通道，模板匹配 / 颜色兜底走彩色通道）→ ROI 转客户坐标并裁剪 → 并行识别全部 ROI → 合并成 `Snapshot`。

- **节奏** 🧭：决策点批量（步骤开始 / 结束、路线切换、异常判定）+ 运行中 1–2 Hz 低频 HUD 刷新。
- **四套坐标，全部双向可逆**（独立 crate `legend-coords`，参考外部 `game-layout` 重写而非复制）：
  - **Map（地图格）**：`MapPoint {x, y}`；步骤存地图格，地图由环节 `map_name` 决定；同一环节不混录不同地图。
  - **Internal（内部逻辑像素）**：1024×768 基准；ROI 存这一层（`BaseRect {x, y, w, h: f32}`），不随人物 / 镜头移动。
  - **Client（客户区像素）**：运行时实时 `GetClientRect`；`ViewContext` 带客户区宽高。
  - **Screen（桌面像素）**：`ViewContext.origin` 为客户区左上角屏幕坐标，可为负（多屏）。
  - **换算对**：Map ↔ Internal（人物坐标 + 瓦片）、Internal ↔ Client（客户区宽高）、Client ↔ Screen（origin）、Map ↔ Client、Map ↔ Screen、Screen ↔ Map；Internal ↔ Screen 也要显式提供（组合 client）。
  - **录制**：模板 ROI 以叠层视口比例 → 1024×768 `Internal` 矩形保存；步骤点击以叠层视口比例 → `Internal` → OCR 人物坐标锚点 → `internal_to_map`，落库为 `MapPoint`。**执行**：`map_to_screen`，目标不在可视区 → 小地图 / 分段。
  - **批量识别管线** 🧭：`roi_pipeline`（整窗截图 → 按 ROI 切分 → 逐 ROI 并行识别（OCR / 模板匹配）→ `Map<ROI 标识, 原始结果>`）→ `parse`（OCR 文本 + 解析规则 → 解析字符串）→ `convert`（解析字符串 + 数据类型 → 数值 / 文本 / 布尔）。截图、切分、识别、解析、类型转换互不耦合；当前服务于配置期，运行时会复用同一管线。
  - **截图层**：`capture::capture_window` 优先走 `persistent_capture`（Windows）：每个窗口保持一个 WGC 会话，`FrameArrived` 持续把最新帧放进缓存，截图只做一次内存拷贝；首次等待首帧上限 2 秒，失败或窗口无帧时自动回退到 `xcap`，并对该窗口冷却 60 秒后重试。捕获关闭光标与边框，最小更新间隔 50 ms；窗口扫描 / 聚焦时在后台预热首个匹配窗口的会话，最多同时保持 5 个会话，超出时按最近使用时间淘汰；窗口关闭 / 会话结束时清理。`encode_region` 把像素区域放大编码为 PNG；不包含 OCR 或解析。
  - **OCR 资源层**：`ocr::OcrPool` 只负责模型初始化、引擎分配与回收（默认容量 **12**，根据 8/12/16 实测取吞吐与内存的平衡点；超出容量时等待归还）；不感知窗口、ROI、识别项或解析规则。会话后端保持纯 Rust `rusto-nn`；RTen 曾做 A/B（开启 `rusto-rs/rten`）但内存开销更高，已回退。
  - **识别处理器**：`recognition::PlayerCoordinateProcessor` 只把模板解析出的 `X:Y` 文本转换为地图格坐标；`recognition::ConfiguredItemProcessor` 只把原始文本按配置解析并转换为目标类型。两者都不做截图或 OCR。
  - **ROI**：`CaptureGeometry::roi_to_region` 把 1024×768 基准矩形映射到截图像素；`CaptureGeometry::detect` 每实例自动检测 internal + DPI + canvas_top（Q37 B，不做模板配置）。
  - **转换矩阵**：

    | From \ To | Map                                         | Internal                                  | Client                                      | Screen                                      |
    | --------- | ------------------------------------------- | ----------------------------------------- | ------------------------------------------- | ------------------------------------------- |
    | Map       | —                                           | `map_to_internal(player, target)`         | `map_to_client(player, target, client_w/h)` | `map_to_screen(ctx, target)`                |
    | Internal  | `internal_to_map(player, internal)`         | —                                         | `internal_to_client(internal, client_w/h)`  | `internal_to_screen(internal, ctx)`（新增） |
    | Client    | `client_to_map(player, client, client_w/h)` | `client_to_internal(client, client_w/h)`  | —                                           | `client_to_screen(client, origin)`          |
    | Screen    | `screen_to_map(ctx, screen)`                | `screen_to_internal(screen, ctx)`（新增） | `screen_to_client(screen, origin)`          | —                                           |

    不可见：`map_to_client` / `map_to_screen` 返回错误；`map_to_screen_visible` 返回 `Option`。反向换算统一四舍五入到格。
- **识别项** 🎯：11 项固定，必录 4 项；数据类型固定（数值 / 文本 / 布尔）；数值 / 文本仅 OCR，布尔可 OCR 或模板匹配 + 颜色兜底。
- **解析** 🎯：数值 4 种（分段 / 正则 / 第几个数字 / 整段）、文本 4 种（整段 / 正则 / 分段 / 关键词）、布尔 4 种（包含 / 等于 / 正则 / 非空）。
- **三态** 🧭：布尔结果 真 / 假 / 无法判定；无法判定按失败重试，绝不当作假。
- **识别失败兜底** 🧭：解析失败 / 布尔无法判定 → 重试 2 次（默认）→ 按项 `FailureFallback` 配置「沿用上次有效值 / 置 `Unknown`」；默认 `Unknown`，沿用上次需显式勾选；`Unknown` 触发步骤失败。不设数值有效范围：上限会随等级变化，无法预先感知。
- **模板继承** 🧭：默认模板作基准；其余模板每项可为 继承 / 覆盖 / 显式禁用；必录项未就绪不可启动。
- **识别方式与解析层级** 🧭：数据类型固定于识别项；数值 / 文本仅 OCR，布尔可选 OCR 或模板匹配；解析方式随「数据类型 + 识别方式」变化（数值 / 文本用各自 OCR 解析，布尔 OCR 用判为真条件，模板匹配用模板卡）。
- **ROI 录制与保存** 🧭：圈选只把 ROI 写入当前表单草稿，不自动落库；识别方式、解析方式与参数均以表单当前值为准，用户确认后点「保存规则」才写入方案。未选择识别方式 / 解析方式或未圈选 ROI 时不允许保存。
- **测试识别** 🧭：圈选完成后自动 OCR 当前 ROI，把原始文本填入「测试值」，再用当前解析规则解析；修改解析方式、参数或测试值都会重新解析。模板匹配项先上传模板图，测试时在 ROI 上计算相似度并结合颜色兜底判定：相似度低于阈值时扫描整个 ROI，任意像素命中目标色即判为真（旧 `min_pixel_ratio` 字段仅保留兼容），面板显示命中来源、相似度 / 颜色占比。
- **模板绑定** 🧭：环节显式绑定模板 ID，运行期不自动切换；编辑器在读取到地图名时给建议。
- **默认模板** 🧭：一项一块 1024×768 基准 ROI；内置默认模板可用 `UiRoi` 预填必录 4 项（MapName / Coordinate / AutoFarm / AutoPick）与 Revive / HpMp / AttributeText / Panel，其余由用户圈选。

### 4.5 路线轮转与行为树

- **层级**：方案 Plan → 路线 Route → 环节 Stage → 步骤 Step；环节从属路线，线内顺序固定；环节按地图划分。
- **轮转** 🎯：顺序 / 随机；路线可设生效时段；无限循环；失败重试 2 次；`Slot 覆盖` = 允许路线覆盖窗口槽位分配 🧭；AI 择优暂缓（枚举保留占位，UI 不暴露）。
- **playact** 🧭：加载方案时把模型编译成行为树——路线轮转 = 选择器 / 序列，环节 = 序列，步骤 = 动作节点 + 条件节点；playact 只执行与推进状态，不做持久化；UI 是唯一编辑入口。
- **轮次**：一轮 = 一条路线的一次执行；轮转概览显示各路线环节进度；一轮结束写事件、进入下一路线。
- **步骤录制** 🎯：步骤模型为 `coordinate` / `delayMs` / `input` 三项平级，三者至少一项。坐标为地图格；键鼠录制使用 `@tanstack/react-hotkeys` 的 `KeyStateTracker` 捕获按键按下 / 抬起，并监听鼠标左 / 中 / 右键；组合键按顺序显示为 `Ctrl + F2 + 左键`。ESC 与鼠标右键都作为普通输入记录，`InputEvent` 只保留键盘 / 鼠标事件。相邻操作间隔 ≥50 ms 汇总为步骤级 `delayMs`；「设置延迟」可给选中步骤设置延迟，「改延迟」覆盖已有值；标签支持双击移除对应项。录制条提供「取消录制」与「结束录制」，录制结束自动生成或覆盖步骤。

### 4.6 持久化、日志与检查点

- **配置** 🧭：方案按领域拆表存 SQLite（`plans` / `plan_settings` / `map_templates` / `routes` / `stages` / `steps`）；`plan_settings` 只存窗口绑定与轮转策略；识别项配置与键鼠事件作为行内小 JSON。新建方案先创建「元信息 + 默认设置 + 默认模板」空壳，不预建路线；路线 → 环节 → 步骤逐层增量保存，局部校验只检查本领域不变量，完整结构由 `can_start` 把关。启动时清理已移除的补货表与旧设置列。窗口绑定与进图路线对应设计稿的空状态；方案上限 20。应用级设置后续使用 `tauri-plugin-store`。
- **运行数据** 🧭：事件、轮次、统计后续进同一 SQLite（SeaORM 2 + sqlx-sqlite），支撑战报与保留策略；人类日志按实例滚动写 `logs/desk_XX.log`（20 MB × 7 天）。
- **检查点** 🧭：按 **`(窗口指纹, 方案 ID)`** 持久化「方案 / 路线 / 环节 / 步骤 / 轮次」；重启后重新发现同一指纹 → 从当前环节开头续跑；找不到 → 从路线起点开始；「重新开始」动作可显式清除该指纹的检查点。
- **开关持久化**：总开关持久化；实例冻结状态不持久化。
- **授权**：签名文件 + DPAPI 缓存；keygen 用 SQLite。

### 4.7 更新

- **自研管线** 🧭：检查签名清单（stable 通道）→ 弹窗列更新内容 → 后台增量包下载（断点续传 / 暂停）→ 验签 → 当前轮次结束后静默安装 → 安装前备份配置 / 环节 / 授权缓存 → 失败回滚。
- `tauri-plugin-updater` 只负责安装器与签名能力，增量与断点由自研下载器实现。🚧

### 4.8 托盘与通知

- 托盘图标主体恒为墨玉色「传」，右上角状态点变色；状态优先级：异常 > 待运行 > 运行中 > 已暂停 > 未接管。
- 右键菜单：打开工作台 / 全部开始 / 全部暂停 / 停止全部 / 设置 / 授权管理 / 关于 / 退出；未激活时除授权、关于、退出外全部置灰。
- 单击显示 / 隐藏主窗，双击打开工作台，关闭最小化到托盘；系统通知可直达对应窗口并带操作按钮。🚧
- 应用内 Toast 统一四色规范：成功 / 失败 / 警告 / 提示，左侧色条 + 圆形图标 + 标题 / 说明 + 动作 + 关闭。

### 4.9 实例隔离与故障边界

| 维度        | 隔离方式                                                                                                    |
| ----------- | ----------------------------------------------------------------------------------------------------------- |
| 运行态      | 每实例独立 `InstanceState`、`Snapshot`、`RuntimeCheckpoint`、`CancellationToken`；不共享当前步骤 / 轮转位置 |
| 执行        | 每实例一个独立任务；行为树实例、识别请求、日志上下文都按 `InstanceId` 隔离                                  |
| 故障        | 监督者捕获 panic / 错误 / 超时 → 该实例置 `Abnormal` + 退避重试；其他实例继续                               |
| 截图        | 每实例独立 WGC 会话；窗口丢失只影响该实例                                                                   |
| 识别        | 共享识别池 + 每实例有界队列；公平轮转、每实例并发上限、超时；慢实例不饿死其他                               |
| 输入        | **唯一竞争点**：前台租约串行化；无租约不得发键鼠；租约看门狗超时强制释放                                    |
| 配置        | 方案配置为共享只读快照；改动按版本原子切换；实例在步骤边界取新快照                                          |
| 日志 / 统计 | 日志带 `instanceId + fingerprint`，按实例分文件；SQLite 由单写者通道串行写入，不阻塞实例                    |
| 更新        | 等待所有实例到达轮次边界再安装；不单独重启某个实例                                                          |

**故障边界**：

- 单实例 panic / 超时 → 监督者捕获，状态 `Abnormal`，按 3 秒退避重试 N 次；超过次数只冻结该实例，不影响其他。
- 单实例 OCR 超时 / 窗口丢失 → 该实例步骤失败；其他实例继续。
- 全局依赖（识别池 / DB / 事件总线）不可用 → 运行时降级（实例置 `Abnormal` 或暂停），不静默继续。

**隔离级别** 🧭：单进程 + 每实例独立异步任务 + 监督者；崩溃靠 `catch_unwind` / 看门狗兜底。

### 4.10 服务池化

| 池                        | 作用                       | 默认规模                                          | 队列策略                                           |
| ------------------------- | -------------------------- | ------------------------------------------------- | -------------------------------------------------- |
| Capture / Preprocess Pool | 抓帧、灰度、缩放、ROI 裁剪 | `min(4, cores/2)`                                 | 每实例深度 1，合并最新帧；决策点请求不丢           |
| OCR Pool                  | 数值 / 文本 / 布尔 OCR     | `min(4, max(1, cores/2))`，每 worker 独立模型会话 | 决策点高优先级；HUD 低优先级可合并；每实例在途上限 |
| Template Pool             | 模板匹配 + 颜色兜底        | `min(8, cores)`                                   | 同上；颜色兜底可内联                               |
| IO                        | 日志 / SQLite              | 单写者任务 + 每实例文件 appender                  | 有界通道；慢磁盘不阻塞实例                         |

**调度**：

- 决策点请求（步骤开始 / 结束、异常判定）高优先级，不丢弃，带超时；
- HUD 请求低优先级，只保留最新帧，池饱和时直接丢弃；
- 实例间公平轮转（round-robin），每实例在途请求上限，防止一个实例刷满池；
- 超时 → 识别结果 `Unknown`，按 Q24 兜底策略处理。

**故障隔离**：

- worker panic → 监督者重启该 worker，请求重试或 `Unknown`；池继续服务其他实例；
- 模型初始化失败 → Runtime 进入 `Error` / 降级，不静默返回假结果；
- 队列溢出 → 只影响低优先级 HUD，决策点请求等待或超时。

---

## 5. 数据模型对照（设计稿 ↔ `plan/` 模块）

| 设计稿概念    | `plan/` 现状                                                                                                                                                                                                                                                                                             | 差距 / 决策                                                                                        |
| ------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------- |
| 方案库（≤20） | `PlanLibrary` 1572；add / rename / duplicate / remove                                                                                                                                                                                                                                                    | ✅                                                                                                 |
| 方案          | `Plan`：id / name / enabled / created_at / updated_at / window_binding / map_templates / route_plan                                                                                                                                                                                                      | ✅                                                                                                 |
| 窗口绑定      | `WindowBinding` 770：match_rules / excluded_window_fingerprints / scan_interval_seconds / game_root                                                                                                                                                                                                      | ✅；扫描 / 分配运行时 🚧                                                                           |
| 匹配规则      | `MatchRules` 795、`RuleGroup` 683、`MatchCondition` 695、`MatchField` 707、`MatchOperator` 727、`SecondaryCheck` 739                                                                                                                                                                                     | ✅；冲突优先级 🧭 方案顺序优先                                                                     |
| 地图模板      | `MapTemplate`：id / name / is_default / recognition_items / disabled_items                                                                                                                                                                                                                               | ✅ 三态（继承 / 覆盖 / 禁用）已建                                                                  |
| 识别项        | `RecognitionItemId` 230：11 项，必录 4（341）                                                                                                                                                                                                                                                            | ✅                                                                                                 |
| 识别配置      | `RecognitionConfig`：Number / Text / Boolean；`RecognitionItemConfig.fallback: FailureFallback`（2 次重试 + 耗尽策略）                                                                                                                                                                                   | ✅ 默认 `Unknown`，沿用上次需显式勾选                                                              |
| ROI           | `Rect` 204：窗口像素 x / y / w / h                                                                                                                                                                                                                                                                       | 🚧 改为 1024×768 基准矩形（`BaseRect`，f32），运行时用 `CaptureGeometry::roi_to_region` 转截图像素 |
| 解析规则      | `NumberParseRule` 458、`TextParseRule` 500、`BooleanParseRule` 542；JSON 用 camelCase，兼容旧 snake_case                                                                                                                                                                                                 | ✅；识别失败兜底见 `FailureFallback`（Q24 / Q39）                                                  |
| 模板匹配      | `TemplateMatch` 565 + `ColorFallback` 576                                                                                                                                                                                                                                                                | ✅ 模板上传 / 匹配 / 颜色兜底；运行时布尔三态 🚧                                                   |
| 路线          | `Route` 842：id / name / enabled / time_window / stages                                                                                                                                                                                                                                                  | ✅                                                                                                 |
| 轮转          | `RoutePlan` 858 + `RotationStrategy` 817：mode / loop_forever / retries / allow_slot_override                                                                                                                                                                                                            | ✅；AI 枚举保留占位，顺序 / 随机 🧭                                                                |
| 环节          | `Stage` 886：id / name / kind / map_name / template_id / steps                                                                                                                                                                                                                                           | ✅；环节按地图划分 🧭                                                                              |
| 步骤          | `Step`：id / name / coordinate / delay_ms / input                                                                                                                                                                                                                                                        | ✅；坐标语义改世界地图格 🚧；Step 不承载条件                                                       |
| 坐标          | `Point` 925：窗口像素                                                                                                                                                                                                                                                                                    | 🚧 改为 `MapPoint {x, y}`；`CoordinateMapper` 四套坐标双向转换；地图由环节 `map_name` 决定         |
| 运行态        | ✅ `runtime/`：`AppRuntime` / `RuntimeState` / `InstanceState` / `Instance` / `RuntimeCheckpoint` / `CheckpointKey` / `RuntimeStatus` / `BooleanOutcome` / `ForegroundLease` / `LeaseWatchdog` / `RecognitionResult` / `RecognitionHistory` / `Snapshot` / `RuntimeEvent` / `EventBuffer` / `EventLevel` | 🚧 扫描与执行接入                                                                                  |

### 运行态类型（目标）

```rust
struct AppRuntime {
    master_switch: bool,          // 总开关：服务级，持久化
    state: RuntimeState,          // Stopped/Starting/Running/Pausing/Paused/Stopping/Error
    instances: InstanceRegistry,  // 运行时集合，每次启动重新扫描
    scheduler: ForegroundScheduler,
    scanner: WindowScanner,
    capture: CaptureService,      // 每窗口 WGC 会话 + 预处理池
    ocr: OcrPool,                 // N 个 worker，各持模型会话
    template: TemplatePool,       // M 个 worker
    plans: Arc<RwLock<PlanLibrary>>,
    checkpoint: CheckpointStore,
    license: LicenseGate,
    update: UpdateCoordinator,
    events: broadcast::Sender<RuntimeEvent>,
}

struct Instance {
    id: InstanceId,               // 运行时 ID，不跨启动
    fingerprint: String,          // 进程路径 + 窗口类名 + 区服/账号
    plan_id: PlanId,
    frozen: bool,                 // 实例开关：临时冻结，不持久化
    state: InstanceState,         // Idle/Starting/Running/Frozen/Stopping/Abnormal
    progress: RuntimeCheckpoint,  // (fingerprint, planId) 会话内进度
    cancel: CancellationToken,
}

struct RuntimeCheckpoint {
    plan_id: PlanId,
    route_id: RouteId,
    stage_id: StageId,
    step_index: u32,
    round: u32,
    saved_at: i64,
}

struct RuntimeStatus {            // 给 UI 的可序列化快照
    master_switch: bool,
    state: RuntimeState,
    instances: Vec<InstanceStatus>, // 运行态 + 授权覆盖（只读/锁定）
    license: LicenseStatus,
    update: UpdateStatus,
}
```

---

## 6. 模块清单（现状 → 待建）

| 模块                          | 现状                                                                                          | 目标                                              |
| ----------------------------- | --------------------------------------------------------------------------------------------- | ------------------------------------------------- |
| `shotspace/frontend`          | ✅ 23 个设计界面 + 弹窗/反馈/托盘/品牌（Chakra UI）；方案库与地图模板走真实命令               | 工作台 / 授权接真实命令                           |
| `shotspace/host` 命令层       | ✅ 方案 CRUD（`commands/plan/` 多文件）+ 临时窗口扫描 / 圈选聚焦 / 步骤坐标换算 + 托盘命令    | 运行控制、授权、更新                              |
| `plan/`                       | ✅ 域模型 + 53 测试（含模板三态 / 识别失败兜底 / 解析规则 / 类型转换 / ID 唯一性 / 组内逻辑） | 补坐标语义                                        |
| 运行态模型 `runtime/`         | ✅ 已建（状态机 / 检查点 / 实例 / 快照 / 租约 / 事件流 / 每实例识别历史；37 tests）           | 扫描与识别 / 执行接入                             |
| 方案存储 `db.rs`              | ✅ 按领域拆表（7 张实体表）+ 空壳创建 + 逐层局部保存（无 DDL / 原始 SQL）+ 20 测试            | 设置 / 运行数据 / 日志                            |
| 坐标层 `crates/legend-coords` | ✅ 已建（参考 `host_src/game-layout` 重写；32 tests）                                         | 四套坐标双向转换 + `CaptureGeometry` + `UiRoi`    |
| 窗口扫描 / 匹配               | ✅ 方案页临时扫描（Win32 枚举 + 规则引擎 + 指纹；不改动 `runtime/`）                          | 运行时扫描 / 自动接管                             |
| 截图                          | 🟡 持久 WGC 会话 + 扫描/聚焦预热 + `xcap` 兜底；会话上限 5 个（LRU）                          | 运行时按实例管理捕获生命周期                      |
| 识别                          | 🟡 OCR 引擎池 + 纯文本处理器（原始文本 → 解析字符串 → 目标类型）                              | 运行时 11 项识别 + 模板匹配 + 颜色兜底 + 并行 ROI |
| 调度                          | 🚧                                                                                            | 前台租约 + 队列 + 看门狗                          |
| 执行                          | 🚧 `playact` 依赖已声明                                                                       | 行为树编译 / 执行 + 键鼠注入                      |
| 叠加层                        | 🚧 `winit` 依赖已声明                                                                         | 透明置顶圈选 / 十字标                             |
| 存储                          | 🟡 方案按领域拆表持久化（SeaORM 2 + sqlx-sqlite；空壳创建 + 逐层局部保存）                    | 设置 / 运行数据 / 滚动日志                        |
| 授权客户端                    | 🚧                                                                                            | `license-core` Ed25519 验签                       |
| keygen                        | ✅ SeaORM 2 + sqlx-sqlite + 命令 + 前端                                                       | 签发 / 验签换 Ed25519                             |
| 更新                          | 🚧                                                                                            | 自研增量 + 断点 + 轮末安装                        |
| 托盘                          | ✅ `tray.rs` + 菜单窗口 + 状态同步                                                            | 系统通知                                          |

---

## 7. 关键数据流

1. **启动**：加载 profile / 授权 → 验签 → 未激活页或工作台 → 启动托盘；总开关按上次持久化状态恢复。
2. **扫描**：枚举窗口 → 规则匹配 + 二次确认 → 按方案顺序分配 → 生成 / 更新实例。
3. **单步执行**：申请前台租约 → 抓帧 / 识别快照 → 行为树节点判定 → 执行坐标 / 键鼠 → 校验条件 → 释放租约 → 写事件。
4. **轮转**：路线完成 → 结算 → 按顺序 / 随机选下一路线 → 写检查点。
5. **识别**：`Snapshot` 合并 → 数值 / 文本 / 布尔结果 → 模板继承解析 → 条件判定 / 失败兜底。
6. **更新**：清单 → 弹窗 → 后台下载 → 验签 → 轮末安装 → 备份 / 回滚。

---

## 8. 风险与待验证

- **前台切换可靠性**：`SetForegroundWindow` 限制、DirectInput / raw input、客户端反自动化；需要最小原型验证。
- **地图格坐标投影**：classic 锚点 (485,270)、瓦片 48×32；`map_to_internal` 映射的是「锚点 + 瓦片」（≈格子右下角），点击目标语义需实测；跨屏 / 不可见时走小地图或分段。
- **ROI 基准与自动检测**：ROI 存 1024×768 基准；每实例用 `CaptureGeometry::detect` 自动推断 internal / DPI / canvas_top（Q37 B，不做模板配置）。1366×768 会回退到 1280×720（scale≈1.067），需用真截图验证；客户区非等比拉伸时 ROI 与点击的缩放规则可能不一致。
- **OCR 性能与内存**：单窗口实测已覆盖（9 个 OCR 项：生产管线 82.4–90.4 ms、稳态约 166–168 MB、峰值 270–272 MB；11 项全 OCR 压测约 183–185 MB / 306–309 MB）。截图 1.3–1.6 ms，9 项端到端约 84–92 ms，缓存命中约 2.5–3 ms。RTen 快约 10–20% 但多占约 90 MB，已回退。9 路并发初始化仍有瞬时峰值，后续可考虑串行建池。5 实例 × 11 项同时识别时，OCR 池共享但有界（容量 12），仍需验证租约轮转下的尾延迟；多窗口持久捕获会为每个会话增加一帧缓冲与 D3D 资源，当前已限制为 5 个会话并按 LRU 淘汰，运行时仍需按实例管理生命周期。
- **增量更新**：差分包生成、断点续传、回滚原子性、签名密钥管理。
- **授权迁移**：HMAC → Ed25519 的序列号 / 许可证格式与存量兼容。
- **playact 边界**：模型编译到行为树的映射稳定性、宏 / schema 版本。
- **离线吊销**：无法实时生效，需在产品文案中明确。
- **测试约束**：`plan/` 现有 49 个测试是当前规格；坐标语义、三态、兜底等改动会触及既有测试，必须按 TDD 先加新测试，改旧测试需用户明确批准。
- **阻塞点**：OCR / 截图 / 输入等待必须全部异步化并池化，不能在实例任务里同步阻塞。

---

## 9. 决策记录（Q1–Q42）

| 编号 | 决策                                                                                                                                        |
| ---- | ------------------------------------------------------------------------------------------------------------------------------------------- |
| Q1   | 代码 = 现状、V2 设计 = 目标；本轮只做架构理解，不改代码                                                                                     |
| Q2   | 范围 = 传奇助手 + keygen；keygen 只到授权接口边界                                                                                           |
| Q3   | 以 V2 主页面为准；无安装 / 欢迎 / 环境检测；备选页作废                                                                                      |
| Q4   | 产出产品 + 模块级架构地图，本轮不改代码                                                                                                     |
| Q5   | 前台切换：逻辑并发 + 前台时分复用                                                                                                           |
| Q6   | 抓窗口图 → 预处理 → 并行 ROI 识别 → 合并快照                                                                                                |
| Q7   | 步骤 = 录制动作 + 可选校验条件；后续接 playact（Q41 修订：Step 不承载条件）                                                                 |
| Q8   | Ed25519 非对称授权；HMAC 仅开发占位                                                                                                         |
| Q9   | AI 自动择优暂缓；枚举保留、UI 不暴露                                                                                                        |
| Q10  | 步骤级前台租约 + 上限 / 看门狗 + 异常插队                                                                                                   |
| Q11  | 方案模型编译为 playact 行为树；UI 唯一编辑入口                                                                                              |
| Q12  | 决策点批量识别 + 1–2 Hz HUD                                                                                                                 |
| Q13  | 配置 JSON + 运行数据 SQLite + 滚动日志 + 签名授权文件                                                                                       |
| Q14  | 实例↔方案冲突：方案顺序优先 + 手动覆盖 + 指纹记忆                                                                                           |
| Q15  | 模板三态（继承 / 覆盖 / 禁用）+ 布尔三态                                                                                                    |
| Q16  | 环节显式绑定模板；运行期不自动切换                                                                                                          |
| Q17  | Slot 覆盖 = 路线可覆盖窗口槽位分配                                                                                                          |
| Q18  | 轻量检查点续跑（后由 Q33 细化为按指纹 + 方案）                                                                                              |
| Q19  | 自研更新管线：增量 + 断点 + 轮末安装 + 回滚                                                                                                 |
| Q20  | keygen 本地 SQLite 工具，无服务端                                                                                                           |
| Q21  | 设计稿坐标数值仅占位；录制使用地图格坐标（后由 Q25–Q28 细化）                                                                               |
| Q22  | 单主窗口 + 独立录制叠加层                                                                                                                   |
| Q23  | 固定双通道预处理（OCR 灰度 / 模板与颜色彩色）                                                                                               |
| Q24  | 越界 / 解析失败：重试 → 按项「沿用上次 / Unknown」，默认 Unknown（越界部分由 Q39 修订）                                                     |
| Q25  | ROI 不用世界地图格；最终采用参考渲染坐标（Q28）                                                                                             |
| Q26  | 步骤地图格坐标：人物坐标 + 瓦片偏移录制；执行时按人物坐标 + 镜头 / 瓦片投影换算                                                             |
| Q27  | 步骤 `{x, y}`，地图由环节决定；同一环节不混录不同地图                                                                                       |
| Q28  | ROI = 参考渲染坐标（含 UI，不随人物移动），转客户像素后裁剪                                                                                 |
| Q29  | 总开关 = 服务级：关 = 停止扫描 + 停止全部实例；托盘暂停 / 停止只作用于实例                                                                  |
| Q30  | 七态生命周期；首次启动默认关，记住上次状态；授权有效且有启用方案才自动恢复                                                                  |
| Q31  | 暂停 = 安全点冻结；停止 = 终止任务、回「待运行」；绑定与配置保留                                                                            |
| Q32  | 总开关持久化；实例开关临时冻结、不持久化、不关闭、不移出队列                                                                                |
| Q33  | 检查点按 `(窗口指纹, 方案 ID)`；找不到就从头开始；可显式「重新开始」                                                                        |
| Q34  | 单进程 + 每实例异步任务 + 监督者；实例隔离，输入租约是唯一竞争点                                                                            |
| Q35  | 分池（截图 / 预处理、OCR、模板匹配）+ 有界队列 + 公平轮转                                                                                   |
| Q36  | 坐标层重写为独立 crate `legend-coords`（参考外部 `game-layout`，不直接复制）；四套坐标必须全部双向可逆                                      |
| Q37  | 登录器分辨率 / 几何每实例自动检测（`CaptureGeometry::detect`），不做模板配置                                                                |
| Q38  | ROI 一项一块（1024×768 基准）；默认模板可用 `UiRoi` 预填必录 4 项与 Revive / HpMp / AttributeText / Panel，其余用户录                       |
| Q39  | 移除数值有效范围 `valid_range`：上限随等级变化，无法预先感知；兜底只针对解析 / 识别失败                                                     |
| Q40  | 识别失败默认重试 2 次；耗尽后默认 `Unknown`，沿用上次需显式勾选；布尔「无法判定」视为失败                                                   |
| Q41  | `Step` 只录制坐标与键鼠，不承载前置 / 后置条件；条件判定由运行态 / 行为树用识别项表达，不进入方案模型                                       |
| Q42  | 存储统一用 SeaORM 2 + sqlx-sqlite；keygen 同步迁移；实体优先 schema-sync（不写 DDL / 原始 SQL）；DB 连接共用；方案按领域拆表，避免整包 JSON |

---

## 10. 下一步

按 TDD 顺序：

1. ✅ **坐标 crate**：`crates/legend-coords`（参考外部 `game-layout` 重写）；`MapPoint` / `InternalPoint` / `ClientPoint` / `ScreenPoint` 四套类型 + 全双向 `CoordinateMapper`；`CaptureGeometry` 自动检测；`BaseRect` 1024×768 基准 + `roi_to_region`；已有 35 个测试（roundtrip / DPI / 多屏 origin / serde）。
2. ✅ **模板三态 + 布尔三态 + 识别失败兜底**：`TemplateItemState` / `disabled_items` / `BooleanOutcome` / `FailureFallback` / `RecognitionHistory` 已建；覆盖默认 `Unknown`、显式沿用上次、无法判定不算有效值、实例隔离。
3. ~~**步骤条件**~~（取消）：`Step` 只录制坐标与键鼠；条件判定后续在运行态 / 行为树层用识别项实现，不进入方案模型。
4. ✅ **运行态类型与管理器**：`RuntimeState` / `InstanceState` / `Instance` / `RuntimeCheckpoint` / `CheckpointKey` / `RuntimeStatus` / `AppRuntime`（总开关 / 生命周期 / 实例集合）/ `ForegroundLease` / `LeaseWatchdog` / `RecognitionResult` / `Snapshot` / `RuntimeEvent` / `EventBuffer` 已建；扫描与执行接入待建。
5. 🟡 **Tauri 命令 + 持久化**：✅ 方案按领域拆表写入 SQLite；`create_plan` 创建空壳，元信息 / 窗口绑定 / 轮转 / 模板 / 路线 / 环节 / 步骤均支持局部保存（含逐步添加步骤）；覆盖往返、顺序、上限、重名、校验、空状态、局部更新与旧库清理测试；后续补应用级设置（`tauri-plugin-store`）、运行数据与滚动日志。
6. ✅ **前端接入方案持久化**：方案库、窗口绑定 / 匹配规则、地图模板、进图路线 / 环节 / 步骤均走 Tauri 命令；购买物品与其他设置的数据模型、页签与命令均已移除。空状态与局部保存已接通，运行态与授权页仍保留演示数据。
7. **调度 / 截图 / 识别接口**：先定义可 mock 的 trait，再写租约与管线的单元测试。
8. **playact 编译器**：模型 → 行为树的映射测试。

`plan/` 与 `runtime/` 现有测试是当前规格；改旧测试需用户明确批准。
