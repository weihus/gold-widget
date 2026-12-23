# Windows 发布与更新

发布渠道是 [GitHub Releases](https://github.com/weihus/gold-widget/releases)。Updater 从 GitHub 的 `releases/latest/download/latest.json` 读取 Windows x64 NSIS 更新。只接受比本机版本新的更新，并验证安装包签名及签名绑定的版本号。检查失败不会影响金价和设置。

## 1. 生成生产签名密钥（只做一次）

在维护者自己的 PowerShell 中运行。在交互提示中为私钥设密码，**不要把私钥或密码粘贴到对话**。密码与私钥请离线备份；之后所有能被旧版识别的正式更新都要用同一把私钥。试验密钥不得作为生产密钥。

```powershell
$keyDir = Join-Path $env:USERPROFILE '.gold-widget-signing'
New-Item -ItemType Directory -Force $keyDir | Out-Null
npm.cmd run tauri -- signer generate -w (Join-Path $keyDir 'updater.key')
```

`.pub` 文件是可公开的公钥。Tauri 更新签名不是 Windows Authenticode 签名；没有 Windows 代码签名证书时，系统仍可能显示未知发布者。不要为了安装关闭系统安全功能。

## 2. 构建签名 NSIS 安装包

### 在 CI 构建

配置仓库的 `windows-signing` Environment，添加变量 `TAURI_UPDATER_PUBLIC_KEY` 和 Secrets `TAURI_SIGNING_PRIVATE_KEY`、`TAURI_SIGNING_PRIVATE_KEY_PASSWORD`。私钥和公钥填写 Tauri 生成文件内容，密码填写生成时设置的值。建议给该 Environment 设置审批。只给你已核对的 `main` 分支运行 **Build signed Windows installer**，输入 `tauri.conf.json` 中的版本。

工作流只上传待校验的构建产物，不创建或修改公开 Release。将产物解包后，会看到版本化的 NSIS `.exe`、`.exe.sig` 和 `latest.json`。

### 在 Windows 本机手动构建

在已装好 Windows 编译工具的项目根目录运行 `npm.cmd ci`，在同一个 PowerShell 进程内加载签名密钥。不要把密码写进脚本或配置：

```powershell
$keyDir = Join-Path $env:USERPROFILE '.gold-widget-signing'
$secret = Read-Host '签名密码' -AsSecureString
$env:TAURI_SIGNING_PRIVATE_KEY = [IO.File]::ReadAllText((Join-Path $keyDir 'updater.key')).Trim()
$env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = [Net.NetworkCredential]::new('', $secret).Password
try {
    ./scripts/package-windows.ps1 -PublicKeyPath (Join-Path $keyDir 'updater.key.pub')
} finally {
    Remove-Item Env:TAURI_SIGNING_PRIVATE_KEY, Env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD -ErrorAction SilentlyContinue
}
```

产物在 `release/v<版本>/`。签名完成后不要修改安装包字节，也不要单独替换 `latest.json` 中的版本或签名来「修复」发布，应重新打包签名。

## 3. 发布及验收

1. 先确保 GitHub 上的源码提交与实际构建内容一致，再为它创建相同版本的 `vX.Y.Z` 标签和 **草稿 Release**。将 `.exe`、`.exe.sig` 与 `latest.json` 一起上传，确认三者属于同一次构建；确认后再发布。首个安装版需要用户手动安装，旧的单文件预览版不会被自动迁移。
2. 下一次更新必须递增版本号并继续用同一私钥。用隔离的 Windows 账户或虚拟机先装旧版，修改形态、主题和位置。发布新版后，从旧版托盘或设置页点「检查更新」，取消一次确认不下载；再确认安装，核对重启后的版本、设置及窗口位置。
3. 测一次断网，检查失败时旧版仍能使用。用隔离测试发布验证签名不匹配时拒绝安装，不要往生产 Release 上传损坏的包。测试完成前不宣称升级流程已通过。
4. 测量发布用安装包体积，Windows 上空闲观察 CPU 与内存（包括关联的 WebView2 进程），并保留实测记录。
