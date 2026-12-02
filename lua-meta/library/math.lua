---@meta tui_game.math
-- Auto-generated from dev_docs/zh_cn/api/math.md
-- Do not edit manually; regenerate with tools/generate_lua_meta.py.

---@class (exact) tg.MathApproxEqualOptions
---@field epsilon? integer|number 误差范围（默认: `1e-10`）
---@class (exact) tg.MathRatioOptions
---@field as_percent? boolean 百分比输出（默认: `false`）

---`math` 提供数学常量和计算方法。
---@class tg.MathLib
---@field PI tg.const.math 圆周率 π。 等值: `3.141592653589793`
---@field E tg.const.math 自然常数 e。 等值: `2.718281828459045`
---@field DEG tg.const.math 弧度转角度系数，`180 / π`。 等值: `57.29577951308232`
---@field RAD tg.const.math 角度转弧度系数，`π / 180`。 等值: `0.017453292519943295`
---@field MAX_INTEGER tg.const.math 最大可表示的整数 `2^63-1`。 等值: `9223372036854775807`
---@field MIN_INTEGER tg.const.math 最小可表示的整数 `-2^63`。 等值: `-9223372036854775808`
---@field POSITIVE_INFINITE tg.const.math 正无穷。
---@field NEGATIVE_INFINITE tg.const.math 负无穷。
---@field INFINITE tg.const.math 正无穷（`math.POSITIVE_INFINITE` 别名）。 等值: `inf`
math = {}

---计算绝对值。
---重定向自原版 Lua: `math.abs`
---@param value integer|number 要取绝对值的数值
---@return number # 绝对值
function math.abs(value) end

---向上取整。
---重定向自原版 Lua: `math.ceil`
---@param value integer|number 要取整的数值
---@return integer # 不小于 `value` 的最小整数
function math.ceil(value) end

---向下取整。
---重定向自原版 Lua: `math.floor`
---@param value integer|number 要取整的数值
---@return integer # 不大于 `value` 的最大整数
function math.floor(value) end

---四舍五入到最近的整数。
---@param value integer|number 要取整的数值
---@return integer # 四舍五入后的整数
function math.round(value) end

---按指定位数四舍五入。
---@param value integer|number 要取整的数值
---@param precision integer 小数位数
---@return number # 保留指定位数的结果
function math.round_to(value, precision) end

---计算取模（余数）。
---重定向自原版 Lua: `math.fmod`
---@param x integer 被除数
---@param y integer 除数
---@return integer # 余数
function math.fmod(x, y) end

---计算幂运算 $x^y$。
---重定向自原版 Lua: `math.pow`
---@param x integer|number 底数
---@param y integer|number 指数
---@return number # 幂运算结果
function math.pow(x, y) end

---计算 $e^{value}$。
---重定向自原版 Lua: `math.exp`
---@param value integer|number 指数值
---@return number # $e^{value}$ 的计算值
function math.exp(value) end

---计算指定底数的对数。
---重定向自原版 Lua: `math.log`
---@param value integer|number 真数
---@param base integer|number 底数
---@return number # 对数值
function math.log(value, base) end

---计算以 10 为底的对数。
---@param value integer|number 真数
---@return number # 常用对数值
function math.lg(value) end

---计算以 e 为底的对数。
---@param value integer|number 真数
---@return number # 自然对数值
function math.ln(value) end

---计算平方根。
---重定向自原版 Lua: `math.sqrt`
---@param value integer|number 被开方数
---@return number # 平方根值
function math.sqrt(value) end

---计算 $x \times 2^{exp}$。
---重定向自原版 Lua: `math.ldexp`
---@param x integer|number 尾数
---@param exp integer 指数
---@return number # 计算结果
function math.ldexp(x, exp) end

---将数值分解为尾数与二进制指数。
---重定向自原版 Lua: `math.frexp`
---@param value integer|number 要分解的数值
---@return number mantissa 尾数
---@return integer exponent 指数
function math.frexp(value) end

---计算正弦（弧度制）。
---重定向自原版 Lua: `math.sin`
---@param value integer|number 弧度值
---@return number # 正弦值
function math.sin(value) end

---计算余弦（弧度制）。
---重定向自原版 Lua: `math.cos`
---@param value integer|number 弧度值
---@return number # 余弦值
function math.cos(value) end

---计算正切（弧度制）。
---重定向自原版 Lua: `math.tan`
---@param value integer|number 弧度值
---@return number # 正切值
function math.tan(value) end

---计算反正弦（弧度制）。
---重定向自原版 Lua: `math.asin`
---@param value integer|number 正弦值
---@return number # 弧度值
function math.asin(value) end

---计算反余弦（弧度制）。
---重定向自原版 Lua: `math.acos`
---@param value integer|number 余弦值
---@return number # 弧度值
function math.acos(value) end

---计算反正切（弧度制）。
---重定向自原版 Lua: `math.atan`
---@param value integer|number 正切值
---@return number # 弧度值
function math.atan(value) end

---计算 `y`/`x` 的反正切（弧度制）。
---重定向自原版 Lua: `math.atan2`
---@param y integer|number 纵坐标
---@param x integer|number 横坐标
---@return number # 弧度值
function math.atan2(y, x) end

---将弧度转换为角度。
---重定向自原版 Lua: `math.deg`
---@param value integer|number 弧度值
---@return number # 角度值
function math.deg(value) end

---将角度转换为弧度。
---重定向自原版 Lua: `math.rad`
---@param value integer|number 角度值
---@return number # 弧度值
function math.rad(value) end

---将角度归一化到 `[0, 360)` 区间。
---@param value integer|number 角度值
---@return number # 归一化后的角度
function math.normalize_angle(value) end

---返回一组数中的最大值。
---重定向自原版 Lua: `math.max`
---@param values table 数值数组表
---@return number # 最大值
function math.max(values) end

---返回一组数中的最小值。
---重定向自原版 Lua: `math.min`
---@param values table 数值数组表
---@return number # 最小值
function math.min(values) end

---分离数值的整数部分与小数部分。
---重定向自原版 Lua: `math.modf`
---@param value integer|number 要分解的数值
---@return integer integer_part 整数部分
---@return number fractional_part 小数部分
function math.modf(value) end

---将数值精确转换为整数。
---重定向自原版 Lua: `math.tointeger`
---@param value any 要转换的数值
---@return integer|nil # 转换成功: 精确转换后的整数; 转换失败: 转换失败
function math.tointeger(value) end

---返回数值的类型名。
---重定向自原版 Lua: `math.type`
---@param value any 要判断的值
---@return string|nil # 属于数字类型: 精确转换后的整数; 不属于数字类型: 转换失败
function math.type(value) end

---以无符号整数比较两个整数。
---重定向自原版 Lua: `math.ult`
---@param left integer 左侧操作数
---@param right integer 右侧操作数
---@return boolean # 比较结果
function math.ult(left, right) end

---以指定误差比较两个数字是否相等。
---@param left integer|number 左侧操作数
---@param right integer|number 右侧操作数
---@param options? tg.MathApproxEqualOptions 可选配置表（可省略或传入空表 `{}`）
---@return boolean # 比较结果
function math.approx_equal(left, right, options) end

---计算 $value / total$。
---@param value integer|number 分子
---@param total integer|number 分母
---@param options? tg.MathRatioOptions 可选配置表（可省略或传入空表 `{}`）
---@return number # 比例
function math.ratio(value, total, options) end

---计算阶乘 $n!$。
---@param n integer 阶乘数
---@return number # 阶乘结果
function math.factorial(n) end

---计算组合数 $C^n_k$。
---@param n integer 总数
---@param k integer 选取数
---@return integer # 组合数值
function math.combination(n, k) end
