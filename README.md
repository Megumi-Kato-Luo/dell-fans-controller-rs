# decfan — Dell 服务器风扇调速工具（Rust 重写版）

[中文](#中文文档) | [English](#english-documentation)

`decfan` 是 [zzccchen/DellEmcFansController](https://github.com/zzccchen/DellEmcFansController) 的纯 Rust 重写版本：**单个可执行文件**同时提供**原生桌面窗口**、命令行工具与内嵌 Web 界面，通过**原生 IPMI over LAN（RMCP+ / lanplus）**直接控制戴尔服务器（iDRAC）风扇转速，**不依赖外部 `ipmitool`**。

支持 Windows（x64 / arm64）与 Linux（x64 / arm64），功能与原版 1:1 对齐：全部风扇调速、单路风扇调速、恢复自动模式、5 个原版预设、传感器表格、打开 iDRAC 网页、桌面 GUI / Web 界面，以及原版 `config.ini` 导入。不带任何参数启动（或执行 `decfan gui`）即打开桌面窗口，带子命令时仍是原来的命令行工具；首次启动会引导在设置页填写 BMC 地址、用户名和密码，无需先编辑配置文件。

- 作者署名：功能、预设与交互设计源自 **zzccchen** 的 [DellEmcFansController](https://github.com/zzccchen/DellEmcFansController) 原版项目（Apache-2.0）。
- 项目仓库：<https://github.com/Megumi-Kato-Luo/dell-fans-controller-rs>
- 许可证：[Apache-2.0](LICENSE)，详见 [LICENSE](LICENSE)。

> ⚠️ **免责声明**：本工具会直接向服务器 BMC 发送风扇控制命令，使用风险自负。请先在真机上用只读命令（`decfan sensors`）确认连接与协议正常，再谨慎进行写入操作；测试写入时建议使用较高转速（如 40–50% 以上）并随时观察温度。详见[安全须知](#安全须知)。

---

## 中文文档

### 功能特性

- **纯 Rust 协议栈**：自行实现 RMCP+ 会话、Open Session、RAKP 1–4、AES-CBC-128 加密与 HMAC 完整性校验；支持加密套件 **3**（HMAC-SHA1，默认）与 **17**（HMAC-SHA256）。
- **单二进制 + 桌面窗口**：GUI、CLI 与 Web UI 均在同一个可执行文件内。桌面窗口由 `tao` + `wry` 调用系统 WebView（Windows WebView2 / Linux WebKitGTK 4.1）创建，加载内嵌的同一套本地 Web 界面（仅监听 `127.0.0.1` 临时端口）；前端为手写 HTML/CSS/JS，编译时嵌入，无需 Node.js 或任何前端构建工具链。
- **GUI 设置页**：窗口内“设置”对话框可填写/修改 BMC 主机、用户名、密码、加密套件并可勾选“保存密码”（默认不落盘）；环境变量或命令行固定的项在界面中只读并给出提示。未配置时自动弹出设置引导；点击“打开 iDRAC 网页”时由系统默认浏览器打开。
- **四平台支持**：Windows x64、Windows arm64（MSVC）、Linux x64、Linux arm64（GNU）。Linux 桌面窗口需要系统提供 WebKitGTK 4.1（`libwebkit2gtk-4.1-0`）与 GTK 3；Windows 需要 WebView2 Runtime（Windows 11 及新版 Windows 10 已自带）。仍可通过 `--no-default-features` 构建不含 GUI 的纯 CLI 版本。
- **功能与原版对齐**：
  - 全组风扇调速：`0x30 0x30 0x01 0x00`（关闭自动）+ `0x30 0x30 0x02 0xff 0xNN`
  - 单路风扇调速：每次先关闭自动再 `0x30 0x30 0x02 0x0N 0xNN`（N=0..5）
  - 恢复自动模式：`0x30 0x30 0x01 0x01`
  - 5 个原版预设（对每路风扇逐路执行“关闭自动 + 单路设置”，与原版一致，不是 `0xff` 全组命令）
  - 传感器 8 列表格（名称 / 读数 / 单位 / 状态 / Fault下限 / 警告下限 / 警告上限 / Fault上限），保留名称或单位中包含 `Temp`、`RPM`、`Voltage`、`Current` 的传感器（区分大小写，对应原版对整行 `ipmitool sensor` 输出的 `Contains` 过滤，因此 `Fan1 … RPM` 之类也会保留），读数与阈值保留 3 位小数，`ok`/`nc`/`cr`/`nr`/`na` 状态缩写
  - 手动刷新传感器（不做后台自动轮询）
  - 打开 iDRAC 网页（`http://<host>/`；Linux 无图形环境时打印 URL）
- **双语界面**：中文 / English，默认跟随系统 locale，可在窗口/Web 界面随时切换并写入配置文件（被 `--lang` / `DECFAN_LANG` 固定时仅本次生效）。
- **凭据安全**：密码绝不通过命令行参数传入；默认不落盘，只有显式选择“保存密码”/`--save-password` 才保存；Linux 上配置文件权限为 `0600`；设置接口不会回传密码。

### 安装

#### 下载预编译二进制

在 [Releases](https://github.com/Megumi-Kato-Luo/dell-fans-controller-rs/releases) 页面下载对应平台的包：

| 平台 | 包名 | 说明 |
| --- | --- | --- |
| Windows x64 | `decfan-<version>-windows-x64.zip` | 解压得到 `decfan.exe`（附 `README.md`、`LICENSE`） |
| Windows arm64 | `decfan-<version>-windows-arm64.zip` | 解压得到 `decfan.exe` |
| Linux x64 | `decfan_<version>_amd64.deb` 或 `decfan-<version>-linux-x64.tar.gz` | deb 安装到 `/usr/bin/decfan` 并带桌面菜单项；tar.gz 为便携版 |
| Linux arm64 | `decfan_<version>_arm64.deb` 或 `decfan-<version>-linux-arm64.tar.gz` | 同上 |

每个 Release 附带 `SHA256SUMS` 校验和文件，可用 `sha256sum -c SHA256SUMS`（Linux）或 `Get-FileHash`（Windows PowerShell）校验。

**运行依赖**：

- **Windows**：桌面窗口依赖系统 WebView2 Runtime（Windows 11 与新版 Windows 10 已内置；若窗口无法创建，请安装 Microsoft Edge WebView2 Evergreen Runtime）。CLI 子命令不需要 WebView2。
- **Linux deb**：自动安装依赖 `libwebkit2gtk-4.1-0` 与 `libgtk-3-0`（或 `libgtk-3-0t64`），`sudo apt install ./decfan_<version>_amd64.deb`（arm64 同理）。
- **Linux tar.gz**：先手动安装 `libwebkit2gtk-4.1-0` 与 `libgtk-3-0`（Ubuntu 24.04 为 `libgtk-3-0t64`），再 `chmod +x decfan` 放到 `PATH`（如 `~/.local/bin` 或 `/usr/local/bin`）。无图形环境时 CLI 子命令仍可正常使用。

#### 从源码构建

需要 Rust **1.85+**（使用 edition 2024）：

```bash
git clone https://github.com/Megumi-Kato-Luo/dell-fans-controller-rs.git
cd dell-fans-controller-rs
cargo build --release --locked
# 产物：target/release/decfan（Windows 为 target\release\decfan.exe）
```

- **Linux 构建依赖**（默认启用 `gui` feature）：`libwebkit2gtk-4.1-dev`、`libgtk-3-dev`（以及 `pkg-config`、C 编译器）。
  ```bash
  sudo apt-get install -y libwebkit2gtk-4.1-dev libgtk-3-dev
  ```
- **纯 CLI 构建（不含桌面窗口）**：`cargo build --release --locked --no-default-features`。此模式不链接 WebKitGTK/WebView2，可在 Linux 上使用 musl 静态目标：
  ```bash
  rustup target add x86_64-unknown-linux-musl aarch64-unknown-linux-musl
  cargo build --release --locked --no-default-features --target x86_64-unknown-linux-musl
  ```
  此时无参数运行会提示该构建不含 GUI；请使用 `web` 子命令或 CLI 子命令。

### 快速开始

```bash
# 0. 桌面窗口：双击可执行文件，或直接运行 decfan / decfan gui
#    首次启动若未配置，会自动弹出“设置”对话框，填写主机、用户名、密码即可
decfan gui

# 1. 也可继续使用命令行：保存 BMC 地址与用户名（密码不落盘）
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
decfan [全局选项] [命令]
```

不带命令（或执行 `decfan gui`）时打开桌面窗口。

| 命令 | 说明 |
| --- | --- |
| `gui` | 打开桌面窗口（默认行为，等同于不带命令） |
| `sensors` | 读取并打印传感器表格（8 列） |
| `set [--fan <0-5>] <PERCENT>` | 设置全部风扇或单路风扇转速，`PERCENT` 范围 **10–100** |
| `reset` | 恢复 BMC 自动风扇控制 |
| `preset [NAME]` | 省略 `NAME` 或传入 `list` 时列出预设；否则应用指定预设 |
| `open` | 在默认浏览器中打开 `http://<host>/`（iDRAC 网页） |
| `config show` | 显示配置文件路径与当前生效设置（不显示任何密码） |
| `config set [--host H] [--user U] [--cipher-suite 3\|17] [--save-password] [--clear-password]` | 修改并保存配置；密码不能通过命令行参数传入 |
| `config import-ini <PATH>` | 从原版 `config.ini` 导入 IP 与用户名（**不导入密码**） |
| `web [--listen <ADDR>]` | 仅启动内嵌 Web 界面（不打开桌面窗口），默认 `127.0.0.1:8080` |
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
# password = "..."   # 仅在显式保存密码后才存在
cipher_suite = 3
# lang = "zh"        # 在 GUI/Web 界面切换语言后写入；省略则跟随系统 locale
```

**取值优先级**（非密码项）：命令行参数 > 环境变量 > 配置文件 > 默认值（加密套件 3、语言 auto）。`decfan` **不提供任何默认凭据**。在 GUI / Web 设置页中，被命令行参数或环境变量固定的项显示为只读，保存时不会覆盖配置文件里的对应字段。

| 环境变量 | 说明 |
| --- | --- |
| `DECFAN_HOST` | BMC 主机名或 IP |
| `DECFAN_USER` | IPMI 用户名 |
| `DECFAN_PASSWORD` | IPMI 密码（优先级最高） |
| `DECFAN_CIPHER_SUITE` | `3` 或 `17` |
| `DECFAN_LANG` | `zh`、`en` 或 `auto` |

**密码来源优先级**：`DECFAN_PASSWORD` > GUI/Web 设置页本次运行输入的密码 > 已保存密码（CLI 中为：`DECFAN_PASSWORD` > 交互输入 > 已保存密码）。密码**绝不**作为命令行参数出现。

- **GUI / Web 设置页**：密码框留空表示沿用当前生效密码，勾选框只决定是否写入配置文件。填写新密码并勾选“保存密码”时写入配置文件；不勾选时只保留在进程内存中并移除磁盘上的旧密码；留空但勾选时把当前生效密码写入配置文件（若没有任何密码可用则报错）；留空且不勾选时仅本次运行继续使用当前密码，并移除磁盘上的保存副本（重启后不再保留）。`DECFAN_PASSWORD` 存在时密码输入框禁用，以环境变量为准。
- `decfan config set --save-password`：隐藏输入并保存密码（若已设置 `DECFAN_PASSWORD` 则直接使用该值；密码以明文写入配置文件，Linux 上文件权限 `0600`、目录 `0700`）。
- `decfan config set --clear-password`：删除已保存的密码。
- `decfan config show`：只显示配置路径、主机、用户名、加密套件、语言，以及“是否已保存密码 / 是否设置了 `DECFAN_PASSWORD`”，不会打印任何密码内容。
- 在非交互环境（如 CI、重定向输入）下不会提示输入密码，必须通过 `DECFAN_PASSWORD`、已保存密码或（GUI / Web 的）设置页提供。桌面窗口与 `decfan web` 启动时**不再要求**配置完整：缺少主机、用户名或密码时仍可启动，并在界面中引导填写。

**从原版迁移**：

```bash
decfan config import-ini "C:\path\to\DellEmcFansController\config.ini"
```

只读取 `config.ini` 中 `[ipmi]` 段的 `ip` 与 `user` 两项；原版文件里可能以明文保存的 `password` **不会**被导入。导入后按上面方式提供密码，先 `decfan sensors` 验证，再用 `decfan set` / `decfan preset` 控制风扇。原版自带的 `ipmitool.exe` 与默认凭据均不再需要。

### 桌面窗口（GUI）

```bash
decfan            # 不带子命令：打开桌面窗口
decfan gui        # 同上
```

- 桌面窗口由 `tao` 创建原生窗口、`wry` 嵌入系统 WebView，页面来自同一个可执行文件内嵌的 Web UI；本地 HTTP 服务只绑定 `127.0.0.1` 的临时端口，并沿用相同的 `Host`/`Origin` 校验。
- 顶栏 **“设置”** 打开连接设置对话框：BMC 主机、IPMI 用户名、IPMI 密码、加密套件（3 / 17）、是否保存密码。对话框会显示配置文件路径；若配置文件读取/解析有误会显示提示。
- **未配置引导**：首次启动（或缺少主机/用户名/密码）时自动弹出设置对话框，并在传感器区域提示尚未配置；此时读取传感器或控制风扇会得到明确的“未配置”错误，而不会崩溃或使用默认凭据。
- **环境变量/命令行固定**：`DECFAN_HOST`、`DECFAN_USER`、`DECFAN_CIPHER_SUITE`、`DECFAN_PASSWORD`（或 `--host`、`--user`、`--cipher-suite`）固定的字段在设置页中只读，不会写回配置文件。
- 顶栏 **“打开 iDRAC 网页”** 在桌面窗口中通过后端在系统默认浏览器打开 `http://<host>/`。
- 切换语言会同时更新界面并写入配置文件的 `lang` 字段（被 `--lang` / `DECFAN_LANG` 固定时仅本次运行生效）。
- Windows 双击启动时会自动隐藏随程序创建的独立控制台窗口；从终端启动时保留控制台输出。
- 需要系统 WebView：Windows 为 WebView2 Runtime，Linux 为 WebKitGTK 4.1 + GTK 3。

### Web 界面

```bash
decfan web                              # 仅监听 127.0.0.1:8080
decfan web --listen 127.0.0.1:9000      # 修改端口
decfan web --listen 0.0.0.0:8080        # 对局域网开放（会打印警告）
```

- 默认只监听回环地址 `127.0.0.1:8080`。使用 `--listen` 绑定非回环地址时，程序启动时会打印中/英文安全警告。
- 页面功能：传感器表格（手动“立即刷新”）、全部风扇滑块与“设置全部风扇”、6 路单风扇滑块与逐路“应用”、“恢复自动模式”、5 个预设按钮、“打开 iDRAC 网页”、“设置”对话框、中/英文切换按钮。
- 设置对话框与桌面窗口共用同一套后端与配置逻辑；不完整配置也可启动 `decfan web` 并在浏览器中完成设置。密码不会由任何接口回传，`/api/settings` 只返回 `has_password` / `password_saved` / 各字段是否被固定等标记。
- 语言默认取自 `--lang` / `DECFAN_LANG` / 配置文件 / 系统 locale（`/api/info` 中的 `lang`）；点击页面右上角按钮可即时切换并持久化到配置文件（被固定时除外），不使用浏览器存储。
- Web 进程内会缓存 SDR 传感器描述符（TTL 300 秒）；之后每次刷新只重新读取传感器读数。修改设置或 SDR 缓存过期后会重新扫描。
- **访问控制**：
  - 所有请求必须携带允许的 `Host`：`localhost`、`127.0.0.1`、`[::1]`，或任意 IP 字面量（含局域网 IP，用于 `--listen 0.0.0.0` 时通过本机 IP 访问）。**非 IP 的域名会被拒绝**（防御 DNS rebinding）。
  - `POST` 请求（包括控制风扇、修改设置、切换语言）必须携带与 `http://<Host>` 完全一致的 `Origin` 头，否则返回 `403`；不返回 CORS 许可头。
  - 静态资源与 API 均内嵌在二进制中，无外部 CDN、无遥测。
- ⚠️ Web 界面**自身没有登录认证**：任何能访问该端口的设备都可以控制风扇转速，并可在设置页修改 BMC 连接信息（包括输入/保存新的 BMC 密码）。除非确有需要，请保持默认的回环监听；在不可信网络上开放 `--listen` 风险自负（建议配合防火墙 / VPN）。
- Web 端的所有 BMC 操作都在后台线程池中执行，并通过互斥锁串行化，避免并发会话互相干扰。

### 安全须知

1. **先只读，后写入**：首次连接真机时，先运行 `decfan sensors` 确认握手、认证与传感器读数正常，再执行风扇控制。
2. **风扇转速设置会真实写入硬件**：过低转速在负载下可能导致服务器过热。测试写入时请从较高转速（如 40–50% 以上）开始，并同时关注温度传感器。
3. **设置不会自动恢复**：手动风扇模式会一直保持到执行 `decfan reset`、重启 BMC 或服务器断电；程序崩溃或断开连接不会自动恢复自动模式（仅测试辅助类型 `AutoModeGuard` 用于受控写入测试）。
4. **凭据**：推荐使用 `DECFAN_PASSWORD` 环境变量或交互式输入；环境变量对同用户进程可见，请勿在共享机器上长期保留。`--save-password` 或 GUI/Web 设置页勾选“保存密码”会把密码明文写入配置文件（Linux 下权限 `0600`）；不勾选则只保存在进程内存中。不要把配置文件、`DECFAN_PASSWORD` 或日志提交到版本库。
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
cargo build --release --locked      # 默认含桌面窗口（Linux 需 WebKitGTK/GTK3 开发包）
cargo build --release --locked --no-default-features   # 纯 CLI（不含 GUI）
```

- 集成测试 `tests/mock_bmc.rs` 在本地 UDP 端口启动一个进程内模拟 BMC（完整实现 Open Session / RAKP 1–4 / 加密会话 / SDR 仓库 / 传感器 / 风扇命令记录），验证加密套件 3 与 17 的握手与命令、错误密码与套件不匹配、风扇全组/单路/预设命令序列、传感器过滤与格式，以及 Web 路由的 Host/Origin 校验、端到端 API 调用、设置接口的保存/密码分层/环境固定/不泄露密码与语言持久化。单元测试还覆盖配置与密码分层、固定项不覆盖、配置文件 `0600` 权限等。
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
  - `src/cli.rs`、`src/config.rs`、`src/i18n.rs`、`src/preset.rs`、`src/open.rs`、`src/web.rs`、`src/gui.rs`
  - `src/assets/`：内嵌的 Web 前端（`index.html`、`style.css`、`app.js`）与窗口图标（`icon.png`、`icon.rgba`）
- CI（GitHub Actions）：在四个原生 runner 上运行 `fmt`、`clippy`、`test`、`build`——`windows-latest`（x64 msvc）、`windows-11-arm`（arm64 msvc）、`ubuntu-latest`（x86_64 gnu）、`ubuntu-24.04-arm`（aarch64 gnu）；Linux 任务安装 `libwebkit2gtk-4.1-dev` 与 `libgtk-3-dev`，并额外检查 `--no-default-features` 纯 CLI 构建。
- 发布：推送形如 `v0.2.0` 的 tag（必须与 `Cargo.toml` 的版本一致）会自动运行测试、构建 Windows zip 与 Linux tar.gz + deb（`amd64` / `arm64`，内含可执行文件、桌面菜单项、图标、`README.md`、`LICENSE`）、生成 `SHA256SUMS`（含 `.deb`）并创建 GitHub Release。

### 已知限制

- `clap` 自动生成的 `--help` 与参数语法错误仅英文；`decfan` 自有输出与 GUI/Web 界面支持中英双语。
- 传感器仅在点击“立即刷新”或执行 `decfan sensors` 时读取，不做自动轮询（与原版对齐）。
- 桌面窗口依赖系统 WebView（Windows WebView2 / Linux WebKitGTK 4.1）；缺少运行时或处于无图形环境时无法打开窗口，可用 `decfan web` 或 CLI 子命令（或 `--no-default-features` 构建纯 CLI 版本）。
- Web 界面与桌面窗口内的本地界面没有用户登录认证与 HTTPS，仅适合本机或受信网络使用。
- IPMI 2.0 规范下用户名最长 16 字节、RAKP 密码最长 20 字节；超出的密码在认证时按规范截断为前 20 字节。
- 仅支持加密套件 3 与 17，且只面向戴尔 iDRAC 的 Dell OEM 风扇控制命令（`0x30 0x30`），不适用于其他厂商服务器。
- 服务器重启进入 BIOS/生命周期控制器的某些阶段时风扇可能自动回到 BMC 控制，这是 BMC 行为，与本工具无关。

### 致谢与许可

- 功能、预设、传感器过滤规则、界面文案与交互流程均参考 **zzccchen/DellEmcFansController**（<https://github.com/zzccchen/DellEmcFansController>，Apache-2.0）。原作者署名予以保留。
- RMCP+ 协议细节（报文布局、RAKP 流程、AES-CBC 填充、HMAC 截断与完整性尾部）对照了 `ipmitool` 的 `lanplus` 实现。
- 本项目基于 Apache License 2.0 发布，见 [LICENSE](LICENSE)。

---

## English Documentation

`decfan` is a pure-Rust rewrite of [zzccchen/DellEmcFansController](https://github.com/zzccchen/DellEmcFansController): a **single executable** that provides a **native desktop window**, a CLI and an embedded web UI, talking **native IPMI over LAN (RMCP+ / lanplus)** directly to Dell iDRAC BMCs — **no external `ipmitool` required**.

Supported platforms: Windows (x64 / arm64) and Linux (x64 / arm64). Feature parity with the original tool: all-fans speed control, per-fan speed control, restore automatic mode, the 5 original presets, the 8-column sensor table, opening the iDRAC web console, the desktop GUI / web UI, and importing the legacy `config.ini`. Launching without arguments (or running `decfan gui`) opens the desktop window, while passing a subcommand keeps the original CLI. On first launch the settings dialog guides you through the BMC host, user name and password — no need to edit a config file first.

- Credits: functionality, presets and interaction design are derived from **zzccchen's** [DellEmcFansController](https://github.com/zzccchen/DellEmcFansController) (Apache-2.0). The original author's credit is retained.
- Repository: <https://github.com/Megumi-Kato-Luo/dell-fans-controller-rs>
- License: [Apache-2.0](LICENSE), see [LICENSE](LICENSE).

> ⚠️ **Disclaimer**: This tool sends fan-control commands directly to your BMC. Use at your own risk. First validate connectivity and the protocol with the read-only command (`decfan sensors`), then perform write operations carefully; when testing writes, prefer higher speeds (e.g. 40–50% or above) and keep an eye on temperatures. See [Safety notes](#safety-notes).

### Features

- **Pure-Rust protocol stack**: RMCP+ session handling, Open Session, RAKP 1–4, AES-CBC-128 encryption and HMAC integrity — cipher suites **3** (HMAC-SHA1, default) and **17** (HMAC-SHA256).
- **Single binary + desktop window**: GUI, CLI and web UI live in the same executable. The desktop window is created with `tao` + `wry` on top of the system webview (Windows WebView2 / Linux WebKitGTK 4.1) and loads the same embedded local web UI (bound to an ephemeral `127.0.0.1` port). The frontend is hand-written HTML/CSS/JS compiled into the binary; no Node.js or frontend toolchain needed.
- **GUI settings dialog**: the in-window "Settings" dialog lets you view and edit the BMC host, user name, password and cipher suite, with an optional "Save password" checkbox (off by default). Fields pinned by environment variables or CLI flags are shown read-only with a hint. An unconfigured start opens the settings dialog automatically; "Open iDRAC Web Console" launches the system default browser.
- **Four targets**: Windows x64, Windows arm64 (MSVC), Linux x64, Linux arm64 (GNU). The Linux desktop window needs WebKitGTK 4.1 (`libwebkit2gtk-4.1-0`) and GTK 3 from the system; Windows needs the WebView2 Runtime (included in Windows 11 and current Windows 10). A CLI-only build without GUI is still available via `--no-default-features`.
- **Parity with the original**:
  - All fans: `0x30 0x30 0x01 0x00` (disable auto) + `0x30 0x30 0x02 0xff 0xNN`
  - One fan: disable auto first, then `0x30 0x30 0x02 0x0N 0xNN` (N = 0..5)
  - Restore auto: `0x30 0x30 0x01 0x01`
  - Five original presets (applied per fan as "disable auto + single-fan set", exactly like the original — not the `0xff` all-fans command)
  - 8-column sensor table (Sensor / Reading / Unit / Status / Fault Low / Warn Low / Warn High / Fault High). Sensors whose name or unit contains `Temp`, `RPM`, `Voltage` or `Current` (case-sensitive, matching the original `Contains` filter over each whole `ipmitool sensor` line, so rows like `Fan1 … RPM` are kept) are shown; readings and thresholds use 3 decimals; status codes are `ok` / `nc` / `cr` / `nr` / `na`
  - Manual sensor refresh (no background polling by design)
  - Open the iDRAC web console (`http://<host>/`; on Linux without a graphical session the URL is printed instead)
- **Bilingual UI**: Chinese / English, following the system locale by default, switchable at any time in the window/web UI and persisted to the config file (unless pinned by `--lang` / `DECFAN_LANG`).
- **Credential hygiene**: passwords are never accepted as command-line arguments and are not persisted unless you explicitly use "Save password" / `--save-password`; on Linux the config file is mode `0600`, and the settings API never returns a password.

### Installation

#### Prebuilt binaries

Download the package for your platform from [Releases](https://github.com/Megumi-Kato-Luo/dell-fans-controller-rs/releases):

| Platform | Package | Notes |
| --- | --- | --- |
| Windows x64 | `decfan-<version>-windows-x64.zip` | contains `decfan.exe` plus `README.md` and `LICENSE` |
| Windows arm64 | `decfan-<version>-windows-arm64.zip` | contains `decfan.exe` |
| Linux x64 | `decfan_<version>_amd64.deb` or `decfan-<version>-linux-x64.tar.gz` | the deb installs `/usr/bin/decfan` plus a desktop entry; the tarball is portable |
| Linux arm64 | `decfan_<version>_arm64.deb` or `decfan-<version>-linux-arm64.tar.gz` | same as above |

Every release also ships a `SHA256SUMS` file (verify with `sha256sum -c SHA256SUMS` on Linux or `Get-FileHash` in PowerShell on Windows).

**Runtime requirements**:

- **Windows**: the desktop window uses the system WebView2 Runtime (included in Windows 11 and current Windows 10; if the window cannot be created, install the Microsoft Edge WebView2 Evergreen Runtime). CLI subcommands do not need WebView2.
- **Linux deb**: pulls in `libwebkit2gtk-4.1-0` and `libgtk-3-0` (or `libgtk-3-0t64`) automatically; install with `sudo apt install ./decfan_<version>_amd64.deb` (or the arm64 package).
- **Linux tar.gz**: install `libwebkit2gtk-4.1-0` and `libgtk-3-0` first (on Ubuntu 24.04 the latter is `libgtk-3-0t64`), then `chmod +x decfan` and place it on your `PATH` (e.g. `~/.local/bin` or `/usr/local/bin`). CLI subcommands still work without a graphical session.

#### Build from source

Requires Rust **1.85+** (edition 2024):

```bash
git clone https://github.com/Megumi-Kato-Luo/dell-fans-controller-rs.git
cd dell-fans-controller-rs
cargo build --release --locked
# output: target/release/decfan (target\release\decfan.exe on Windows)
```

- **Linux build dependencies** (the default `gui` feature): `libwebkit2gtk-4.1-dev` and `libgtk-3-dev` (plus `pkg-config` and a C compiler).
  ```bash
  sudo apt-get install -y libwebkit2gtk-4.1-dev libgtk-3-dev
  ```
- **CLI-only build (no desktop window)**: `cargo build --release --locked --no-default-features`. This mode does not link WebKitGTK/WebView2 and can use static musl targets on Linux:
  ```bash
  rustup target add x86_64-unknown-linux-musl aarch64-unknown-linux-musl
  cargo build --release --locked --no-default-features --target x86_64-unknown-linux-musl
  ```
  Running it without arguments reports that the build has no GUI support; use `web` or the CLI subcommands instead.

### Quick start

```bash
# 0. Desktop window: double-click the executable, or run decfan / decfan gui.
#    On first launch the Settings dialog opens automatically if not configured.
decfan gui

# 1. Or use the CLI: save the BMC address and user name (no password is stored)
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
decfan [GLOBAL OPTIONS] [COMMAND]
```

Running without a command (or `decfan gui`) opens the desktop window.

| Command | Description |
| --- | --- |
| `gui` | Open the desktop window (the default when no command is given) |
| `sensors` | Read and print the 8-column sensor table |
| `set [--fan <0-5>] <PERCENT>` | Set all fans or one fan; `PERCENT` must be **10–100** |
| `reset` | Restore automatic fan control |
| `preset [NAME]` | List presets when `NAME` is omitted or `list`; otherwise apply the preset |
| `open` | Open `http://<host>/` (iDRAC web console) in the default browser |
| `config show` | Show the config path and effective settings (never prints secrets) |
| `config set [--host H] [--user U] [--cipher-suite 3\|17] [--save-password] [--clear-password]` | Update the saved configuration; passwords cannot be passed as arguments |
| `config import-ini <PATH>` | Import IP and user name from the legacy `config.ini` (**password is not imported**) |
| `web [--listen <ADDR>]` | Start only the embedded web UI (no desktop window), default `127.0.0.1:8080` |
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
# password = "..."   # only present after a password is explicitly saved
cipher_suite = 3
# lang = "zh"        # written when the language is switched in the GUI/web UI; omitted follows the system locale
```

**Precedence** (non-secret values): CLI flags > environment variables > config file > defaults (cipher suite 3, language auto). `decfan` ships **no default credentials**. In the GUI / web settings dialog, fields pinned by a CLI flag or environment variable are read-only and saving does not overwrite the corresponding config file fields.

| Environment variable | Purpose |
| --- | --- |
| `DECFAN_HOST` | BMC host name or IP |
| `DECFAN_USER` | IPMI user name |
| `DECFAN_PASSWORD` | IPMI password (highest precedence) |
| `DECFAN_CIPHER_SUITE` | `3` or `17` |
| `DECFAN_LANG` | `zh`, `en` or `auto` |

**Password precedence**: `DECFAN_PASSWORD` > password entered in the GUI/web settings for this run > saved password (in the CLI: `DECFAN_PASSWORD` > interactive prompt > saved password). Passwords are **never** accepted as command-line arguments.

- **GUI / web settings dialog**: leaving the password field blank keeps the current effective password; the checkbox only controls whether it is written to the config file. A new password with "Save password" checked is written to the config file; without it, it stays in process memory only and any saved copy is removed. A blank field with "Save password" checked stores the current effective password (an error if none is available); a blank field unchecked keeps using the current password for this run only and removes any saved copy (so it is gone after a restart). When `DECFAN_PASSWORD` is set the password field is disabled and the environment variable wins.
- `decfan config set --save-password`: prompts without echo and saves the password (if `DECFAN_PASSWORD` is set, that value is used instead; stored as plain text, file mode `0600`, directory `0700` on Linux).
- `decfan config set --clear-password`: removes any saved password.
- `decfan config show`: prints the config path, host, user name, cipher suite, language, and whether a password is saved / `DECFAN_PASSWORD` is set. It never prints secret values.
- Non-interactive runs (CI, redirected stdin) never prompt; provide `DECFAN_PASSWORD`, a saved password, or use the GUI/web settings dialog. The desktop window and `decfan web` **no longer require** a complete configuration at startup: they start without a host, user name or password and guide you to fill them in the UI.

**Migrating from the original tool**:

```bash
decfan config import-ini "C:\path\to\DellEmcFansController\config.ini"
```

Only `ip` and `user` from the `[ipmi]` section are imported; a `password` stored in the legacy file is **not** imported. Then provide the password as above, validate with `decfan sensors`, and control fans with `decfan set` / `decfan preset`. The original `ipmitool.exe` and its bundled default credentials are no longer needed.

### Desktop window (GUI)

```bash
decfan            # no subcommand: open the desktop window
decfan gui        # same
```

- The desktop window uses `tao` for the native window and `wry` for the embedded system webview; the page comes from the same embedded web UI compiled into the executable. The local HTTP server binds only an ephemeral `127.0.0.1` port and keeps the same `Host`/`Origin` checks.
- The top-bar **Settings** button opens the connection settings dialog: BMC host, IPMI user name, IPMI password, cipher suite (3 / 17) and whether to save the password. The dialog shows the config file path and surfaces any config read/parse problem.
- **Unconfigured start**: on first launch (or whenever host/user/password is missing) the settings dialog opens automatically and the sensor area explains that the BMC connection is not configured. Reading sensors or changing fans then returns a clear "not configured" error instead of crashing or falling back to default credentials.
- **Pinned values**: fields fixed by `DECFAN_HOST`, `DECFAN_USER`, `DECFAN_CIPHER_SUITE`, `DECFAN_PASSWORD` (or `--host`, `--user`, `--cipher-suite`) are read-only in the dialog and are never written back to the config file.
- **Open iDRAC Web Console** in the desktop window calls the backend to open `http://<host>/` in the system default browser.
- Switching the language updates the UI and writes `lang` to the config file (unless pinned by `--lang` / `DECFAN_LANG`, in which case it applies to the current run only).
- On Windows, double-clicking the executable hides the dedicated console window created for it; launching from a terminal keeps console output visible.
- Requires the system webview: WebView2 Runtime on Windows, WebKitGTK 4.1 + GTK 3 on Linux.

### Web UI

```bash
decfan web                              # listens on 127.0.0.1:8080 only
decfan web --listen 127.0.0.1:9000      # change the port
decfan web --listen 0.0.0.0:8080        # expose on the LAN (prints a warning)
```

- By default it only listens on loopback `127.0.0.1:8080`. When `--listen` binds a non-loopback address, a security warning is printed in the selected language at startup.
- The page provides: the sensor table (with a manual "Refresh Now" button), an all-fans slider and "Set Fans Speed", per-fan sliders for Fan_1–Fan_6 with individual "Apply" buttons, "Reset to Auto Mode", the 5 preset buttons, "Open iDRAC Web Console", the **Settings** dialog, and a Chinese/English toggle.
- The settings dialog shares the same backend and config logic as the desktop window; `decfan web` can start with an incomplete configuration and be configured from the browser. No API ever returns the password: `/api/settings` exposes only `has_password`, `password_saved` and pinned/source flags.
- The initial language comes from `--lang` / `DECFAN_LANG` / the config file / the system locale (`lang` in `/api/info`); the top-right button switches it live and persists it to the config file (unless pinned), without using browser storage.
- The web process caches parsed SDR sensor descriptors for 300 seconds; subsequent refreshes only re-read sensor values. The cache is reset when settings change or the cache expires.
- **Access controls**:
  - Every request must carry an allowed `Host` header: `localhost`, `127.0.0.1`, `[::1]`, or an IP literal (LAN IPs are allowed so `--listen 0.0.0.0` can be reached by IP). **Non-IP host names are rejected** (DNS rebinding protection).
  - `POST` requests (fan control, settings changes and language switching) must carry an `Origin` header that equals `http://<Host>` exactly, otherwise `403` is returned; no CORS headers are emitted.
  - All static assets and APIs are embedded in the binary: no external CDN, no telemetry.
- ⚠️ The web UI has **no login of its own**: anyone who can reach the port can change fan speeds and edit the BMC connection settings in the settings dialog (including entering/saving a new BMC password). Keep the default loopback listener unless you really need remote access; exposing `--listen` on an untrusted network is at your own risk (use a firewall / VPN).
- All BMC operations in the web server run on the blocking thread pool and are serialized with a mutex so concurrent sessions cannot interfere with each other.

### Safety notes

1. **Read-only first**: the first time you connect to a real server, run `decfan sensors` to verify the handshake, authentication and sensor readings before changing fan speeds.
2. **Fan speed changes are real hardware writes**: speeds that are too low can overheat a server under load. Start write tests at higher speeds (e.g. 40–50%+) and watch the temperature sensors.
3. **Settings do not revert automatically**: manual fan mode persists until `decfan reset`, a BMC reboot or a power cycle; a crash or disconnect does not restore automatic mode (the test helper type `AutoModeGuard` exists only for controlled write tests).
4. **Credentials**: prefer `DECFAN_PASSWORD` or the interactive prompt. Environment variables are visible to processes of the same user — avoid leaving them set on shared machines. `--save-password` or checking "Save password" in the GUI/web settings stores the password as plain text in the config file (`0600` on Linux); leaving it unchecked keeps the password in process memory only. Never commit the config file, `DECFAN_PASSWORD` or logs to version control.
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
cargo build --release --locked      # desktop GUI by default (needs WebKitGTK/GTK3 dev packages on Linux)
cargo build --release --locked --no-default-features   # CLI only (no GUI)
```

- `tests/mock_bmc.rs` starts an in-process mock BMC on a local UDP port (implementing Open Session / RAKP 1–4 / encrypted active sessions / the SDR repository / sensors / fan command recording). It verifies handshakes and commands for cipher suites 3 and 17, wrong passwords and suite mismatches, all-fans / single-fan / preset command sequences, sensor filtering and formatting, plus the web routes' Host/Origin checks, end-to-end API calls, and the settings API (saving, password layering, pinned values, never leaking passwords, language persistence). Unit tests cover config/password layering, pinned fields not being overwritten, and config file `0600` permissions.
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
  - `src/cli.rs`, `src/config.rs`, `src/i18n.rs`, `src/preset.rs`, `src/open.rs`, `src/web.rs`, `src/gui.rs`
  - `src/assets/`: embedded web frontend (`index.html`, `style.css`, `app.js`) and window icons (`icon.png`, `icon.rgba`)
- CI (GitHub Actions): `fmt`, `clippy`, `test` and `build` run on four native runners — `windows-latest` (x64 msvc), `windows-11-arm` (arm64 msvc), `ubuntu-latest` (x86_64 gnu), and `ubuntu-24.04-arm` (aarch64 gnu); Linux jobs install `libwebkit2gtk-4.1-dev` and `libgtk-3-dev`, and an extra check builds `--no-default-features` (CLI only).
- Releases: pushing a tag such as `v0.2.0` (it must match the version in `Cargo.toml`) runs the tests, builds Windows zips and Linux tarballs + debs (`amd64` / `arm64`, with executable, desktop entry, icon, `README.md`, `LICENSE`), generates `SHA256SUMS` (including the `.deb` files), and creates a GitHub Release.

### Known limitations

- `clap`'s generated `--help` and argument syntax errors are English-only; `decfan`'s own output and the GUI/web UI are bilingual.
- Sensors are only read when you press "Refresh Now" or run `decfan sensors`; there is no automatic polling (matching the original).
- The desktop window relies on the system webview (WebView2 on Windows, WebKitGTK 4.1 on Linux); without the runtime or in a headless environment the window cannot open — use `decfan web`, the CLI subcommands, or a `--no-default-features` CLI build.
- The web UI and the local UI inside the desktop window have no user login and no HTTPS; they are intended for local or trusted-network use.
- Per IPMI 2.0, user names are limited to 16 bytes and RAKP passwords are truncated to the first 20 bytes during authentication.
- Only cipher suites 3 and 17 are supported, and fan control targets Dell iDRAC OEM fan commands (`0x30 0x30`); other vendors' servers are not supported.
- On some Dell servers the BMC may take fan control back automatically at certain stages (e.g. during BIOS or Lifecycle Controller phases); that is BMC behavior, not something this tool controls.

### Credits and license

- Features, presets, the sensor filter, UI wording and interaction flow follow **zzccchen/DellEmcFansController** (<https://github.com/zzccchen/DellEmcFansController>, Apache-2.0). The original author's credit is retained.
- RMCP+ protocol details (packet layout, RAKP flow, AES-CBC padding, HMAC truncation and integrity trailers) were cross-checked against `ipmitool`'s `lanplus` implementation.
- Licensed under the Apache License 2.0 — see [LICENSE](LICENSE).
