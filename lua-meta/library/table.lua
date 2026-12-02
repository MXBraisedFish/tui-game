---@meta tui_game.table
-- Auto-generated from dev_docs/zh_cn/api/table.md
-- Do not edit manually; regenerate with tools/generate_lua_meta.py.

---@class (exact) tg.TableConcatOptions
---@field separator? string 相邻元素间的分隔符（默认: `""`）
---@field start_index? integer 起始索引（默认: `1`）
---@field end_index? integer 结束索引（默认: `#source`）
---@class (exact) tg.TableInsertOptions
---@field position? integer 插入位置（默认: `#target + 1`）
---@class (exact) tg.TableMoveOptions
---@field target? table 接收复制内容的表（默认: 必填参数 `source`）
---@class (exact) tg.TableUnpackOptions
---@field start_index? integer 起始索引（默认: `1`）
---@field end_index? integer 结束索引（默认: `#source`）
---@class (exact) tg.TableRemoveOptions
---@field position? integer 删除位置（默认: `#target`）
---@class (exact) tg.TableSortOptions
---@field comparator? function 比较函数（默认: 默认比较函数）

---`table` 提供表的操作。
---@class tg.TableLib
table = {}

---拼接数组表中的元素。
---重定向自原版 Lua: `table.concat`
---@param source table 源数组表
---@param options? tg.TableConcatOptions 可选配置表（可省略或传入空表 `{}`）
---@return string # 拼接结果
function table.concat(source, options) end

---在指定位置插入一个元素，并将后续元素后移。
---重定向自原版 Lua: `table.insert`
---@param target table 目标表
---@param value any 要插入的值
---@param options? tg.TableInsertOptions 可选配置表（可省略或传入空表 `{}`）
function table.insert(target, value, options) end

---将数组表中的指定范围元素复制并覆盖到目标索引。
---重定向自原版 Lua: `table.move`
---@param source table 源表
---@param start_index integer 要复制范围的起始索引
---@param end_index integer 要复制范围的结束索引
---@param target_start_index integer 目标表中的起始索引
---@param options? tg.TableMoveOptions 可选配置表（可省略或传入空表 `{}`）
---@return table # 传入的目标表
function table.move(source, start_index, end_index, target_start_index, options) end

---将所有变参打包为新的表，并记录变参数量。
---重定向自原版 Lua: `table.pack`
---@param ... any 需打包的参数
---@return table # 打包结果的混合表
function table.pack(...) end

---将数组表元素作为多个返回值展开。
---重定向自原版 Lua: `table.unpack`
---@param source table 源数组表
---@param options? tg.TableUnpackOptions 可选配置表（可省略或传入空表 `{}`）
---@return any # 展开的元素
function table.unpack(source, options) end

---删除指定位置的一个元素，并将后续元素前移。
---重定向自原版 Lua: `table.remove`
---@param target table 目标表
---@param options? tg.TableRemoveOptions 可选配置表（可省略或传入空表 `{}`）
---@return any # 被删除的元素
function table.remove(target, options) end

---排序数组表。
---重定向自原版 Lua: `table.sort`
---@param target table 目标数组表
---@param options? tg.TableSortOptions 可选配置表（可省略或传入空表 `{}`）
function table.sort(target, options) end

---深拷贝表。
---@param source table 目标表
---@return table # 深拷贝后的新混合表
function table.deepcopy(source) end

---将表转换为有可读性的字符串。
---@param source table 目标表
---@return string # 转换后的字符串
function table.pretty(source) end

---查询表中真实存在的元素数量。
---@param source table 目标表
---@return integer count 表中真实存在的元素数量
---@return boolean contiguous 数组部分是否从下标 1 开始连续排列
function table.count(source) end

---查询表中真实存在的数组元素数量。
---@param source table 目标表
---@return integer count 真实存在的数组元素数量
---@return boolean contiguous 数组部分是否从下标 1 开始连续排列
---@return table indexes 所有有效数组下标组成的升序数组表
function table.count_array(source) end

---查询表中真实存在的哈希项数量。
---@param source table 目标表
---@return integer # 真实存在的哈希项数量
function table.count_hash(source) end

---压实目标表的数组部分，将所有数组元素前压至从下标 1 开始连续排列。
---@param target table 要压实的表
---@return table # 压实后的原表
function table.compact(target) end
