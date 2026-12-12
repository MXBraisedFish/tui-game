# 外部依赖配置

## 前言

为保证系统能够稳定扫描并使用外部依赖，需在对应目录下进行配置。本文档将对此进行详细说明。

> 此文档为使用教程，非开发文档。

---

## 目录

---

## 配置目录与文件

外部依赖需放在程序根目录的 `system/` 目录中，同时配置 `dependencies.json`。

```text
[root]/
└── system/
    ├── 外部依赖
    └── dependencies.json
```

---

## `dependencies.json`

外部依赖配置。

### 字段表

| 字段                                  | 类型          | 作用                         |
| ------------------------------------- | ------------- | ---------------------------- |
| `<dependency_name>`                   | object        | 依赖名称                     |
| `<dependency_name>.enabled`           | boolean       | 是否启用该外部依赖           |
| `<dependency_name>.path`              | string / null | 手动指定外部依赖路径         |
| `<dependency_name>.allow_system_path` | boolean       | 是否允许缺失时扫描 PATH 路径 |

**树形图**

```text
dependencies.json
└── <dependency_name>     (object)
    ├── enabled           (boolean)
    ├── path              (string / null)
    └── allow_system_path (boolean)
```

### 示例

```json
{
  "ffmpeg": {
    "enabled": true,
    "path": null,
    "allow_system_path": true
  }
}
```

### 额外说明

- 文件顶层为 `{}` 对象结构。
- `<dependency_name>` 可在对象结构中注册多个。