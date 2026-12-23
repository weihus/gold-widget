# 金价挂件

Windows 10/11 桌面挂件，显示 Au99.99、伦敦金或人民币折算价。卡片显示分时走势，迷你条只显示报价与状态。

## Windows 使用

正式安装版从 [GitHub Releases](https://github.com/weihus/gold-widget/releases) 获取。若尚无发布版本，当前只有开发版或本地预览版。

- 在通知区域右键挂件图标打开设置、切换鼠标穿透或退出；**F6** 也可打开设置。
- **F2** 切换形态，**F3** 切换主题，**F4** 切换品种，**Ctrl+Alt+G** 默认显示／隐藏。
- 启用签名更新的安装版启动后会检查更新，随后每六小时检查一次。有新版只在托盘提示；点击「有更新」或设置里的「检查更新」，确认后才下载、验证签名并安装。单文件预览版不会尝试自行覆盖。

## 开发

```sh
npm ci
npm run tauri dev
npm test
cargo test --locked --all-targets
cargo test --manifest-path src-tauri/Cargo.toml --locked --all-targets
```

Windows 原生开发需 Node.js LTS、Rust MSVC 工具链、MSVC Build Tools 和 WebView2。没有可用的 WSLg 时可运行 `npm run dev`，在浏览器访问 `http://localhost:1420/` 和 `http://localhost:1420/settings.html`；系统托盘和更新不在浏览器预览中运行。

安装包制作、签名保管和升级验收见 [Windows 发布与更新](docs/Windows发布与更新.md)。
