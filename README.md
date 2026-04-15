- [win-notchi](#win-notchi)
  - [演示网站](#演示网站)
  - [安装](#安装)
    - [系统要求](#系统要求)
  - [基本功能](#基本功能)
  - [使用教程](#使用教程)
    - [日常使用](#日常使用)
    - [显隐和退出](#显隐和退出)
  - [实现原理](#实现原理)
    - [Hook 系统](#hook-系统)
    - [会话发现](#会话发现)
    - [终端跳转](#终端跳转)
    - [窗口行为](#窗口行为)
    - [技术栈](#技术栈)
  - [从源码构建](#从源码构建)
  - [在 WSL 中使用](#在-wsl-中使用)
    - [1.启动 win-notchi](#1启动-win-notchi)
    - [2.执行脚本](#2执行脚本)
    - [3.启动 claude](#3启动-claude)

# win-notchi

Windows 版 Claude Code 悬浮监控面板，灵感来自 macOS 刘海屏。以胶囊形状悬停在屏幕顶部，实时显示所有 Claude Code 会话状态，支持直接在面板中审批权限请求、回答问题，以及一键跳转到对应终端窗口。

![状态: 胶囊收起](./docs/pill.png)

![状态: 面板展开](./docs/panel.png)

## 演示网站

https://beta.cxmuc.com/Elliot/demo

---

## 安装

从 [Releases](https://gitlab-internal.xinhulu.com/elliot/win-notchi/-/releases) 下载最新的 `win-notchi_x.x.x_x64-setup.exe`，双击安装即可。

安装后首次启动会自动将 Hook 写入 `~/.claude/settings.json`，并在通知区域（系统托盘）出现图标。**已运行中的 Claude Code 会话在软件启动后便会显示在胶囊中。**

### 系统要求

- Windows 10
- [Claude Code](https://claude.ai/code) CLI 已安装

---

## 基本功能

| 功能 | 说明 |
|------|------|
| 会话状态监控 | 显示所有活跃 Claude Code 会话的实时状态（运行中 / 空闲 / 等待审批 / 等待回答） |
| 权限审批 | Claude 发起 `PermissionRequest` 时面板自动弹出，显示工具名称和描述，点击 Allow / Deny 直接响应 |
| 问答响应 | Claude 通过 `AskUser` 发起询问时，可在面板中点击选项直接回答，无需切换终端 |
| 跳转终端 | 点击任意会话行，自动聚焦到该会话所在的终端窗口（支持 Windows Terminal、VSCode/Cursor 集成终端、ConPTY） |
| 自动展开/收起 | 有待处理请求时自动展开；Claude 完成任务后展开 10 秒提示"点击跳转查看详情"，之后自动收起 |
| Hook 自动管理 | 启动时写入 Hook 配置，退出时自动清理，不污染 Claude Code 设置 |

---

## 使用教程

### 日常使用

1. 启动 win-notchi（安装后会自动开机启动，或手动从开始菜单启动）
2. 正常使用 Claude Code，面板会自动感知会话状态
3. **胶囊状态**：鼠标悬停胶囊即可展开面板；离开后若无待处理请求则自动收起
4. **权限请求**：面板自动弹出，点击 **Allow** 或 **Deny**
5. **问题回答**：面板展示问题和选项，点击选项即可响应
6. **跳转终端**：点击会话行跳转到对应终端；Claude 完成后展开时也可点击跳转查看结果

### 显隐和退出

右键系统托盘图标可以控制软件显隐。退出。

或在展开面板中点击右下角 **Quit** 按钮。退出时自动从 `~/.claude/settings.json` 移除 Hook 配置。

---

## 实现原理

```
Claude Code                win-notchi
    │                          │
    │  HTTP Hook (localhost)   │
    ├─────────────────────────►│  接收事件：SessionStart / Stop /
    │                          │  PreToolUse / PermissionRequest /
    │  Hook Response           │  UserPromptSubmit / Notification ...
    │◄─────────────────────────┤
    │  (allow / deny / answer) │
```

### Hook 系统

win-notchi 在本机随机端口启动一个 HTTP 服务器，监听 Claude Code 的所有 [Hook 事件](https://docs.anthropic.com/claude-code/hooks)。启动时将 `http://localhost:{port}/hooks` 写入 `~/.claude/settings.json`，Claude Code 在每个生命周期节点向此地址 POST 事件。

对于阻塞性事件（`PermissionRequest`、`AskUser`），服务器挂起响应直到用户在面板中点击按钮，再返回 `allow` / `deny` / 答案文本。

### 会话发现

独立的发现协程每 5 秒扫描 `~/.claude/sessions/` 目录下的 JSONL 文件，解析会话元数据（PID、工作目录、会话名）并与 Hook 事件中的运行时状态合并，构成完整的 `SessionState`。

### 终端跳转

通过 Windows `CreateToolhelp32Snapshot` 从 Claude 进程 PID 向上遍历进程树，识别宿主终端类型：

- **Windows Terminal**：找到 `WindowsTerminal.exe` 的 HWND 后，枚举 `OpenConsole.exe` 子进程确定 Tab 索引，发送 `WM_SYSCOMMAND` 激活对应标签
- **VSCode / Cursor**：直接 `SetForegroundWindow` 激活编辑器窗口
- **ConHost / ConPTY**：通过 `AttachConsole` + `GetConsoleWindow` 定位控制台窗口

### 窗口行为

- `WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW`：悬浮窗不抢焦点、不显示任务栏图标
- `SetWindowRgn`：收起时设置 280px 胶囊形区域，两侧透明可点击穿透；展开时切换为全宽面板区域
- `WS_EX_LAYERED`：支持背景模糊（`backdrop-filter`）和透明度

### 技术栈

| 层 | 技术 |
|----|------|
| 前端 | React + TypeScript + Vite |
| 后端 | Rust (Tauri) |
| Windows API | `windows-rs` crate |
| 打包 | Tauri NSIS installer |

---

## 从源码构建

```bash
# 依赖：Node.js 18+、Rust stable、cargo-tauri
npm install
npx tauri build --bundles nsis
```

开发模式：

```bash
npx tauri dev
```


## 在 WSL 中使用

叠甲：Jump 大概率用不了，因为 jump 是根据 claude session pid 在进程树中寻找父进程窗口进行跳转的，win wsl 的系统隔离 pid 不一样

会话状态、Permission Request 和 Ask User Question 这些基本功能是没问题还能用的

### 1.启动 win-notchi
[下载](https://gitlab-internal.xinhulu.com/elliot/win-notchi/-/releases)安装最新版本，在 win 中启动软件，保证写入 hook 配置

### 2.执行脚本
在 wsl 中执行脚本完成两个系统的联通

```sh
vim winnotchi-wsl.sh
```

写入以下内容
```sh
# 允许 wsl 访问 win10 端口， 如果是 win11 + wsl2 则不用执行
powershell.exe -c 'New-NetFirewallRule -DisplayName "WSL" -Direction Inbound  -InterfaceAlias "vEthernet (WSL)"  -Action Allow' &&
powershell.exe -c 'Set-NetFirewallProfile -DisabledInterfaceAliases "vEthernet (WSL)"' &&

# 获取 win 主机 ip
winhome=$(wslpath $(powershell.exe -c "echo \$env:USERPROFILE" | tr -d '\r')) &&
echo $winhome &&
# 备份原先的 claude 配置
mv ~/.claude/settings.json ~/.claude/settings.json.bak &&

cp $winhome/.claude/settings.json ~/.claude/settings.json &&
winip=$(ip route | grep default | awk '{print $3}') &&

# 替换为 win ip
echo "s/localhost:9876/$winip:9876/g" &&
sed -i "s/localhost:9876/$winip:9876/g" ~/.claude/settings.json &&
cat ~/.claude/settings.json &&

mv ~/.claude/sessions ~/.claude/sessions-bak &&
ln -s $winhome/.claude/sessions ~/.claude/sessions &&

# 测试连通性
nc -zv $winip 9876
```

保存，新增执行权限
```sh
chmod +x winnotchi-wsl.sh
```

执行查看结果
```sh
./winnotchi-wsl.sh
```

如果能看到类似这种输出大概率没问题
```sh
Connection to 172.22.0.1 9876 port [tcp/*] succeeded!
```

### 3.启动 claude
执行 `claude` 应该就能看见 session 中新增一个会话