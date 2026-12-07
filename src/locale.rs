use std::borrow::Cow;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Language {
    #[default]
    English,
    Chinese,
}

impl Language {
    pub fn text(self, english: &str) -> &str {
        if self == Self::English {
            return english;
        }
        match english {
            "Mermaid Editor" => "Mermaid 编辑器",
            "Open…" => "打开…",
            "Open Markdown (Ctrl/⌘+O)" => "打开 Markdown（Ctrl/⌘+O）",
            "New" => "新建",
            "Empty diagram" => "空白图表",
            "Export" => "导出",
            "Mermaid (.mmd)" => "Mermaid 源码（.mmd）",
            "Vector image (.svg)" => "矢量图（.svg）",
            "Raster image (.png)" => "位图（.png）",
            "Copy Mermaid source" => "复制 Mermaid 源码",
            "Copied Mermaid source" => "已复制 Mermaid 源码",
            "Save as…" => "另存为…",
            "Save Markdown" => "保存 Markdown",
            "Unsaved changes" => "有未保存的修改",
            "No Mermaid diagrams" => "没有 Mermaid 图表",
            "Open Markdown containing a fenced mermaid code block, or create a new document." => {
                "请打开包含 Mermaid 代码块的 Markdown 文件，或新建文档。"
            }
            "Canvas" => "画布",
            "Source" => "源码",
            "Preview" => "预览",
            "Redo" => "重做",
            "Undo" => "撤销",
            "Canvas unavailable" => "画布不可用",
            "Preview unavailable" => "无法预览",
            "Save your changes?" => "保存修改？",
            "This Markdown document has unsaved diagram edits." => {
                "当前 Markdown 文档的图表有未保存的修改。"
            }
            "Save" => "保存",
            "Discard" => "放弃修改",
            "Cancel" => "取消",
            "Could not open" => "无法打开",
            "Could not read" => "无法读取",
            "Could not save" => "无法保存",
            "Could not export" => "无法导出",
            "Export failed" => "导出失败",
            "Saved" => "已保存",
            "Exported" => "已导出",
            "Could not save settings" => "无法保存设置",
            "Settings saved" => "已保存设置",
            "The file changed on disk. Use Save as to keep your draft." => {
                "磁盘上的文件已更改。请用“另存为”保留当前修改。"
            }
            "The layout file changed on disk. Use Save as to keep your draft." => {
                "磁盘上的布局文件已更改。请用“另存为”保留当前修改。"
            }
            "The document's diagram list has changed." => "文档中的图表列表已更改。",
            "The Markdown structure would change. The file was left untouched." => {
                "此次修改会改变 Markdown 结构，原文件已保留。"
            }
            "The canvas supports basic Mermaid flowcharts. Open Source to edit this diagram." => {
                "画布支持基础 Mermaid 流程图。请切换到“源码”编辑此图。"
            }
            "Add a flowchart header such as `flowchart LR` to use the canvas." => {
                "请添加 `flowchart LR` 等流程图声明，然后在画布中编辑。"
            }
            "Invalid image size" => "无效的图像尺寸",
            "Sequence diagram" => "时序图",
            "State diagram" => "状态图",
            "Flowchart" => "流程图",
            "+ Add node" => "+ 添加节点",
            "+ Add participant" => "+ 添加参与者",
            "+ Add state" => "+ 添加状态",
            "Delete state" => "删除状态",
            "No states" => "没有状态",
            "Use Add state to create a state." => "可点击“添加状态”创建状态。",
            "+ Add condition…" => "+ 添加条件…",
            "Fit canvas" => "适应画布",
            "Direction" => "方向",
            "Top to bottom" => "从上到下",
            "Bottom to top" => "从下到上",
            "Left to right" => "从左到右",
            "Right to left" => "从右到左",
            "Select a message to add a condition. Select a label to edit it. Ctrl/⌘ + scroll to zoom." => {
                "选中消息可添加条件，选中标签可编辑。按 Ctrl/⌘ 并滚动鼠标可缩放。"
            }
            "Drag a state or an initial/final marker to move it. Drag a label along its transition." => {
                "可拖动状态、起点和终点。迁移标签可沿所在的连线拖动。"
            }
            "Drag a label along its transition. Composite states use automatic layout. Drag the background to pan and scroll to zoom." => {
                "可沿连线拖动迁移标签。复合状态使用自动布局。拖动空白处可平移，滚动鼠标可缩放。"
            }
            "Right-click a node to add a connection. Drag to move a node or pan the canvas, and scroll to zoom." => {
                "右击节点可添加连线。拖动节点可移动，拖动空白处可平移，滚动鼠标可缩放。"
            }
            "Participant" => "参与者",
            "Initial state" => "起点",
            "Final state" => "终点",
            "State" => "状态",
            "Message" => "消息",
            "Transition" => "迁移",
            "Fragment condition" => "片段条件",
            "Note" => "注释",
            "Participant group" => "参与者分组",
            "Reset position" => "重置位置",
            "Label" => "标签",
            "Apply label" => "应用标签",
            "Select the recipient" => "请选择接收者",
            "Select the target state" => "请选择目标状态",
            "Select the target node" => "请选择目标节点",
            "Cancel connection" => "取消连线",
            "Add message to…" => "添加消息并连接到…",
            "Add transition to…" => "添加迁移并连接到…",
            "Fragment" => "片段类型",
            "Last message" => "最后一条消息",
            "Condition" => "条件",
            "Add" => "添加",
            "Auto layout" => "自动布局",
            "Node" => "节点",
            "Node label" => "节点标签",
            "Shape" => "形状",
            "Rectangle" => "矩形",
            "Rounded" => "圆角矩形",
            "Stadium" => "胶囊形",
            "Decision" => "判定菱形",
            "Circle" => "圆形",
            "Hexagon" => "六边形",
            "Database" => "数据库",
            "Subroutine" => "子程序",
            "Flag" => "旗形",
            "Connect to…" => "连接到…",
            "Connection" => "连线",
            "Edge label" => "连线标签",
            "Line style" => "线型",
            "Delete selected" => "删除所选元素",
            "Double-click to add a node" => "双击添加节点",
            "Add next node" => "添加后续节点",
            "Add previous node" => "添加前置节点",
            "Connect to existing node…" => "连接到已有节点…",
            "Delete node" => "删除节点",
            "Settings" => "设置",
            "Appearance" => "外观",
            "Theme" => "主题",
            "Light" => "浅色",
            "Dark" => "深色",
            "Blueprint" => "蓝图",
            "Language" => "语言",
            "English" => "英语",
            "Simplified Chinese" => "简体中文",
            "Element spacing" => "元素间距",
            "Save positions in a companion file" => "将元素坐标保存到独立文件",
            "Flowchart routing" => "流程图连线方式",
            "Smooth curves" => "平滑曲线",
            "Right-angle routes" => "直角折线",
            "Straight lines" => "直线优先",
            "Density" => "疏密程度",
            "Compact" => "紧凑",
            "Comfortable" => "适中",
            "Spacious" => "宽松",
            "Applies to automatic layout and new elements." => "用于自动布局和新添加的元素。",
            "Apply" => "应用",
            "Close" => "关闭",
            "Reset defaults" | "Reset to defaults" => "恢复默认设置",
            _ => english,
        }
    }

    pub fn diagram_count(self, count: usize) -> String {
        match self {
            Self::English if count == 1 => "1 diagram".into(),
            Self::English => format!("{count} diagrams"),
            Self::Chinese => format!("{count} 张图"),
        }
    }

    pub fn line_number(self, line: usize) -> String {
        match self {
            Self::English => format!("Line {line}"),
            Self::Chinese => format!("第 {line} 行"),
        }
    }

    pub fn element_counts(
        self,
        nodes: usize,
        node_kind: &str,
        links: usize,
        link_kind: &str,
    ) -> String {
        let count = |value, kind| match self {
            Self::English => {
                let noun = if value == 1 { singular(kind) } else { kind };
                format!("{value} {noun}")
            }
            Self::Chinese => {
                let (measure, noun) = match kind {
                    "nodes" => ("个", "节点"),
                    "participants" => ("位", "参与者"),
                    "edges" => ("条", "连线"),
                    "messages" => ("条", "消息"),
                    "transitions" => ("次", "迁移"),
                    _ => ("个", kind),
                };
                format!("{value} {measure}{noun}")
            }
        };
        format!("{} · {}", count(nodes, node_kind), count(links, link_kind))
    }

    pub fn branch_action(self, keyword: &str) -> String {
        match self {
            Self::English => format!("+ Add {keyword} before message…"),
            Self::Chinese => format!("+ 在消息前添加 {keyword} 分支…"),
        }
    }

    pub fn branch_title(self, keyword: &str) -> String {
        match self {
            Self::English => format!("{keyword} branch"),
            Self::Chinese => format!("{keyword} 分支"),
        }
    }

    pub fn diagnostic(self, message: &str) -> Cow<'_, str> {
        if self == Self::Chinese {
            if let Some(line) = message
                .strip_prefix("Could not preserve the Mermaid block near line ")
                .and_then(|tail| tail.strip_suffix(". The file was left untouched."))
            {
                return format!("无法保留第 {line} 行附近的 Mermaid 代码块，原文件已保留。").into();
            }
            if let Some(line) = message.strip_prefix("Source line ").and_then(|tail| {
                tail.strip_suffix(" uses syntax outside the visual editor's flowchart subset.")
            }) {
                return format!("源码第 {line} 行使用了可视化编辑器不支持的流程图语法。").into();
            }
        }
        self.text(message).into()
    }

    pub fn notice(self, message: &str) -> Cow<'_, str> {
        if self == Self::Chinese {
            for prefix in [
                "Could not save settings",
                "Could not open",
                "Could not read",
                "Could not save",
                "Could not export",
                "Export failed",
                "Saved",
                "Exported",
            ] {
                let separator = if matches!(prefix, "Could not save settings" | "Export failed") {
                    ": "
                } else {
                    " "
                };
                if let Some(detail) = message
                    .strip_prefix(prefix)
                    .and_then(|tail| tail.strip_prefix(separator))
                {
                    let title = self.text(prefix);
                    return if separator == ": " {
                        format!("{title}：{detail}").into()
                    } else {
                        format!("{title} {detail}").into()
                    };
                }
            }
        }
        self.diagnostic(message)
    }
}

fn singular(kind: &str) -> &str {
    match kind {
        "nodes" => "node",
        "participants" => "participant",
        "edges" => "edge",
        "messages" => "message",
        "transitions" => "transition",
        _ => kind,
    }
}

#[cfg(test)]
mod tests {
    use super::Language;

    #[test]
    fn translates_editor_labels_without_changing_user_details() {
        let language = Language::Chinese;
        assert_eq!(language.text("Auto layout"), "自动布局");
        assert_eq!(language.text("未命名流程"), "未命名流程");
        assert_eq!(language.branch_action("else"), "+ 在消息前添加 else 分支…");
        assert_eq!(
            language.diagnostic("Invalid UTF-8 sequence"),
            "Invalid UTF-8 sequence"
        );
        assert_eq!(
            language.diagnostic(
                "Could not preserve the Mermaid block near line 24. The file was left untouched."
            ),
            "无法保留第 24 行附近的 Mermaid 代码块，原文件已保留。"
        );
        assert_eq!(
            language.notice("Could not open /tmp/My diagram.md: Access denied"),
            "无法打开 /tmp/My diagram.md: Access denied"
        );
        assert_eq!(
            language.notice("Could not save settings: Permission denied"),
            "无法保存设置：Permission denied"
        );
    }

    #[test]
    fn formats_counts_in_each_language() {
        assert_eq!(Language::English.diagram_count(1), "1 diagram");
        assert_eq!(Language::Chinese.diagram_count(2), "2 张图");
        assert_eq!(
            Language::English.element_counts(1, "nodes", 2, "edges"),
            "1 node · 2 edges"
        );
        assert_eq!(
            Language::Chinese.element_counts(1, "participants", 2, "messages"),
            "1 位参与者 · 2 条消息"
        );
    }
}
