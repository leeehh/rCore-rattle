# rs2rt

`rs2rt` 把共享 Rust 源码里独占一行的 `//@` 标注转换成 Rattle 的 Rust 方言。部署仍然编译原来的 `.rs`，生成的 `.rt` 只供验证使用。

## 构建和运行

从 `rCore/` 的 `main` 分支执行。最后两条命令需要能从 `PATH` 调用 `rattle`。

```sh
cargo build --release --manifest-path tools/rs2rt/Cargo.toml
rs2rt=tools/rs2rt/target/release/rs2rt
"$rs2rt" tools/rs2rt/fixtures/shared --out-dir target/rs2rt/src
"$rs2rt" --check tools/rs2rt/fixtures/shared --out-dir target/rs2rt/src
rattle mir --crate-name shared --output target/rs2rt/shared.mir target/rs2rt/src/lib.rt
cargo test --manifest-path tools/rs2rt/Cargo.toml --all-targets -- --include-ignored
```

工具源码在 `main` 维护。各章在对应 `chN` 基础上的 `chN-rattle` 分支单独开发。在同一工作目录切换分支后，可继续使用上面构建好的二进制文件。内核启动命令仍为 `cd os && make run`。

## 输入与输出

```text
rs2rt [--check] <file.rs|source-dir> --out-dir <dir>
```

- 单文件模式只转换指定文件。多模块工程请传入共享源码目录，工具会递归转换其中所有 `.rs`。例如 `lib.rs` 生成 `lib.rt`，`child/mod.rs` 生成 `child.rt`，`child/sub.rs` 生成 `child/sub.rt`。
- 输入、输出目录必须分开，不能嵌套。输入树中不能混入 `.rt`，输出目录只存放本次对应的 `.rt`。符号链接、模块重名或输出目录存在额外文件时会报错。源码删改导致旧产物多出时，请换用空输出目录。
- 工具先检查所有输入，再逐个替换输出文件。`--check` 只比较当前源码的转换结果和已有文件，缺失、多余或内容不一致时返回非零状态。标注错误按原文件行、列报告，从 1 开始计数。

## 标注约定

```rust
//@ #![dialect(Rust)]

//@ #[total]
pub fn id(x: u32) -> u32
    //@ ensures same { result ≡ x }
{
    x
}
```

| 位置 | 支持的写法 |
| --- | --- |
| 每个输入文件开头 | `//@ #![dialect(Rust)]`，每个文件写一次 |
| 模块内的项之间 | `//@ ghost { from std.List use map };` |
| 函数签名前 | `//@ #[total]` 或 `//@ #[never_panics]` |
| 完整签名及 `where` 子句之后，函数体或声明分号之前 | `//@ ghost limit: { ℕ }`、`//@ requires { x ≤ limit }`、`//@ ensures same { result ≡ x }`，前后置条件均可省略名称 |
| trait 的关联项之间 | `//@ ghost last: { Self → ℕ };` 声明用来描述状态的成员 |
| `impl Trait for Type` 的关联项之间 | `//@ ghost last = { λ it. it.address };` 给出该成员的定义 |
| 具名字段之间 | `//@ ghost sorted: { left ≤ right },`，原有字段保留逗号 |
| 函数体内可以插入语句的位置 | `//@ prove! { a ≤ b };` |

标记前只允许空格和制表符。多行标注在左花括号后立即换行，每行都要带 `//@`，包括右花括号所在行。多行标注见 [select.rs](fixtures/shared/select.rs)，ghost 字段和参数见 [ordered/mod.rs](fixtures/shared/ordered/mod.rs)。格式化后要留意签名与函数体之间的标注是否移位。

见 [port.rs](fixtures/shared/port.rs) 中的 trait 与实现。ghost 成员的分号属于标注。无函数体的方法仍需保留 Rust 声明的分号，方法契约写在它前面。方法的调用方和实现方都遵循 trait 上的契约。固有实现 `impl Type` 不能定义这些 ghost 成员。

工具只支持上表列出的语法。括号必须配对，花括号内暂不接受注释、引号、转义或 `;`、`=`、`#`、`!`，相等关系用 `≡`。共享源码只允许 `#[cfg(test)]` 条件，禁止 `#[path]` 和工具已识别的配置、环境、路径相关宏，如 `cfg!`、`debug_assert!`、`include!`、`env!`、`file!`。

`macro_rules!` 定义及调用原样保留，由 Rust 和 Rattle 各自展开。支持 `#[macro_export]` 和嵌套定义。宏的匹配器、展开模板和调用参数中禁止写入 `//@` 标注、属性和上述受限宏，也不支持通过 `$name!()` 等方式动态选择宏名。

## 检查范围

工具按 Rust 2021 语法识别行注释，不改字符串、文档注释或块注释。每个有效标记替换为三个空格，保留字节偏移与行号。工具解析允许的标注并检查插入位置，按节点范围擦除后重新解析 Rust，比较语法树、代码 token、位置与文本，覆盖模块路径、签名和函数体。

工具不展开宏，也不检查 AnTT 命题。示例测试分别用 `rustc` 编译原文件、用 `rattle mir` 导出生成文件的 MIR。契约证明需要另行执行。Rust 2021 和 Rattle 的 `.rt` 在临时值析构时机等方面存在差异，仍需结合实际调用点审查。
