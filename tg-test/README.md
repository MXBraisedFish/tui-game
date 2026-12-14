# TUI GAME 人工验收工具包

配套 [39 项人工验收单](manual.md)、[结果记录表](results.csv)、[中英文文案对照](copy.md)。本目录可以整包移走。不要把整个工具包放到程序的 scripts 中。测试工具和样本不进入发行目录。

## 先跑干净构建

在 PowerShell 中切换到本工具包目录。以下命令从 E:\Code\tg-test 读取四项发行内容，只向新的同级目录复制。已有目标会被拒绝。可以追加 -Source 指向另一份构建。测试前可以暂时关闭其他 tg 窗口，便于判断输入法、音频和进程归属。

```powershell
Set-Location E:\Code\tui-game\tg-test
.\New-QA.ps1 -Case clean -Destination E:\Code\qa-clean
& E:\Code\qa-clean\tg.exe
```

1. 启动前确认只有 tg.exe、assets、scripts、system，无 data。首次启动检查语言选择、终端检查、进入首页与创建 data。无 FFmpeg 时检查本次启动日志，确认不阻塞使用。若 PATH 有 FFmpeg，移走 system 中的工具不能模拟完全缺失。
2. 先试官方俄罗斯方块、关于页、设置、正常退出。重启确认不重复初始化，查看存档和设置文件是否被意外改写。还应在无开发环境设备原样复制这四项测试，不需要带 Python 或 Cargo。
3. 后续全部用新副本测试。clean 不写测试标记。所有非 clean 副本额外带 .qa-copy 标记，供维护脚本检查目标，勿手动伪造。用完退出应用，确认目标目录后自行丢弃副本。复测时换一个新的目录名即可。

## 创建带测试内容的副本

```powershell
.\New-QA.ps1 -Case all -Destination E:\Code\qa-all
& E:\Code\qa-all\tg.exe
```

先到设置中的模组管理启用 QA Lab 和两个 QA Saver，确认屏保列表已加入 A、B 并选择顺序模式。Mod 的默认启用状态受本机设置影响。游戏在开始游戏列表中显示为 QA 实验室或 QA Lab。不要通过直接修改原版官方包的方式启用。

|Case|实际内容|对应验收编号|
|---|---|---|
|clean|只复制四项发行内容，可复测首次启动|01–06、16–20、35–39|
|all|1 个续玩游戏、2 个屏保、1 份截图、3 份录像和 2 个 WAV|01–12、13–26、28–36、38–39|
|bad|all 加截断的显示配置、两类媒体各一份坏 JSON 和一份错误格式版本|02–04、24–26、38|
|fault|实验室、屏保和额外故障游戏 QA game 001|17、28|
|packs1、packs100、packs500|分别增加 1、100、500 个游戏 Mod，另外各带 20 个屏保 Mod，官方包另计|11–12、33、36|
|stress|1000 个截图、100 个无声录像、1000 个带中文空格路径的小文件|04–06、24、33、39|

每个 Case 独立运行，例如下方命令。不要把 bad 或 fault 合并到其他测试数据中。

```powershell
.\New-QA.ps1 -Case bad -Destination E:\Code\qa-bad
.\New-QA.ps1 -Case fault -Destination E:\Code\qa-fault
.\New-QA.ps1 -Case packs1 -Destination E:\Code\qa-p1
.\New-QA.ps1 -Case packs100 -Destination E:\Code\qa-p100
.\New-QA.ps1 -Case packs500 -Destination E:\Code\qa-p500
.\New-QA.ps1 -Case stress -Destination E:\Code\qa-stress
```

不方便运行脚本时，手动复制四项干净内容到一个新目录。all 将 overlay 内的 data 整体放在 tg.exe 旁，其他场景只解压 cases 内对应 ZIP 到 tg.exe 旁。手动副本不带标记，不能运行下方写入助手。跨时区验收建议使用当地 Python 运行 qa.py all，音频独占判断依赖本地时间生成的文件名。

## QA Lab 按键与读数

至少使用 64×20 可绘制区域，建议终端 110×40，100² 效果及 128² 网格另需相应可视高度。按键失效先退出输入框焦点，检查自定义绑定。右上 B 是角标，非按钮。

|键或位置|如何测试|核验点|
|---|---|---|
|N、S、Q|N 按四次到 level 5，按 S，稍等，再 Q 离开。回首页继续并重启复测。|REQUEST 只代表请求，成功以 RESTORED 5 和磁盘存档为准。嵌套干扰值 999 不应出现。|
|U / UF / R|分别是 Update、UpdateFrame、Render 累计次数。打开截图等待 10 秒再关闭，查看箭头前后数值。|允许调度边界少量差异。隐藏时 U、UF 增长，R 不应持续增加。Overlay 进出和 Focus 失得分别计数，嵌套遮挡不要重复通知。|
|F、B|F 循环切 240、无限、1、30、60。B 启动 100 次切换，每 60 次固定更新切一次，等待 left 为 0。|显示为目标值，实际显示还受玩家上限影响。不要把目标值当实测帧率。|
|P 和左侧绿色区域|在绿色区域内外按下、拖动、释放、滚轮，按 P 重做。|P 同步切换切片和上层 hitbox 的穿透。观察原生鼠标和响应区域累计数、最后一个 hitbox 及相对坐标。上层左边被裁掉两列，首个可见格相对 x 为 2，穿透时最后事件可能来自下层。|
|右侧 Row、Drag|先滚 Row，再滚内部 Drag，拖动途中缩放或退出。|嵌套滚动与裁剪一致，离开后不残留捕获。|
|IME 行|点击输入中文、组合音标和 Emoji，切到其他窗口再返回，按 Enter 或点击其他区域。|检查原生输入法、焦点、组合字及恢复。|
|E、M|E 循环 0、8、16、32、64、100。M 切换原样、绿色、右移一格、部分移出左边界。|从小区域开始，先回到模式 0 再扩区。模式 3 会主动隐藏效果区域内 y≥8 的内容。大面积若超限，保留日志并重新进入。|
|G|切换 128×128 移动字符网格，再按一次返回。|用于压力、裁剪和录像观察，无法复现真实扫雷连锁逻辑。|
|A/B/C/D、移动条|截取四角、缩放、录制、暂停和恢复。|核对冻结画面、位置、计数和导出。四角标记固定在 64×20 的测试矩形，不随整个终端移动。|

屏保 A 为绿色 30 FPS，B 为黄色 60 FPS。两者显示 U、UF、R 和 overlay 次数。在屏保播放期间叠加截图，观察退出后的读数。简单压力游戏显示自身 ID，Q 退出。fault 中只对 QA game 001 按 Q 会故意执行高指令量循环，观察会话异常、日志及宿主恢复，不要用它测试正常退出。

## 与验收单一起使用

- 01–06 在 all 完成进度与录像后，再从独立副本做清理。bad 启动前先对 data/profiles/display_settings.json 计算哈希，启动退出后复核。恢复可从相同版本 clean 退出后的有效配置中复制。权限失败另用限制写入的测试账户。ZIP、Tar、TarGz 应分别解包核对。
- 07–12 先完成 level 5 续玩，再停用、移出、恢复测试包并重进。两屏保改变顺序，观察实际播放。packs500 在筛选结果第二页切换排序，外部移动选中包到副本外再移回，核对焦点及启动 ID。
- 13–17 对照上表的计数和按键，结合屏保、截图、失焦与故障包。覆盖后游戏本身可能主动暂停，QA Lab 不主动暂停。
- 18–26 先在 all 打开截图和录像列表。QA_000、QA_001 共享音频，QA_002 独占音频。每段 3 秒，静态编号画面，每秒开始有约 0.25 秒轻音。先改名并播放，再删共享组其中一项，另一项仍可用。最后删独占项核对音频。bad 中另有坏邻居，可检查音频保留提示。需要真实运动和音画同步时录制 QA Lab 或官方游戏。
- 27–34 使用 G、E、M、P、输入框和混排名称。真实扫雷固定种子对照需补原包。混排文件名应完整显示或按字素簇省略。
- 35–39 在 clean 反复进入关于页，试旧播放器快捷键并 Esc 返回。中英各走一轮设置树和异常提示，对照 copy.md。长时、真实平台、权限、GPU 和音频另记到 results.csv。

## 动态更新和数据对照

以下命令需要 Python 3.10 或以上，只使用标准库。在第二个 PowerShell 窗口中执行。仅针对 New-QA 创建的非 clean 测试副本，不要在这些目录中放真实数据。hot 和 repair 会改写 QA Lab 的测试文件。

```powershell
python -X utf8 .\qa.py hash E:\Code\qa-all > before.txt
python -X utf8 .\qa.py hot E:\Code\qa-all
python -X utf8 .\qa.py broken E:\Code\qa-all
python -X utf8 .\qa.py repair E:\Code\qa-all
python -X utf8 .\qa.py hash E:\Code\qa-all > after.txt
Compare-Object (Get-Content before.txt) (Get-Content after.txt)
python -X utf8 .\qa.py churn E:\Code\qa-stress
```

1. hot 连续更新 100 轮中英文名称、文本图标、描述和按键。等列表稳定后应出现 QA HOT 100，图标内容为 100，默认前进键变为 J。用户自定义绑定可能优先。请观察后再执行下一条。
2. broken 故意截断测试包清单。等待刷新，确认原存档未丢，再执行 repair 恢复测试包，默认键恢复 N。repair 同时重建两份测试屏保。
3. hash 对 data 内每个文件计算 SHA-256。建议应用退出后执行，排除正常变化的日志。若使用已手动复制的副本，改用 PowerShell 的 Get-FileHash。
4. churn 只用于新建的 stress。打开媒体列表时执行，约十秒内替换两类 LIVE_now.json 各 100 次并增删临时条目。结束后应只各多一个 LIVE_now，内容分别对应 0099 和 099。重测请换新副本，不要手工改动运行中的 LIVE 文件。

## 监控与开发复核

```powershell
Get-Process tg | Select-Object Id,Path
.\Monitor.ps1 -ProcessId 1234 -Seconds 300 -Samples 25
```

用真实 PID 替换 1234。脚本只读取该进程，每 5 分钟一次，25 个点覆盖 2 小时。30 分钟和 60 分钟分别使用 7 和 13 个采样点。CSV 写入本工具包目录。CPU 为累计秒数，磁盘为所在卷剩余字节。队列深度、退出耗时和音画同步需结合日志及人工记录。

- qa.py 也能生成副本，例如 `python -X utf8 qa.py lab E:\Code\qa-lab` 仅安装游戏和屏保。media 与 all 包含相同基础样本。bundle.py 从 templates 和生成函数重新生成 overlay 与 cases 压缩包，日常人工测试无需执行。
- Check-Workspace.ps1 用于开发机的 Rust 格式、构建、测试与 Clippy，追加 -Smoke 逐包执行独立入口。需在仓库原位置运行，使用现有构建缓存，输出 checks 时间目录。剪贴板冒烟会暂写并恢复文本，执行前请自行保存重要剪贴板内容。默认忽略项需按 PLAN 另跑。
- verify.ps1 与 verify.rs 供本机 Windows GNU 开发环境复核，依赖已经完成的 cargo build --workspace --locked 和本机 Cargo 缓存。检查测试包入口、Lua 会话、续玩载荷、画布回放和媒体读取。validation.log 为本次结果。全量扫描压力包，脚本会话抽取每类前三个。未模拟真实键盘、音频设备和整机长跑。
- results.csv 已预填全部 39 项。建议先复制到工具包之外，再记录实际结果，以免清理临时目录时遗失记录。

## 仍需人工补充

原始扫雷 Mod、需要逐帧比对的实际录像和对应参考画面、可信来源的 FFmpeg 可执行程序及目标 GPU/驱动、受限账户、真实终端和各操作系统。附带的合成 WAV 可以验证共享引用与基础音轨，无法代替麦克风、真实采集和音画同步验收。
