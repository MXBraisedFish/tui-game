# 六批系统文案变更对照

对比 dev 历史点 `e18afb8d` 与第六批工作区。按 JSON 键和值统计，忽略空行、缩进和逗号。保留富文本标签，换行按实际显示分行。

首页「关于」入口保留。已移除页面内硬编码的音频系统测试播放器、测试资源路径、状态、音量、循环、播放按钮、快捷键提示及音频对象失效提示。没有新增占位文字。原有 home.countinue 和 build_pack.build.faild 仍保留。命令资源未接入运行菜单。

## zh_cn / runtime

新增 12 条，修改 8 条，删除 0 条

|类型|文件|键|原文|现文|
|---|---|---|---|---|
|新增|clear_warning.json |clear_warning.busy|—|正在使用相关数据，请等待任务完成或停止录制后重试。|
|新增|clear_warning.json |clear_warning.clear_failed|—|清理未完成，部分内容可能已删除，请检查目标目录。|
|修改|clear_warning.json |clear_warning.description.cache|f%cache/目录存储全部已加载的资源缓存数据。<br>重置后以上内容均会被删除，程序会自动创建缺失的文件和目录，但历史缓存资源将全部丢失。<br>如果您确实需要清理，建议通过&lt;fg:bright_blue&gt;[设置 -&gt; 存储管理 -&gt; 导出数据]&lt;/fg&gt;进行数据备份。<br>&lt;fg:red&gt;该操作不可撤回！&lt;/fg&gt;|f%删除缓存以及截图和录像列表的源记录。保留已导出成品。<br>&lt;fg:red&gt;该操作不可撤回！&lt;/fg&gt;|
|修改|clear_warning.json |clear_warning.description.data|f%data/目录存储全部核心数据，包括缓存、模组、配置、日志等内容。<br>重置后以上内容均会被删除，程序会自动创建缺失的文件和目录，但历史数据、个性化配置等将全部丢失。<br>如果您确实需要清理，建议通过&lt;fg:bright_blue&gt;[设置 -&gt; 存储管理 -&gt; 导出数据]&lt;/fg&gt;进行数据备份。<br>&lt;fg:red&gt;该操作不可撤回！&lt;/fg&gt;|f%删除全部 data 数据，包括存档、最佳成绩、设置、模组、日志、截图和录像源记录及成品。<br>&lt;fg:red&gt;该操作不可撤回！&lt;/fg&gt;|
|修改|clear_warning.json |clear_warning.description.profile|f%profile/目录存储全部配置文件。<br>重置后以上内容均会被删除，程序会自动创建缺失的文件和目录，但历史配置与个性化设置将全部丢失。<br>如果您确实需要清理，建议通过&lt;fg:bright_blue&gt;[设置 -&gt; 存储管理 -&gt; 导出数据]&lt;/fg&gt;进行数据备份。<br>&lt;fg:red&gt;该操作不可撤回！&lt;/fg&gt;|f%删除所有设置、按键、续玩存档和最佳成绩。<br>&lt;fg:red&gt;该操作不可撤回！&lt;/fg&gt;|
|修改|clear_warning.json |clear_warning.description.recording|f%recording/目录存储全部录屏文件。<br>重置后以上内容均会被删除，程序会自动创建缺失的文件和目录，但历史录屏将全部丢失。<br>如果您确实需要清理，建议通过&lt;fg:bright_blue&gt;[设置 -&gt; 存储管理 -&gt; 导出数据]&lt;/fg&gt;进行数据备份。<br>&lt;fg:red&gt;该操作不可撤回！&lt;/fg&gt;|f%仅删除录像成品，保留缓存中的列表源记录。<br>&lt;fg:red&gt;该操作不可撤回！&lt;/fg&gt;|
|修改|clear_warning.json |clear_warning.description.screenshot|f%screenshot/目录存储全部截屏文件。<br>重置后以上内容均会被删除，程序会自动创建缺失的文件和目录，但历史截屏将全部丢失。<br>如果您确实需要清理，建议通过&lt;fg:bright_blue&gt;[设置 -&gt; 存储管理 -&gt; 导出数据]&lt;/fg&gt;进行数据备份。<br>&lt;fg:red&gt;该操作不可撤回！&lt;/fg&gt;|f%仅删除截图成品，保留缓存中的列表源记录。<br>&lt;fg:red&gt;该操作不可撤回！&lt;/fg&gt;|
|新增|clear_warning.json |clear_warning.export_failed|—|导出失败，请检查文件名、目标路径和写入权限。|
|新增|clear_warning.json |clear_warning.save_failed|—|保存失败，请检查文件权限或恢复损坏的配置后重试。|
|修改|display_settings.json |display_settings.logo.random|LOGO 展示|LOGO 展示（下次启动）|
|新增|home.json |home.continue_broken|—|模组包「{value:mod_id}」无法加载或不支持续玩<br>存档已保留|
|新增|home.json |home.continue_disabled|—|模组包「{value:mod_id}」已停用<br>暂时无法继续游戏，存档已保留|
|新增|home.json |home.continue_missing|—|无法找到模组包「{value:mod_id}」<br>暂时无法继续游戏，存档已保留|
|新增|home.json |home.continue_scan_failed|—|包扫描失败，保留上次结果并自动重试。|
|修改|recording_settings.json |recording_settings.auto_recording.host|启动程序|下次启动程序|
|修改|recording_settings.json |recording_settings.recording_fps|录制帧率|录制帧率（下次录制）|
|新增|screenshot.json |media.audio.retained|—|已保留关联音频|
|新增|screenshot.json |screenshot.mode.history.failed|—|保存历史记录失败|
|新增|screenshot.json |screenshot.mode.history.saved|—|已保存历史记录|
|新增|screenshot.json |screenshot.mode.save_png.rejected|—|图片导出请求未受理|

## en_us / runtime

新增 12 条，修改 9 条，删除 0 条

|类型|文件|键|原文|现文|
|---|---|---|---|---|
|新增|clear_warning.json |clear_warning.busy|—|Data in use. Wait for tasks to finish or stop recording and retry.|
|新增|clear_warning.json |clear_warning.clear_failed|—|Cleanup incomplete. Some files may already be deleted. Check the target directory.|
|修改|clear_warning.json |clear_warning.description.cache|f%The cache/ directory stores all cached assets.<br>Clearing this directory will permanently remove all contents. Missing files and directories will be recreated automatically, but all cached assets will be lost.<br>If you need to proceed, it is recommended to create a backup via &lt;fg:bright_blue&gt;[Settings -&gt; Storage Management -&gt; Export Data]&lt;/fg&gt; first.<br>&lt;fg:red&gt;This action cannot be undone!&lt;/fg&gt;|f%Delete cache and original screenshot and recording list entries. Exported files remain.<br>&lt;fg:red&gt;This action cannot be undone!&lt;/fg&gt;|
|修改|clear_warning.json |clear_warning.description.data|f%The data/ directory stores all core application data, including cache, mods, settings, logs, and other related files.<br>Clearing this directory will permanently remove all contents. Missing files and directories will be recreated automatically, but all historical data and personalized settings will be lost.<br>If you need to proceed, it is recommended to create a backup via &lt;fg:bright_blue&gt;[Settings -&gt; Storage Management -&gt; Export Data]&lt;/fg&gt; first.<br>&lt;fg:red&gt;This action cannot be undone!&lt;/fg&gt;|f%Delete all data including saves, scores, settings, mods, logs, original captures and exported media.<br>&lt;fg:red&gt;This action cannot be undone!&lt;/fg&gt;|
|修改|clear_warning.json |clear_warning.description.profile|f%The profile/ directory stores all settings files.<br>Clearing this directory will permanently remove all contents. Missing files and directories will be recreated automatically, but all saved settings and personal preferences will be lost.<br>If you need to proceed, it is recommended to create a backup via &lt;fg:bright_blue&gt;[Settings -&gt; Storage Management -&gt; Export Data]&lt;/fg&gt; first.<br>&lt;fg:red&gt;This action cannot be undone!&lt;/fg&gt;|f%Delete settings, key bindings, continue saves and best scores.<br>&lt;fg:red&gt;This action cannot be undone!&lt;/fg&gt;|
|修改|clear_warning.json |clear_warning.description.recording|f%The recording/ directory stores all recording files.<br>Clearing this directory will permanently remove all contents. Missing files and directories will be recreated automatically, but all saved recordings will be lost.<br>If you need to proceed, it is recommended to create a backup via &lt;fg:bright_blue&gt;[Settings -&gt; Storage Management -&gt; Export Data]&lt;/fg&gt; first.<br>&lt;fg:red&gt;This action cannot be undone!&lt;/fg&gt;|f%Delete exported recordings only. Cached list entries remain.<br>&lt;fg:red&gt;This action cannot be undone!&lt;/fg&gt;|
|修改|clear_warning.json |clear_warning.description.screenshot|f%The screenshot/ directory stores all screenshot files.<br>Clearing this directory will permanently remove all contents. Missing files and directories will be recreated automatically, but all saved screenshots will be lost.<br>If you need to proceed, it is recommended to create a backup via &lt;fg:bright_blue&gt;[Settings -&gt; Storage Management -&gt; Export Data]&lt;/fg&gt; first.<br>&lt;fg:red&gt;This action cannot be undone!&lt;/fg&gt;|f%Delete exported screenshots only. Cached list entries remain.<br>&lt;fg:red&gt;This action cannot be undone!&lt;/fg&gt;|
|新增|clear_warning.json |clear_warning.export_failed|—|Export failed. Check the name, destination and write permissions.|
|新增|clear_warning.json |clear_warning.save_failed|—|Save failed. Check permissions or restore damaged settings and retry.|
|修改|display_settings.json |display_settings.logo.random|Logo Display|Logo (next launch)|
|新增|home.json |home.continue_broken|—|Package "{value:mod_id}" cannot resume this game.<br>Your save has been kept.|
|新增|home.json |home.continue_disabled|—|Package "{value:mod_id}" is disabled.<br>Your save has been kept.|
|新增|home.json |home.continue_missing|—|Package "{value:mod_id}" was not found.<br>Your save has been kept.|
|新增|home.json |home.continue_scan_failed|—|Package scan failed. Keeping the last results and retrying.|
|修改|home.json |home.countinue|Countine|Continue|
|修改|recording_settings.json |recording_settings.auto_recording.host|On Startup|Next Launch|
|修改|recording_settings.json |recording_settings.recording_fps|Recording FPS|FPS (next recording)|
|新增|screenshot.json |media.audio.retained|—|Associated audio retained|
|新增|screenshot.json |screenshot.mode.history.failed|—|Failed to save history|
|新增|screenshot.json |screenshot.mode.history.saved|—|History saved|
|新增|screenshot.json |screenshot.mode.save_png.rejected|—|Image export request rejected|

## zh_cn / command

新增 0 条，修改 0 条，删除 0 条

## en_us / command

新增 5 条，修改 15 条，删除 0 条

|类型|文件|键|原文|现文|
|---|---|---|---|---|
|新增|build_pack.json |build_pack.action.back|—|[Bksp] Previous|
|新增|build_pack.json |build_pack.action.cancel|—|[Esc] Cancel|
|新增|build_pack.json |build_pack.action.submit|—|[Enter] Confirm|
|修改|build_pack.json |build_pack.author|模组包作者：|Author:|
|修改|build_pack.json |build_pack.author.placeholder|模组包作者|Package author|
|新增|build_pack.json |build_pack.build.faild|—|Build failed:<br>{error}|
|新增|build_pack.json |build_pack.build.success|—|Build succeeded. Use cd {namespace} to enter the development directory.|
|修改|build_pack.json |build_pack.final.build|构建|Build|
|修改|build_pack.json |build_pack.game.name|游戏名：|Game name:|
|修改|build_pack.json |build_pack.game.name.placeholder|游戏的显示名称|Game display name|
|修改|build_pack.json |build_pack.id|模组包 ID：|Package ID:|
|修改|build_pack.json |build_pack.id.placeholder|程序内部识别的唯一 ID|Unique internal ID|
|修改|build_pack.json |build_pack.pack_title|模组包标题：|Package title:|
|修改|build_pack.json |build_pack.pack_title.placeholder|模组包的显示名称|Package display name|
|修改|build_pack.json |build_pack.screensaver.name|屏保名：|Screensaver name:|
|修改|build_pack.json |build_pack.screensaver.name.placeholder|屏保的显示名称|Screensaver display name|
|修改|build_pack.json |build_pack.title|初始化 Tui Game 模组包|Initialize a Tui Game mod package|
|修改|build_pack.json |build_pack.type|模组包类型|Package type|
|修改|build_pack.json |build_pack.type.game|游戏包|Game package|
|修改|build_pack.json |build_pack.type.screensaver|屏保包|Screensaver package|
