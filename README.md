# decfan — Dell 服务器风扇调速工具（Rust 重写版）

[中文](#中文文档) | [English](#english-documentation)

`decfan` 是 [zzccchen/DellEmcFansController](https://github.com/zzccchen/DellEmcFansController) 的纯 Rust 重写版本：**单个可执行文件**同时提供命令行工具与内嵌 Web 界面，通过**原生 IPMI over LAN（RMCP+ / lanplus）**直接控制戴尔服务器（iDRAC）风扇转速，**不依赖外部 `ipmitool`**。

支持 Windows（x64 / arm64）与 Linux（x64 / arm64，musl 静态链接），功能与原版 1:1 对齐：全部风扇调速、单路风扇调速、恢复自动模式、5 个原版预设、传感器表格、打开 iDRAC 网页、Web 界面，以及原版 `config.ini` 导入。

- 作者署名：功能、预设与交互设计源自 **zzccchen** 的 [DellEmcFansController](https://github.com/zzccchen/DellEmcFansController) 原版项目（Apache-2.0）。
- 项目仓库：<https://github.com/Megumi-Kato-Luo/dell-fans-controller-rs>
- 许可证：[Apache-2.0](LICENSE)，详见 [LICENSE](LICENSE)。

> ⚠️ **免责声明**：本工具会直接向服务器 BMC 发送风扇控制命令，使用风险自负。请先在真机上用只读命令（`decfan sensors`）确认连接与协议正常，再谨慎进行写入操作；测试写入时建议使用较高转速（如 40–50% 以上）并随时观察温度。详见[安全须知](#安全须知)。

---

## 中文文档

### 功能特性

- **纯 Rust 协议栈**：自行实现 RMCP+ 会话、Open Session、RAKP 1–4、AES-CBC-128 加密与 HMAC 完整性校验；支持加密套件 **3**（HMAC-SHA1，默认）与 **17**（HMAC-SHA256）。
- **单二进制**：CLI 与 Web UI 均在同一个可执行文件内；前端为手写 HTML/CSS/JS，编译时嵌入，无需 Node.js 或任何构建工具链。
- **四平台支持**：Windows x64、Windows arm64（MSVC）、Linux x64、Linux arm64（musl 静态链接）。
- **功能与原版对齐**：
  - 全组风扇调速：`0x30 0x30 0x01 0x00`（关闭自动）+ `0x30 0x30 0x02 0xff 0xNN`
  - 单路风扇调速：每次先关闭自动再 `0x30 0x30 0x02 0x0N 0xNN`（N=0..5）
  - 恢复自动模式：`0x30 0x30 0x01 0x01`
  - 5 个原版预设（对每路风扇逐路执行“关闭自动 + 单路设置”，与原版一致，不是 `0xff` 全组命令）
  - 传感器 8 列表格（名称 / 读数 / 单位 / 状态 / Fault下限 / 警告下限 / 警告上限 / Fault上限），保留名称或单位中包含 `Temp`、`RPM`、`Voltage`、`Current` 的传感器（区分大小写，对应原版对整行 `ipmitool sensor` 输出的 `Contains` 过滤，因此 `Fan1 … RPM` 之类也会保留），读数与阈值保留 3 位小数，`ok`/`nc`/`cr`/`nr`/`na` 状态缩写
  - 手动刷新传感器（不做后台自动轮询）
  - 打开 iDRAC 网页（`http://<host>/`；Linux 无图形环境时打印 URL）
- **双语界面**：中文 / English，默认跟随系统或浏览器语言，可随时切换。
- **凭据安全**：密码绝不通过命令行参数传入；默认不落盘，只有显式选择才保存；Linux 上配置文件权限为 `0600`。

### 安装

#### 下载预编译二进制

在 [Releases](https://github.com/Megumi-Kato-Luo/dell-fans-controller-rs/releases) 页面下载对应平台的压缩包，解压后得到单个可执行文件（压缩包内附 `README.md` 与 `LICENSE`）：

| 平台 | 压缩包名称 | 可执行文件 |
| --- | --- | --- |
| Windows x64 | `decfan-<version>-windows-x64.zip` | `decfan.exe` |
| Windows arm64 | `decfan-<version>-windows-arm64.zip` | `decfan.exe` |
| Linux x64（musl 静态） | `decfan-<version>-linux-x64.tar.gz` | `decfan` |
| Linux arm64（musl 静态） | `decfan-<version>-linux-arm64.tar.gz` | `decfan` |

每个 Release 附带 `SHA256SUMS` 校验和文件，可用 `sha256sum -c SHA256SUMS`（Linux）或 `Get-FileHash`（Windows PowerShell）校验。

Linux 上下载后执行 `chmod +x decfan`，再放到 `PATH` 中的任意目录（如 `~/.local/bin` 或 `/usr/local/bin`）。

#### 从源码构建

需要 Rust **1.85+**（使用 edition 2024）：

```bash
git clone https://github.com/Megumi-Kato-Luo/dell-fans-controller-rs.git
cd dell-fans-controller-rs
cargo build --release --locked
# 产物：target/release/decfan（Windows 为 target\release\decfan.exe）
```

交叉/指定目标构建：

```bash
rustup target add x86_64-unknown-linux-musl aarch64-unknown-linux-musl
cargo build --release --locked --target x86_64-unknown-linux-musl
cargo build --release --locked --target aarch64-unknown-linux-musl
```

无任何 C 依赖，musl 目标可直接在对应架构的 Linux 上构建与运行。

### 快速开始

```bash
# 1. 保存 BMC 地址与用户名（密码不落盘）
decfan config set --host 192.168.1.100 --user root

# 2. 提供密码：环境变量或交互输入（不回显）
#    Linux / macOS:
export DECFAN_PASSWORD='your-ipmi-password'
#    Windows PowerShell:
#    $env:DECFAN_PASSWORD = 'your-ipmi-password'
#    也可以直接运行命令，在终端提示时输入密码

# 3. 先只读验证：握手、认证与传感器解析
decfan sensors

# 4. 风扇控制
decfan set 45                 # 全部风扇 45%（全组命令）
decfan set --fan 0 40         # 仅 Fan_1 设为 40%
decfan preset one-left        # 应用预设 “One Node Mode (L)”
decfan reset                  # 恢复自动风扇控制

# 5. Web 界面与 iDRAC 网页
decfan web                    # 默认 http://127.0.0.1:8080/
decfan open                   # 在浏览器中打开 http://<host>/
```

> 也可以直接用环境变量：`DECFAN_HOST=192.168.1.100 DECFAN_USER=root DECFAN_PASSWORD=... decfan sensors`。

### 命令参考

```
decfan [全局选项] <命令>
```

| 命令 | 说明 |
| --- | --- |
| `sensors` | 读取并打印传感器表格（8 列） |
| `set [--fan <0-5>] <PERCENT>` | 设置全部风扇或单路风扇转速，`PERCENT` 范围 **10–100** |
| `reset` | 恢复 BMC 自动风扇控制 |
| `preset [NAME]` | 省略 `NAME` 或传入 `list` 时列出预设；否则应用指定预设 |
| `open` | 在默认浏览器中打开 `http://<host>/`（iDRAC 网页） |
| `config show` | 显示配置文件路径与当前生效设置（不显示任何密码） |
| `config set [--host H] [--user U] [--cipher-suite 3\|17] [--save-password] [--clear-password]` | 修改并保存配置；密码不能通过命令行参数传入 |
| `config import-ini <PATH>` | 从原版 `config.ini` 导入 IP 与用户名（**不导入密码**） |
| `web [--listen <ADDR>]` | 启动内嵌 Web 界面，默认 `127.0.0.1:8080` |
| `about` | 显示版本、许可证与原作者署名 |

全局选项（可放在子命令前或后）：

| 选项 | 说明 |
| --- | --- |
| `--host <HOST>` | BMC 主机名或 IP（覆盖 `DECFAN_HOST` 与配置文件） |
| `--user <USER>` | IPMI 用户名（覆盖 `DECFAN_USER` 与配置文件） |
| `--cipher-suite <3\|17>` | RMCP+ 加密套件，默认 3 |
| `--lang <zh\|en\|auto>` | 界面语言，默认 `auto`（跟随系统 / `DECFAN_LANG`） |

关于风扇索引：`--fan 0` 对应 `Fan_1`，`--fan 5` 对应 `Fan_6`；省略 `--fan` 时使用全组命令。

下发给 BMC 的 Dell OEM 命令（NetFn `0x30`，Cmd `0x30`）：

| 操作 | 命令序列 |
| --- | --- |
| 全组调速 | `01 00`（关闭自动）→ `02 ff NN` |
| 单路调速 | `01 00`（关闭自动）→ `02 0N NN`，N 为 0..5 |
| 预设 | 对每一路重复执行单路调速序列（每路都先 `01 00`） |
| 恢复自动 | `01 01` |

转速范围严格限制为 10–100：越界（如 `decfan set 5` 或 `decfan set 101`）直接报错退出，**不会截断或自动修正**。

### 内置预设

| 名称（key） | 原版英文标签 | 中文标签 | 风扇 1–6 转速（%） |
| --- | --- | --- | --- |
| `silent` | Silent Mode | 静音模式 | 15 / 15 / 15 / 15 / 15 / 15 |
| `one-left` | One Node Mode (L) | 单节点模式（左） | 25 / 40 / 30 / 25 / 20 / 20 |
| `one-right` | One Node Mode (R) | 单节点模式（右） | 20 / 20 / 25 / 30 / 40 / 25 |
| `two-eco` | Two Node Mode (ECO) | 双节点模式（节能） | 15 / 23 / 20 / 20 / 23 / 15 |
| `two-125w` | Two Node Mode (125W) | 双节点模式（125W） | 25 / 40 / 30 / 30 / 40 / 25 |

`decfan preset <名称>` 同时接受 key 和原版英文标签（大小写不敏感，如 `"One Node (L)"`、`one-left`、`left` 均可）。

### 配置与环境变量

配置文件位置：

- **Windows**：`%APPDATA%\decfan\config.toml`
- **Linux**：`$XDG_CONFIG_HOME/decfan/config.toml`（若设置了 `XDG_CONFIG_HOME`），否则 `~/.config/decfan/config.toml`

TOML 字段（均可省略）：

```toml
host = "192.168.1.100"
username = "root"
# password = "..."   # 仅在显式执行 `decfan config set --save-password` 后才存在
cipher_suite = 3
```

**取值优先级**（非密码项）：命令行参数 > 环境变量 > 配置文件 > 默认值（加密套件 3、语言 auto）。`decfan` **不提供任何默认凭据**。

| 环境变量 | 说明 |
| --- | --- |
| `DECFAN_HOST` | BMC 主机名或 IP |
| `DECFAN_USER` | IPMI 用户名 |
| `DECFAN_PASSWORD` | IPMI 密码（优先级最高） |
| `DECFAN_CIPHER_SUITE` | `3` 或 `17` |
| `DECFAN_LANG` | `zh`、`en` 或 `auto` |

**密码来源优先级**：`DECFAN_PASSWORD` > 交互输入（不回显；若已有保存密码，直接回车则沿用保存的密码）> 已保存密码。密码**绝不**作为命令行参数出现。

- `decfan config set --save-password`：隐藏输入并保存密码（若已设置 `DECFAN_PASSWORD` 则直接使用该值；密码以明文写入配置文件，Linux 上文件权限 `0600`、目录 `0700`）。
- `decfan config set --clear-password`：删除已保存的密码。
- `decfan config show`：只显示配置路径、主机、用户名、加密套件、语言，以及“是否已保存密码 / 是否设置了 `DECFAN_PASSWORD`”，不会打印任何密码内容。
- 在非交互环境（如 CI、重定向输入）下不会提示输入密码，必须通过 `DECFAN_PASSWORD` 或已保存密码提供；`decfan web` 启动时同样需要能解析出密码（它会在启动阶段、而非首个请求时解析配置）。

**从原版迁移**：

```bash
decfan config import-ini "C:\path\to\DellEmcFansController\config.ini"
```

只读取 `config.ini` 中 `[ipmi]` 段的 `ip` 与 `user` 两项；原版文件里可能以明文保存的 `password` **不会**被导入。导入后按上面方式提供密码，先 `decfan sensors` 验证，再用 `decfan set` / `decfan preset` 控制风扇。原版自带的 `ipmitool.exe` 与默认凭据均不再需要。

### Web 界面

```bash
decfan web                              # 仅监听 127.0.0.1:8080
decfan web --listen 127.0.0.1:9000      # 修改端口
decfan web --listen 0.0.0.0:8080        # 对局域网开放（会打印警告）
```

- 默认只监听回环地址 `127.0.0.1:8080`。使用 `--listen` 绑定非回环地址时，程序启动时会打印中/英文安全警告。
- 页面功能：传感器表格（手动“立即刷新”）、全部风扇滑块与“设置全部风扇”、6 路单风扇滑块与逐路“应用”、“恢复自动模式”、5 个预设按钮、“打开 iDRAC 网页”、中/英文切换按钮。
- 语言默认取自 `--lang` / `DECFAN_LANG` / 系统 locale（`/api/info` 中的 `lang`）；点击页面右上角按钮可即时切换，不写入任何浏览器存储。
- Web 进程内会缓存 SDR 传感器描述符（TTL 300 秒）；之后每次刷新只重新读取传感器读数。SDR 缓存过期或重启 `decfan web` 后会重新扫描。
- **访问控制**：
  - 所有请求必须携带允许的 `Host`：`localhost`、`127.0.0.1`、`[::1]`，或任意 IP 字面量（含局域网 IP，用于 `--listen 0.0.0.0` 时通过本机 IP 访问）。**非 IP 的域名会被拒绝**（防御 DNS rebinding）。
  - `POST` 请求必须携带与 `http://<Host>` 完全一致的 `Origin` 头，否则返回 `403`；不返回 CORS 许可头。
  - 静态资源与 API 均内嵌在二进制中，无外部 CDN、无遥测。
- ⚠️ Web 界面**自身没有登录认证**：任何能访问该端口的设备都可以控制风扇转速。除非确有需要，请保持默认的回环监听；在不可信网络上开放 `--listen` 风险自负（建议配合防火墙 / VPN）。
- Web 端的所有 BMC 操作都在后台线程池中执行，并通过互斥锁串行化，避免并发会话互相干扰。

### 安全须知

1. **先只读，后写入**：首次连接真机时，先运行 `decfan sensors` 确认握手、认证与传感器读数正常，再执行风扇控制。
2. **风扇转速设置会真实写入硬件**：过低转速在负载下可能导致服务器过热。测试写入时请从较高转速（如 40–50% 以上）开始，并同时关注温度传感器。
3. **设置不会自动恢复**：手动风扇模式会一直保持到执行 `decfan reset`、重启 BMC 或服务器断电；程序崩溃或断开连接不会自动恢复自动模式（仅测试辅助类型 `AutoModeGuard` 用于受控写入测试）。
4. **凭据**：推荐使用 `DECFAN_PASSWORD` 环境变量或交互式输入；环境变量对同用户进程可见，请勿在共享机器上长期保留。`--save-password` 会把密码明文写入配置文件（Linux 下权限 `0600`）。不要把配置文件、`DECFAN_PASSWORD` 或日志提交到版本库。
5. **协议验证范围**：RMCP+ 报文与算法已对照 `ipmitool` 的 lanplus 实现核验，并通过内置模拟 BMC（覆盖套件 3 与 17 的完整握手、加密命令、风扇命令序列、SDR/传感器与 Close Session）的自动化测试；本项目尚未在你的具体服务器型号上验证，请自行在真机上先行确认。
6. 仅支持加密套件 **3** 与 **17**；不实现 IPMI 1.5 / 明文 RMCP，也不支持串口或本地 KCS 接口。

### Windows 控制台中文乱码说明

`decfan` 以 UTF-8 输出中文。在旧版 `cmd.exe` / conhost（代码页 936 等非 UTF-8 代码页）中，中文可能显示为乱码。可任选以下方式：

- 先执行 `chcp 65001` 切换到 UTF-8，或使用 **Windows Terminal** / PowerShell 7（默认 UTF-8）；
- 设置 `DECFAN_LANG=en` 或使用 `--lang en`，让输出为英文。

另外，命令行解析由 `clap` 提供，因此 `--help` 的选项说明本身为英文，参数语法错误信息也仅英文（这是已知限制）；子命令自身的输出、`config` 提示、错误信息与 Web 界面均支持中英双语。

### 开发、测试与发布

```bash
cargo test --locked                 # 单元测试 + 模拟 BMC 集成测试
cargo clippy --locked --all-targets -- -D warnings
cargo fmt --all --check
cargo build --release --locked
```

- 集成测试 `tests/mock_bmc.rs` 在本地 UDP 端口启动一个进程内模拟 BMC（完整实现 Open Session / RAKP 1–4 / 加密会话 / SDR 仓库 / 传感器 / 风扇命令记录），验证加密套件 3 与 17 的握手与命令、错误密码与套件不匹配、风扇全组/单路/预设命令序列、传感器过滤与格式，以及 Web 路由的 Host/Origin 校验与端到端 API 调用。
- 面向真机的可选测试位于 `tests/real_bmc.rs`，默认标记 `#[ignore]`，普通 `cargo test` 不会连接真实服务器，凭据只从环境变量读取且不会打印。先运行只读验证：

  ```bash
  DECFAN_HOST=192.168.1.100 DECFAN_USER=root DECFAN_PASSWORD=... \
    cargo test --test real_bmc -- --ignored --nocapture real_bmc_read_only
  ```

  写入测试需要额外设置 `DECFAN_WRITE_TEST=1`，会把全部风扇设为 45%、把 `Fan_3` 设为 50%，并在结束时（包括 panic）通过 `AutoModeGuard` 自动发送“恢复自动模式”命令：

  ```bash
  DECFAN_WRITE_TEST=1 DECFAN_HOST=192.168.1.100 DECFAN_USER=root DECFAN_PASSWORD=... \
    cargo test --test real_bmc -- --ignored --nocapture --test-threads 1 real_bmc_write_cycle
  ```
- 目录结构：
  - `src/ipmi/`：RMCP+ 会话、加解密与完整性校验
  - `src/sdr.rs`：SDR 仓库读取、传感器解析与格式化
  - `src/bmc.rs`：高层 BMC 操作（风扇、预设、传感器）
  - `src/cli.rs`、`src/config.rs`、`src/i18n.rs`、`src/preset.rs`、`src/open.rs`、`src/web.rs`
  - `src/assets/`：内嵌的 Web 前端（`index.html`、`style.css`、`app.js`）
- CI（GitHub Actions）：在四个原生 runner 上运行 `fmt`、`clippy`、`test`、`build`——`windows-latest`（x64 msvc）、`windows-11-arm`（arm64 msvc）、`ubuntu-latest`（x86_64 musl）、`ubuntu-24.04-arm`（aarch64 musl）。
- 发布：推送形如 `v0.1.0` 的 tag（必须与 `Cargo.toml` 的版本一致）会自动运行测试、构建四平台压缩包（内含可执行文件、`README.md`、`LICENSE`）、生成 `SHA256SUMS` 并创建 GitHub Release。

### 已知限制

- `clap` 自动生成的 `--help` 与参数语法错误仅英文；`decfan` 自有输出支持中英双语。
- 传感器仅在点击“立即刷新”或执行 `decfan sensors` 时读取，不做自动轮询（与原版对齐）。
- Web 界面没有用户认证与 HTTPS，仅适合本机或受信网络使用。
- IPMI 2.0 规范下用户名最长 16 字节、RAKP 密码最长 20 字节；超出的密码在认证时按规范截断为前 20 字节。
- 仅支持加密套件 3 与 17，且只面向戴尔 iDRAC 的 Dell OEM 风扇控制命令（`0x30 0x30`），不适用于其他厂商服务器。
- 服务器重启进入 BIOS/生命周期控制器的某些阶段时风扇可能自动回到 BMC 控制，这是 BMC 行为，与本工具无关。

### 致谢与许可

- 功能、预设、传感器过滤规则、界面文案与交互流程均参考 **zzccchen/DellEmcFansController**（<https://github.com/zzccchen/DellEmcFansController>，Apache-2.0）。原作者署名予以保留。
- RMCP+ 协议细节（报文布局、RAKP 流程、AES-CBC 填充、HMAC 截断与完整性尾部）对照了 `ipmitool` 的 `lanplus` 实现。
- 本项目基于 Apache License 2.0 发布，见 [LICENSE](LICENSE)。

---

## English Documentation

`decfan` is a pure-Rust rewrite of [zzccchen/DellEmcFansController](https://github.com/zzccchen/DellEmcFansController): a **single executable** that bundles a CLI and an embedded web UI, talking **native IPMI over LAN (RMCP+ / lanplus)** directly to Dell iDRAC BMCs — **no external `ipmitool` required**.

Supported platforms: Windows (x64 / arm64) and Linux (x64 / arm64, musl static). Feature parity with the original tool: all-fans speed control, per-fan speed control, restore automatic mode, the 5 original presets, the 8-column sensor table, opening the iDRAC web console, the web UI, and importing the legacy `config.ini`.

- Credits: functionality, presets and interaction design are derived from **zzccchen's** [DellEmcFansController](https://github.com/zzccchen/DellEmcFansController) (Apache-2.0). The original author's credit is retained.
- Repository: <https://github.com/Megumi-Kato-Luo/dell-fans-controller-rs>
- License: [Apache-2.0](LICENSE), see [LICENSE](LICENSE).

> ⚠️ **Disclaimer**: This tool sends fan-control commands directly to your BMC. Use at your own risk. First validate connectivity and the protocol with the read-only command (`decfan sensors`), then perform write operations carefully; when testing writes, prefer higher speeds (e.g. 40–50% or above) and keep an eye on temperatures. See [Safety notes](#safety-notes).

### Features

- **Pure-Rust protocol stack**: RMCP+ session handling, Open Session, RAKP 1–4, AES-CBC-128 encryption and HMAC integrity — cipher suites **3** (HMAC-SHA1, default) and **17** (HMAC-SHA256).
- **Single binary**: CLI and web UI live in the same executable. The frontend is hand-written HTML/CSS/JS compiled into the binary; no Node.js or other toolchain needed.
- **Four targets**: Windows x64, Windows arm64 (MSVC), Linux x64, Linux arm64 (static musl).
- **Parity with the original**:
  - All fans: `0x30 0x30 0x01 0x00` (disable auto) + `0x30 0x30 0x02 0xff 0xNN`
  - One fan: disable auto first, then `0x30 0x30 0x02 0x0N 0xNN` (N = 0..5)
  - Restore auto: `0x30 0x30 0x01 0x01`
  - Five original presets (applied per fan as "disable auto + single-fan set", exactly like the original — not the `0xff` all-fans command)
  - 8-column sensor table (Sensor / Reading / Unit / Status / Fault Low / Warn Low / Warn High / Fault High). Sensors whose name or unit contains `Temp`, `RPM`, `Voltage` or `Current` (case-sensitive, matching the original `Contains` filter over each whole `ipmitool sensor` line, so rows like `Fan1 … RPM` are kept) are shown; readings and thresholds use 3 decimals; status codes are `ok` / `nc` / `cr` / `nr` / `na`
  - Manual sensor refresh (no background polling by design)
  - Open the iDRAC web console (`http://<host>/`; on Linux without a graphical session the URL is printed instead)
- **Bilingual UI**: Chinese / English, following the system or browser language by default and switchable at any time.
- **Credential hygiene**: passwords are never accepted as command-line arguments and are not persisted unless explicitly requested; on Linux the config file is mode `0600`.

### Installation

#### Prebuilt binaries

Download the archive for your platform from [Releases](https://github.com/Megumi-Kato-Luo/dell-fans-controller-rs/releases). Each archive contains the executable plus `README.md` and `LICENSE`:

| Platform | Archive | Executable |
| --- | --- | --- |
| Windows x64 | `decfan-<version>-windows-x64.zip` | `decfan.exe` |
| Windows arm64 | `decfan-<version>-windows-arm64.zip` | `decfan.exe` |
| Linux x64 (static musl) | `decfan-<version>-linux-x64.tar.gz` | `decfan` |
| Linux arm64 (static musl) | `decfan-<version>-linux-arm64.tar.gz` | `decfan` |

Every release also ships a `SHA256SUMS` file (verify with `sha256sum -c SHA256SUMS` on Linux or `Get-FileHash` in PowerShell on Windows).

On Linux, run `chmod +x decfan` and place it in a directory on your `PATH` (e.g. `~/.local/bin` or `/usr/local/bin`).

#### Build from source

Requires Rust **1.85+** (edition 2024):

```bash
git clone https://github.com/Megumi-Kato-Luo/dell-fans-controller-rs.git
cd dell-fans-controller-rs
cargo build --release --locked
# output: target/release/decfan (target\release\decfan.exe on Windows)
```

Cross/target builds:

```bash
rustup target add x86_64-unknown-linux-musl aarch64-unknown-linux-musl
cargo build --release --locked --target x86_64-unknown-linux-musl
cargo build --release --locked --target aarch64-unknown-linux-musl
```

There are no C dependencies, so the musl targets build and run natively on the matching Linux architectures.

### Quick start

```bash
# 1. Save the BMC address and user name (no password is stored)
decfan config set --host 192.168.1.100 --user root

# 2. Provide the password via environment variable or interactive prompt (no echo)
#    Linux / macOS:
export DECFAN_PASSWORD='your-ipmi-password'
#    Windows PowerShell:
#    $env:DECFAN_PASSWORD = 'your-ipmi-password'
#    Or simply run a command and type the password at the prompt.

# 3. Read-only check first: handshake, authentication and sensor decoding
decfan sensors

# 4. Fan control
decfan set 45                 # all fans at 45% (all-fans command)
decfan set --fan 0 40         # Fan_1 only at 40%
decfan preset one-left        # apply the "One Node Mode (L)" preset
decfan reset                  # restore automatic fan control

# 5. Web UI and iDRAC console
decfan web                    # default http://127.0.0.1:8080/
decfan open                   # open http://<host>/ in the default browser
```

> Environment variables also work directly: `DECFAN_HOST=192.168.1.100 DECFAN_USER=root DECFAN_PASSWORD=... decfan sensors`.

### Command reference

```
decfan [GLOBAL OPTIONS] <COMMAND>
```

| Command | Description |
| --- | --- |
| `sensors` | Read and print the 8-column sensor table |
| `set [--fan <0-5>] <PERCENT>` | Set all fans or one fan; `PERCENT` must be **10–100** |
| `reset` | Restore automatic fan control |
| `preset [NAME]` | List presets when `NAME` is omitted or `list`; otherwise apply the preset |
| `open` | Open `http://<host>/` (iDRAC web console) in the default browser |
| `config show` | Show the config path and effective settings (never prints secrets) |
| `config set [--host H] [--user U] [--cipher-suite 3\|17] [--save-password] [--clear-password]` | Update the saved configuration; passwords cannot be passed as arguments |
| `config import-ini <PATH>` | Import IP and user name from the legacy `config.ini` (**password is not imported**) |
| `web [--listen <ADDR>]` | Start the embedded web UI, default `127.0.0.1:8080` |
| `about` | Show version, license and original-author credit |

Global options (accepted before or after the subcommand):

| Option | Description |
| --- | --- |
| `--host <HOST>` | BMC host name or IP (overrides `DECFAN_HOST` and the config file) |
| `--user <USER>` | IPMI user name (overrides `DECFAN_USER` and the config file) |
| `--cipher-suite <3\|17>` | RMCP+ cipher suite, default 3 |
| `--lang <zh\|en\|auto>` | UI language, default `auto` (follows system / `DECFAN_LANG`) |

Fan indices: `--fan 0` is `Fan_1` and `--fan 5` is `Fan_6`; omitting `--fan` uses the all-fans command.

Dell OEM commands sent to the BMC (NetFn `0x30`, Cmd `0x30`):

| Operation | Command sequence |
| --- | --- |
| All fans | `01 00` (disable auto) → `02 ff NN` |
| One fan | `01 00` (disable auto) → `02 0N NN`, N = 0..5 |
| Preset | The one-fan sequence repeated for every fan (each fan disables auto first) |
| Restore auto | `01 01` |

The allowed speed range is strictly 10–100. Out-of-range values (e.g. `decfan set 5` or `decfan set 101`) fail with an error and are **never clamped or truncated**.

### Built-in presets

| Key | Original label | Chinese label | Fans 1–6 speed (%) |
| --- | --- | --- | --- |
| `silent` | Silent Mode | 静音模式 | 15 / 15 / 15 / 15 / 15 / 15 |
| `one-left` | One Node Mode (L) | 单节点模式（左） | 25 / 40 / 30 / 25 / 20 / 20 |
| `one-right` | One Node Mode (R) | 单节点模式（右） | 20 / 20 / 25 / 30 / 40 / 25 |
| `two-eco` | Two Node Mode (ECO) | 双节点模式（节能） | 15 / 23 / 20 / 20 / 23 / 15 |
| `two-125w` | Two Node Mode (125W) | 双节点模式（125W） | 25 / 40 / 30 / 30 / 40 / 25 |

`decfan preset <name>` accepts both the key and the original English label, case-insensitively (e.g. `"One Node (L)"`, `one-left` and `left` all work).

### Configuration and environment variables

Configuration file locations:

- **Windows**: `%APPDATA%\decfan\config.toml`
- **Linux**: `$XDG_CONFIG_HOME/decfan/config.toml` (when `XDG_CONFIG_HOME` is set), otherwise `~/.config/decfan/config.toml`

TOML fields (all optional):

```toml
host = "192.168.1.100"
username = "root"
# password = "..."   # only present after `decfan config set --save-password`
cipher_suite = 3
```

**Precedence** (non-secret values): CLI flags > environment variables > config file > defaults (cipher suite 3, language auto). `decfan` ships **no default credentials**.

| Environment variable | Purpose |
| --- | --- |
| `DECFAN_HOST` | BMC host name or IP |
| `DECFAN_USER` | IPMI user name |
| `DECFAN_PASSWORD` | IPMI password (highest precedence) |
| `DECFAN_CIPHER_SUITE` | `3` or `17` |
| `DECFAN_LANG` | `zh`, `en` or `auto` |

**Password precedence**: `DECFAN_PASSWORD` > interactive prompt (no echo; pressing Enter reuses a saved password when one exists) > saved password. Passwords are **never** accepted as command-line arguments.

- `decfan config set --save-password`: prompts without echo and saves the password (if `DECFAN_PASSWORD` is set, that value is used instead; stored as plain text, file mode `0600`, directory `0700` on Linux).
- `decfan config set --clear-password`: removes any saved password.
- `decfan config show`: prints the config path, host, user name, cipher suite, language, and whether a password is saved / `DECFAN_PASSWORD` is set. It never prints secret values.
- Non-interactive runs (CI, redirected stdin) never prompt; provide `DECFAN_PASSWORD` or a saved password instead. `decfan web` resolves its configuration (including the password) at startup, not on the first request.

**Migrating from the original tool**:

```bash
decfan config import-ini "C:\path\to\DellEmcFansController\config.ini"
```

Only `ip` and `user` from the `[ipmi]` section are imported; a `password` stored in the legacy file is **not** imported. Then provide the password as above, validate with `decfan sensors`, and control fans with `decfan set` / `decfan preset`. The original `ipmitool.exe` and its bundled default credentials are no longer needed.

### Web UI

```bash
decfan web                              # listens on 127.0.0.1:8080 only
decfan web --listen 127.0.0.1:9000      # change the port
decfan web --listen 0.0.0.0:8080        # expose on the LAN (prints a warning)
```

- By default it only listens on loopback `127.0.0.1:8080`. When `--listen` binds a non-loopback address, a security warning is printed in the selected language at startup.
- The page provides: the sensor table (with a manual "Refresh Now" button), an all-fans slider and "Set Fans Speed", per-fan sliders for Fan_1–Fan_6 with individual "Apply" buttons, "Reset to Auto Mode", the 5 preset buttons, "Open iDRAC Web Console", and a Chinese/English toggle.
- The initial language comes from `--lang` / `DECFAN_LANG` / the system locale (`lang` in `/api/info`); the top-right button switches it live without using browser storage.
- The web process caches parsed SDR sensor descriptors for 300 seconds; subsequent refreshes only re-read sensor values. The cache is rebuilt when it expires or `decfan web` restarts.
- **Access controls**:
  - Every request must carry an allowed `Host` header: `localhost`, `127.0.0.1`, `[::1]`, or an IP literal (LAN IPs are allowed so `--listen 0.0.0.0` can be reached by IP). **Non-IP host names are rejected** (DNS rebinding protection).
  - `POST` requests must carry an `Origin` header that equals `http://<Host>` exactly, otherwise `403` is returned; no CORS headers are emitted.
  - All static assets and APIs are embedded in the binary: no external CDN, no telemetry.
- ⚠️ The web UI has **no login of its own**: anyone who can reach the port can change fan speeds. Keep the default loopback listener unless you really need remote access; exposing `--listen` on an untrusted network is at your own risk (use a firewall / VPN).
- All BMC operations in the web server run on the blocking thread pool and are serialized with a mutex so concurrent sessions cannot interfere with each other.

### Safety notes

1. **Read-only first**: the first time you connect to a real server, run `decfan sensors` to verify the handshake, authentication and sensor readings before changing fan speeds.
2. **Fan speed changes are real hardware writes**: speeds that are too low can overheat a server under load. Start write tests at higher speeds (e.g. 40–50%+) and watch the temperature sensors.
3. **Settings do not revert automatically**: manual fan mode persists until `decfan reset`, a BMC reboot or a power cycle; a crash or disconnect does not restore automatic mode (the test helper type `AutoModeGuard` exists only for controlled write tests).
4. **Credentials**: prefer `DECFAN_PASSWORD` or the interactive prompt. Environment variables are visible to processes of the same user — avoid leaving them set on shared machines. `--save-password` stores the password as plain text in the config file (`0600` on Linux). Never commit the config file, `DECFAN_PASSWORD` or logs to version control.
5. **Verification scope**: the RMCP+ messages and algorithms were checked against `ipmitool`'s lanplus implementation and are exercised by automated tests against an in-process mock BMC (full handshake for suites 3 and 17, encrypted commands, fan command sequences, SDR/sensors and Close Session). The project has not yet been validated on your specific server model — please validate on real hardware first.
6. Only cipher suites **3** and **17** are supported; IPMI 1.5 / plaintext RMCP, serial and local KCS interfaces are not implemented.

### Windows console and Chinese text

`decfan` writes Chinese text as UTF-8. In legacy `cmd.exe` / conhost windows whose code page is not UTF-8 (e.g. 936), Chinese may appear garbled. Either:

- run `chcp 65001` first to switch to UTF-8, or use **Windows Terminal** / PowerShell 7 (UTF-8 by default);
- set `DECFAN_LANG=en` or pass `--lang en` to use English output.

In addition, argument parsing is provided by `clap`, so the generated `--help` text and argument syntax errors are English-only (a known limitation). Subcommand output, config prompts, error messages and the web UI are bilingual.

### Development, testing and releases

```bash
cargo test --locked                 # unit tests + mock-BMC integration tests
cargo clippy --locked --all-targets -- -D warnings
cargo fmt --all --check
cargo build --release --locked
```

- `tests/mock_bmc.rs` starts an in-process mock BMC on a local UDP port (implementing Open Session / RAKP 1–4 / encrypted active sessions / the SDR repository / sensors / fan command recording). It verifies handshakes and commands for cipher suites 3 and 17, wrong passwords and suite mismatches, all-fans / single-fan / preset command sequences, sensor filtering and formatting, plus the web routes' Host/Origin checks and end-to-end API calls.
- Optional real-hardware tests live in `tests/real_bmc.rs` and are marked `#[ignore]`, so a normal `cargo test` never contacts a live server. Credentials are read from environment variables only and are never printed. Run the read-only validation first:

  ```bash
  DECFAN_HOST=192.168.1.100 DECFAN_USER=root DECFAN_PASSWORD=... \
    cargo test --test real_bmc -- --ignored --nocapture real_bmc_read_only
  ```

  The write test additionally requires `DECFAN_WRITE_TEST=1`. It sets all fans to 45%, sets `Fan_3` to 50%, and always restores automatic mode at the end (including on panic) through `AutoModeGuard`:

  ```bash
  DECFAN_WRITE_TEST=1 DECFAN_HOST=192.168.1.100 DECFAN_USER=root DECFAN_PASSWORD=... \
    cargo test --test real_bmc -- --ignored --nocapture --test-threads 1 real_bmc_write_cycle
  ```
- Layout:
  - `src/ipmi/`: RMCP+ session, encryption and integrity
  - `src/sdr.rs`: SDR repository reads, sensor parsing and formatting
  - `src/bmc.rs`: high-level BMC operations (fans, presets, sensors)
  - `src/cli.rs`, `src/config.rs`, `src/i18n.rs`, `src/preset.rs`, `src/open.rs`, `src/web.rs`
  - `src/assets/`: embedded web frontend (`index.html`, `style.css`, `app.js`)
- CI (GitHub Actions): `fmt`, `clippy`, `test` and `build` run on four native runners — `windows-latest` (x64 msvc), `windows-11-arm` (arm64 msvc), `ubuntu-latest` (x86_64 musl), and `ubuntu-24.04-arm` (aarch64 musl).
- Releases: pushing a tag such as `v0.1.0` (it must match the version in `Cargo.toml`) runs the tests, builds archives for all four platforms (executable + `README.md` + `LICENSE`), generates `SHA256SUMS`, and creates a GitHub Release.

### Known limitations

- `clap`'s generated `--help` and argument syntax errors are English-only; `decfan`'s own output is bilingual.
- Sensors are only read when you press "Refresh Now" or run `decfan sensors`; there is no automatic polling (matching the original).
- The web UI has no user authentication and no HTTPS; it is intended for local or trusted-network use.
- Per IPMI 2.0, user names are limited to 16 bytes and RAKP passwords are truncated to the first 20 bytes during authentication.
- Only cipher suites 3 and 17 are supported, and fan control targets Dell iDRAC OEM fan commands (`0x30 0x30`); other vendors' servers are not supported.
- On some Dell servers the BMC may take fan control back automatically at certain stages (e.g. during BIOS or Lifecycle Controller phases); that is BMC behavior, not something this tool controls.

### Credits and license

- Features, presets, the sensor filter, UI wording and interaction flow follow **zzccchen/DellEmcFansController** (<https://github.com/zzccchen/DellEmcFansController>, Apache-2.0). The original author's credit is retained.
- RMCP+ protocol details (packet layout, RAKP flow, AES-CBC padding, HMAC truncation and integrity trailers) were cross-checked against `ipmitool`'s `lanplus` implementation.
- Licensed under the Apache License 2.0 — see [LICENSE](LICENSE).
