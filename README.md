# Oime Script for Winc

为 Winc 0.4.0 及以上版本提供 `.ime` 语法高亮、17 个代码片段、[文档和选区格式化](plugins/oime-script/README.md#格式化设置)、检查和运行命令。插件 ID 为 `oime.script`，支持 macOS 和 Linux 的 ARM64、x64 架构。

[安装与使用](plugins/oime-script/README.md) · [更新日志](CHANGELOG.md) · [下载最新版本](https://github.com/zaoangod/winc-plugin-oime-script/releases/latest) · [插件清单](plugins/oime-script/plugin.json) · [示例脚本](plugins/oime-script/examples/format.ime) · [MIT 许可证](LICENSE)

## 开发与测试

使用 Rust 1.100+（含 rustfmt 和 Clippy）、Make 和 Python 3.11+ 标准库。校验、打包和安装本机插件还需 Winc 0.4.0+。macOS 默认查找 `/Applications/winc.app/Contents/MacOS/winc`，也可指定 `WINC=/path/to/winc`。

本地和 GitHub Actions 均使用 crates.io 发布的 [oime-script 0.0.1-alpha.0](https://crates.io/crates/oime-script/0.0.1-alpha.0)，由 `Cargo.lock` 锁定版本和校验和。首次构建时 Cargo 会下载引擎，也可以先运行 `cargo fetch --locked` 填充缓存。在仓库根目录执行以下命令。

```sh
make pack
```

| 命令 | 用途 |
| --- | --- |
| `make build` | 编译并更新开发插件中的 `.winc-bin/oime-script` |
| `make test` | 检查格式、Clippy 和版本，运行 Rust、安装与发布测试 |
| `make check` | 运行测试并用 Winc 校验插件 |
| `make pack` | 运行检查，在 `dist/` 生成[原生程序包、通用包和本机离线包](plugins/oime-script/README.md#手动安装) |
| `make install` | 运行检查，打包并覆盖安装本机离线插件 |
| `make native offline universal` | 按 CI 的方式打包，使用 Python 标准库，无需 Winc |

`make install` 只替换插件目录下的 `oime.script`，不保留旧版备份，保留 Winc 设置、启用状态和授权记录。新增权限仍需确认。macOS 默认目录为 `~/Library/Application Support/winc/plugins`，Linux 为 `$XDG_CONFIG_HOME/winc/plugins`（默认 `~/.config/winc/plugins`）。便携版可用 `make install WINC_PLUGINS_DIR="/path/to/winc/plugins"`。

使用「加载开发插件」时，先执行 `make build`，再选择 `plugins/oime-script`。修改后重新构建并重启插件进程。运行 `cargo run --locked -- run plugins/oime-script/examples/format.ime` 应输出 `通过`，将 `run` 子命令换成 `check` 可只检查脚本。

格式化进程通过 JSON-RPC 同步文档和设置。协议、JSON 编解码、Unicode 显示宽度和部分排版逻辑沿用 [Oime Imc](https://github.com/zaoangod/winc-plugin-oime-imc)，保留 MIT 许可。

## 自动发布

[GitHub Actions 工作流](.github/workflows/release.yml) 在推送到 `main`、提交 PR 和手动触发时构建并测试四个平台，产物可在本次运行的 Artifacts 下载。只有推送 `v*` 标签才会进入发布任务。

1. 将项目推送到 GitHub 的 `main` 分支，启用 Actions。构建任务只有读取权限。发布使用仓库自带的 `GITHUB_TOKEN`，需要允许发布任务使用 `contents: write`。
2. 升级引擎时，更新 `Cargo.toml` 中的 `oime-script` 版本，执行 `cargo update -p oime-script`，对照发布包中的 `docs/syntax.md` 和 `docs/standard/` 复核高亮、片段、格式化和示例。
3. 将 [更新日志](CHANGELOG.md) 中「未发布」的内容移到新版本的二级标题下，标题使用完整标签（如 `## vX.Y.Z`）。保留「未发布」标题供后续开发使用。
4. 同步更新 `Cargo.toml` 和 `plugins/oime-script/plugin.json` 的版本，运行 `cargo check` 更新 `Cargo.lock`，再执行 `make pack`。提交变更并推送到 `main`。
5. 为远端 `main` 的最新提交推送匹配的新版本标签。

运行 `python3 scripts/package.py notes` 预览未发布的更新说明，追加 `--tag v0.0.1` 可查看指定版本。正式发布只读取与标签同名的章节，自动附上安装说明和构建链接。如果对应章节缺失、为空或重复，工作流会在创建 Release 前停止。

四个平台通过后，工作流核对标签、提交和包内程序，发布九份 ZIP 和 `SHA256SUMS`，然后把四个原生包的地址、SHA-256 和大小写入 `main.binaries` 并推送到 `main`。用 `git pull --ff-only` 同步清单。

## Winc Registry 收录

市场版从 `plugins/oime-script` 加载，Winc 按平台下载并校验程序，解压到 `.winc-bin/`。该目录由 Git 忽略。完整离线包和 PATH 通用包都移除 `main.binaries`，不会在安装时下载程序。

1. 确认 Release 成功且清单已推送。在 Actions 的 `registry-manifest` 产物中取出 `oime.script.toml`。其中的 `commit` 必须指向包含四项下载记录的默认分支提交。标签仍指向构建程序的源码提交。
2. 如果分支保护或并发更新阻止推送，从同一产物取出 `plugin.json`，将对应版本的 `main.binaries` 合入默认分支，用合入后的完整提交 SHA 更新 TOML。保留已发布的 ZIP。
3. 按[收录指南](https://github.com/DEEIX-AI/winc-registry/blob/main/.github/CONTRIBUTING.zh-CN.md)向 Winc Registry 提交 `plugins/oime.script.toml`，附上工作流摘要中的构建记录、上游提交链接和[数据与权限说明](plugins/oime-script/README.md#数据与权限)。工作流不会自动提交 PR。

[插件规范](https://github.com/DEEIX-AI/winc-registry/blob/main/docs/plugins/README.zh-CN.md) · [插件清单](plugins/oime-script/plugin.json)
