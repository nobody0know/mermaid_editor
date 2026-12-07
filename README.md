# Mermaid Editor

**简体中文** · [English](README.en.md)

用 Rust 编写的桌面应用，可打开 Markdown 中的 Mermaid 图块，在画布上编辑流程图，或直接修改 Mermaid 源码。应用使用 egui/eframe 和纯 Rust 渲染器，启动后可离线使用。

## 界面截图

以下截图使用简体中文界面和「图书预约」演示文档。英文界面截图见 [English README](README.en.md#screenshots)。

### 流程图

![流程图画布中选中了“有可用副本？”节点，右侧可编辑节点标签和形状](assets/screenshots/flowchart.png)

### 时序图

![时序图展示读者、预约服务和馆藏系统的消息交互，右侧可编辑选中的分支条件](assets/screenshots/sequence.png)

### 状态图

![馆藏状态图展示在架、已预约和已借出三个状态，右侧可编辑选中的迁移标签](assets/screenshots/state.png)

### 设置

![设置窗口包含语言、主题、流程图连线方式、元素间距和独立坐标文件选项](assets/screenshots/settings.png)

## 启动

需要 Rust 1.91 或更新版本。Linux 需要可用的 X11 或 Wayland 桌面、OpenGL 驱动及文件对话框服务 `xdg-desktop-portal`。预览和图片导出优先使用系统字体，缺少字体时可用内置字体渲染常见拉丁字符。含中文的标签需要系统安装中文字体。

```sh
cargo run --locked
```

也可以在启动时打开文件。

```sh
cargo run --locked -- path/to/document.md
```

发布版可执行文件由 `cargo build --release --locked` 生成，位于 `target/release/mermaid-editor`，Windows 上扩展名为 `.exe`。

设置保存在可执行文件旁边的 `mermaid-editor.conf`。程序目录需要有写入权限。首次使用新版且同目录尚无配置时，应用会读取原用户目录中的配置，下次应用设置时写入新位置。

Linux 桌面可使用仓库里的启动器和图标。安装到当前用户目录的示例如下，桌面环境的 `PATH` 需包含 `~/.local/bin`。

```sh
install -Dm755 target/release/mermaid-editor "$HOME/.local/bin/mermaid-editor"
install -Dm644 assets/mermaid-editor.png "${XDG_DATA_HOME:-$HOME/.local/share}/icons/hicolor/256x256/apps/mermaid-editor.png"
install -Dm644 assets/mermaid-editor.desktop "${XDG_DATA_HOME:-$HOME/.local/share}/applications/mermaid-editor.desktop"
```

## Windows 便携版

将 ZIP 解压到可写目录后运行 `mermaid-editor.exe`，或将 Markdown 文件拖到窗口。发布包面向 Windows 10/11 x64，运行时需要可用的 OpenGL 驱动。

在安装了 MinGW-w64 x64 交叉编译器及 binutils（含 `windres` 和 `ar`）的 Linux 上可复现构建。

```sh
rustup target add x86_64-pc-windows-gnu
CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc \
  cargo build --release --locked --target x86_64-pc-windows-gnu
```

交叉编译产物位于 `target/x86_64-pc-windows-gnu/release/mermaid-editor.exe`。

## GitHub Actions 构建产物

推送到 `main`、提交面向 `main` 的拉取请求、推送 `v` 或 `V` 开头的标签、发布 GitHub Release，或手动运行 **Build packages**，都会构建 Linux x64 和 Windows x64 发布版。从运行页面的 **Artifacts** 下载 `mermaid-editor-linux-x64.tar.gz` 或 `mermaid-editor-windows-x64.zip`，校验值见构建任务摘要。Linux 包在 Ubuntu 24.04 上构建，包含启动器和图标。[构建记录](https://github.com/nobody0know/mermaid_editor/actions/workflows/build.yml)

发布 Release 时，工作流会把两个包自动附到该版本的 **Assets**。为已有 Release 补传时，在 `main` 上手动运行 **Build packages**，并在 `release_tag` 中填入原标签。工作流会按该标签对应的源码构建，上传缺少的附件。[发布列表](https://github.com/nobody0know/mermaid_editor/releases)

## 编辑和导出

1. 点击 **Open…** 或将 UTF-8 Markdown 文件拖入窗口。侧栏列出所有 Mermaid 代码块及其行号。直接启动会打开内置示例。
2. 在 **Canvas** 里拖动节点，双击空白处添加节点，拖动空白处平移，滚轮缩放。右键节点可用 **Add next node** 或 **Add previous node** 创建节点并自动连线，也可连接已有节点或删除当前节点。选中节点即可改标签和形状。选中连线可以改标签、线型或删除。**Auto layout** 按当前方向重新排列节点。
3. 在 **Source** 修改当前代码块，在 **Preview** 查看渲染结果。使用 **Undo** 和 **Redo** 可以在当前图块内撤销或重做。
4. 点击 **Save Markdown** 将修改写回原文件，或使用 **Save as…** 另存副本。应用保留正文和未编辑的代码块。**Export** 可将当前图块导出为 `.mmd`、`.svg` 或 `.png`，也可复制 Mermaid 源码。

点击工具栏中的 **Settings** 可以切换 English 或简体中文，选择浅色、深色或蓝图主题，并设置紧凑、适中或宽松的元素间距。点击 **Apply** 后立即生效，重启会恢复选择。主题用于应用、画布、预览和图片导出，Mermaid 中显式指定的节点颜色会保留。间距设置会更新流程图的自动布局，已手动固定的节点保留坐标。图中文字由 Markdown 源码决定。

流程图画布支持常见 `flowchart` 和 `graph` 语法，包括方向、九种节点形状、常用线型、边标签和链式连线。导入的标签可以用 `<br/>` 换行。以 `classDef` 定义并用 `:::类名` 应用的注解，可以使用十六进制颜色、边框宽度和虚线边框。画布编辑后会将单行 `init` 指令保留在 Mermaid 源码中，画布本身使用应用的布局。

复杂流程图会将回路的返回线与主流程分开，并为跨层连线和标签留出通道。大型图首次打开时从流程入口开始显示，点击 **Fit canvas** 可以查看全图。

在 **Settings → Flowchart routing** 中可选择平滑曲线、直角折线或直线优先。默认优先用一条平滑曲线连接。三种方式都会优先避开节点，并比较图两侧的外围路线，减少跨层线和回路线与其他连线的交叉。选择会自动保存，并用于画布、预览及 SVG／PNG 导出。

`stateDiagram`、`stateDiagram-v2` 和 `sequenceDiagram` 会直接打开画布。点选元素后，在右侧编辑标签并点击 **Apply label**。时序图支持编辑参与者、消息、分支条件、注释和参与者分组标题。要新建条件片段，先选中第一条消息，再点 **Add condition…**，选择片段类型和最后一条消息并填写条件。要拆分现有分支，点选新分支的第一条消息，再使用 **Add else before message…** 或相应的 `and`、`option` 按钮。点击片段标题框可编辑首段条件，点击分隔线左端可为无文字的分支补写条件。

在状态图中，拖动状态节点或起始、结束标记时，相关箭头和标签随鼠标实时更新，松手后写入位置。拖动迁移说明可以沿所属箭头调整位置，也可以向线的任一侧稍作偏移。选中手动调整过的元素后，可点击 **Reset position** 恢复自动摆放。复合状态内部的节点和标记使用自动布局。类图及带子图的复杂流程图可在 **Source** 编辑，预览和导出取决于内置渲染器的兼容范围。

在状态图画布中选中状态，点击 **删除状态** 或按 Delete／Backspace，可同时删除该状态及其关联迁移。可以用 **撤销** 一次恢复。

拖拽位置默认写入 Mermaid 注释。启用 **设置 → 将元素坐标保存到独立文件** 后，保存 `example.md` 时，手动坐标会存到同目录的 `example.md.mermaid-layout`。节点、连线、标签和条件等内容改动仍写入 Markdown；纯位置改动只保存到布局文件。已有的坐标注释会在下次保存时迁移，关闭设置再保存可恢复内嵌方式。再次打开 Markdown 会自动读取同名布局文件，“另存为”会为新文件保存一份布局。移动或分享文档时，可一并带上布局文件。若在外部编辑 Mermaid 块，应用只会为源码仍匹配的块恢复位置。SVG 和 PNG 使用画布坐标，其他 Mermaid 渲染器按自己的布局规则处理 `.mmd` 和 Markdown。

## 快捷键

| 快捷键 | 操作 |
| --- | --- |
| Ctrl/⌘+O | 打开 Markdown |
| Ctrl/⌘+S | 保存 Markdown |
| Ctrl/⌘+Shift+S | 另存为 |
| Ctrl/⌘+Z | 撤销 |
| Ctrl/⌘+Shift+Z | 重做 |
| N | 在画布添加节点 |
| Delete / Backspace | 删除所选流程图节点或连线，或删除所选状态 |
| Esc | 取消选择和连线操作 |

交互参考 [Mermaid Visual Editor](https://github.com/saketkattu/mermaid-visual-editor)。
