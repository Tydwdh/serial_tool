# egui_tiles 上游与本地补丁事实报告

Status: research complete（只陈述事实与选项，不做决策）
Baseline: crates.io `egui_tiles 0.16.0`
Local tree: `vendor/egui_tiles`，仓库 HEAD `d9dd2f9`（2026-11-28 读取）
Upstream: `rerun-io/egui_tiles`；0.18.0 起仓库迁到 `rerun-io/egui_crates`

## 0. 取证方法与可复现来源

### 上游

- crates.io 包：<https://static.crates.io/crates/egui_tiles/egui_tiles-0.16.0.crate>
- 下载文件 SHA-256：`9eb8fef6130bd04fcb7bb3584845605e57c56fed249bc3ca5a568e696cc0a174`
- 包内 `.cargo_vcs_info.json` 的提交：`62ac74717ebe284749a0066adf9566bbbab9ee42`
- 上游 git 标签/提交（本次克隆于 2026-11-28）：
  - `0.16.0` → `75740ceb970be01860d86ae6b95c722685dd7ec5`（2026-06-26，`Release 0.16.0`；源码与 crates.io 包一致）
  - `0.17.0` → `4f047066b92da9abbe486670af985740e550fcaa`（源码仍在仓库根 `src/`）
  - `egui_tiles-v0.18.0` → `fa2bdfdd76dd81fdc7cb3a6d139479d21c2cc964`（2026-10-19；源码移到 `crates/egui_tiles/src/`）
  - `main` → `ccf2d419662450feac383195554703e061b0e18e`（2026-11-26）
- 复现上游侧结论：

  ```bash
  git clone https://github.com/rerun-io/egui_tiles.git
  cd egui_tiles
  for t in 0.16.0 0.17.0 egui_tiles-v0.18.0 main; do
    echo "== $t"
    git grep -nE 'DragPreview|is_container_kind_allowed|MAX_DROP_DISTANCE|DROP_ZONE_THICKNESS|tab_underline_stroke' \
      "$t" -- '*.rs'
  done
  ```

  上述命令在四个版本/分支上均**没有**输出；`tab_underline_stroke`、`DragPreview` 等符号在上游从未出现。

### 本地

- 首次出现：`cd3196c`（2026-07-31，`feat(ui): 重构可停靠工作区与主题系统`）把 4,537 行源码（13 个文件）加入 `vendor/egui_tiles`。
- 此后补丁提交：

  ```text
  2688df3 2026-10-30 feat: apply Linear-style dark UI
  91901ae 2026-09-20 fix: 记住每个区域原来的面板，让隐藏/显示 Dock 区域可逆
  ad55450 2026-09-19 fix: let the right-hand panels split downward like the left column
  b68adb8 2026-08-25 release: v1.1.1
  cd3196c 2026-07-31 feat(ui): 重构可停靠工作区与主题系统
  ```

- HEAD 与上游 0.16.0 的 `src/` 总差异：**338 insertions / 43 deletions，6 个文件**：

  ```text
  vendor/egui_tiles/src/behavior.rs          41+/10-
  vendor/egui_tiles/src/container/linear.rs   1+/1-
  vendor/egui_tiles/src/container/tabs.rs     8+/8-
  vendor/egui_tiles/src/lib.rs              229+/16-
  vendor/egui_tiles/src/tiles.rs             39+/0-
  vendor/egui_tiles/src/tree.rs              20+/8-
  ```

- 复现完整 diff：

  ```bash
  curl -L -o egui_tiles-0.16.0.crate \
    https://static.crates.io/crates/egui_tiles/egui_tiles-0.16.0.crate
  sha256sum egui_tiles-0.16.0.crate   # 上方的 9eb8…
  tar xzf egui_tiles-0.16.0.crate
  diff -ru --strip-trailing-cr egui_tiles-0.16.0/src vendor/egui_tiles/src
  ```

- 逐提交查看：

  ```bash
  git show b68adb8 -- vendor/egui_tiles
  git show ad55450 -- vendor/egui_tiles
  git show 91901ae -- vendor/egui_tiles
  git show 2688df3 -- vendor/egui_tiles
  ```

> **关键事实：首次 vendor 快照本身就不是纯 0.16.0。** `cd3196c` 的 `vendor/egui_tiles` 已含 32+/19- 的 `DragPreview` API 改动（见 P0）。`docs/ARCHITECTURE.md:185-198` 的补丁清单从 `b68adb8` 开始，且没有列出 `2688df3`；该文档不是完整的补丁登记。

## 1. 补丁总表

| ID | 引入提交 | 位置 / 符号 | 规模（相对上游） | 目的 | 上游 0.16 / 0.17 / 0.18 / main | 能否上游化 | 能否不改库实现 |
|---|---|---|---|---|---|---|---|
| P0 | `cd3196c`（首次导入即带） | `behavior.rs:38-49` `DragPreview`；`behavior.rs:425` `paint_drag_preview` 签名；`lib.rs:125` 导出；`tree.rs:469-482` 构造 | 32+/19- | 给 `Behavior::paint_drag_preview` 传目标 tile、插入种类和原始矩形；应用据此画“左/右/上/下拆分、加入标签组”徽标 | 无 / 无 / 无 / 无（0.18 仍是 `(parent_rect, preview_rect)`） | 可以，但破坏 `paint_drag_preview` 签名；需上游接受 API 变更 | 不能直接实现：旧签名只给 `parent_rect`/`preview_rect`，应用只能猜插入种类与目标 tile，不能保证与 `best_insertion` 一致；等价能力需改上游/库 |
| P1 | `b68adb8` | `behavior.rs:296-303` `is_container_kind_allowed`；`lib.rs:343,356,373` 过滤 | 22+/7- | 允许应用禁止某类**新提议**的投放目标，不改已存在容器 | 无 / 无 / 无 / 无 | 可以，默认 `true`，纯增量 trait 方法 | 否。筛选点 `DropContext::on_tile` 是私有的 |
| P2 | `ad55450` | `lib.rs:327-328` `DROP_ZONE_THICKNESS=12.0`；`lib.rs:361-370` 垂直边缘条；`linear.rs:491` 共用常数；测试 | 136+/3-（含测试） | 垂直拆分目标从“半块面板”缩成上下 12pt 边缘条，避免与标签组目标重叠；两条投放路径共用同一常数 | 无 / 无 / 无 / 无（0.16-0.18 均为半块 + `linear.rs` 硬编码 `12.0`） | 可以，小型行为修正；需上游接受交互变化 | 否。投放目标由私有 `DropContext` 和 `Linear` 内部生成；`Behavior` 没有对应钩子 |
| P3 | `91901ae` | `container/tabs.rs:315-322` 删除“拖拽悬停标签即激活” | 8+/8- | 拖拽经过标签组时不切 active，避免横穿窗口把途经组翻页并持久化 | 无 / 无 / 无 / 无；上游**故意保留**该行为（0.18 `tabs.rs:428-435`，注释 “Expand this tab”） | 仅能作为 opt-in 上游化；直接删除会改变上游既有 UX，接受度未知 | 否。逻辑在 `Tabs::ui` 内部，`Behavior` 无法拦截 |
| P4 | `91901ae` | `tree.rs:446-455` 拖拽结束清理平滑预览 | 6+/0- | 松手或 Esc 后清除所有 tile 的 `smooth_preview_rect` 动画状态，避免下一次拖同一 tile 从残留矩形插值 | 无 / 无 / 无 / 无。上游 `ac2f904`（`Remove smoothed_preview_rect from Tree`）已有 `clear_smooth_preview_rect` 函数；0.18 仍只在 `any_released` 分支清理（`tree.rs:547`） | 可以，小型 bug fix | 否。动画状态与 `Tree::preview_dragged_tile` 私有 |
| P5 | `91901ae` | `lib.rs:310-311` `MAX_DROP_DISTANCE=16.0`；`lib.rs:386-396` | 常量 3 行 + `suggest_rect` 提前返回（同一提交另含测试） | 光标离候选矩形超过 16pt 就拒绝该候选，远离所有目标时等价于取消，而不是吸附最近目标 | 无 / 无 / 无 / 无（0.18 `lib.rs:375-390` 仍无上限） | 可以，但属于行为变更；最好作为可配置钩子而非硬编码 | 否。`suggest_rect` 私有 |
| P6 | `2688df3` | `behavior.rs:177-185` 画下划线；`behavior.rs:409-412` `tab_underline_stroke` | 15+/0- | 给 active tab 画强调下划线（Linear 风格） | 无 / 无 / 无 / 无 | 可以，默认零宽度的纯增量钩子 | 部分可以：应用可覆盖 `Behavior::tab_ui` 复制默认实现再画线；代价是复制约 120 行默认标签渲染，并自行维护 active 判定 |
| P7 | `ad55450`, `91901ae` | `lib.rs:397-591`、`tiles.rs:599-636` 的 `#[cfg(test)]` | 5 个测试 | 钉住边缘条、半块非目标、距离上限、标签组下方插入 | 上游无这些测试 | 可以 | 不适用（测试） |
| P8 | `cd3196c` 起 | `vendor/egui_tiles/Cargo.toml` 重写；删除上游 `tests/`、`examples/`、dev-deps、lints | — | 把 crate 变成 workspace 成员，只编译库和本地单测 | 上游包含 `tests/serialize.rs`、`examples/*.rs`、dev-deps、lints | 仅上游化测试/示例有意义；打包差异不必上游化 | 不适用（打包） |

> P1 在当前应用中的事实：`b68adb8` 在 `crates/app/src/ui/tiles.rs` 加了 `kind != Vertical` 覆盖，`8a0a2e4` 把它搬到 `shared_shell.rs`，`ad55450` **删除**了覆盖。现在 workspace 内没有任何 `is_container_kind_allowed` 覆盖实现，`rg is_container_kind_allowed crates` 无结果；该钩子永远返回 `true`；没有任何覆盖能触发“拒绝某类目标”的分支，也没有测试。删除 P1 对当前行为没有影响。

## 2. 逐补丁证据

### P0 — `DragPreview` API（首次导入即存在）

本地新增：

```rust
// vendor/egui_tiles/src/behavior.rs:38-49
pub struct DragPreview {
    pub target_tile_id: TileId,
    pub insertion_kind: ContainerKind,
    pub parent_rect: Option<Rect>,
    pub target_rect: Rect,
    pub preview_rect: Rect,
}
```

同时把：

```rust
// 上游 0.16.0 / 0.18.0
fn paint_drag_preview(
    &self,
    visuals: &Visuals,
    painter: &egui::Painter,
    parent_rect: Option<Rect>,
    preview_rect: Rect,
)
```

改为：

```rust
// 本地 behavior.rs:425
fn paint_drag_preview(&self, visuals: &Visuals, painter: &egui::Painter, preview: DragPreview)
```

`tree.rs:469-482` 在 `preview_rect` 与 `best_insertion` 都存在时构造 `DragPreview`，否则不画预览。上游 0.18 的签名见 `crates/egui_tiles/src/behavior.rs:500-527`。

- 上游状态：0.16.0、0.17.0、0.18.0、main 都没有 `DragPreview`。
- 典型用途：`crates/app/src/shared_shell.rs:299-365` 用 `insertion_kind` 决定“左侧拆分/右侧拆分/上方拆分/下方拆分/加入当前标签组”，用 `target_tile_id` 查目标标签组的标签数，用 `parent_rect` 定位徽标。若回到上游签名，这些信息不能直接取得；应用只能从矩形位置猜测，无法保证与 `DropContext::best_insertion` 一致。
- 上游化难度：技术可行，但改公共 trait 方法签名；即使加新方法，也需要上游接受重复 API。应用侧没有等价的接入点。
- 测试：无。

### P1 — `Behavior::is_container_kind_allowed`

```rust
// behavior.rs:296-303
fn is_container_kind_allowed(&self, _kind: ContainerKind) -> bool { true }
```

```rust
// lib.rs:343-379
if behavior.is_container_kind_allowed(ContainerKind::Horizontal) && … { … }
if behavior.is_container_kind_allowed(ContainerKind::Vertical) && … { … }
if behavior.is_container_kind_allowed(ContainerKind::Tabs) { … }
```

- 上游状态：无。
- 历史用途：`b68adb8` 用 `kind != Vertical` 防止拖拽误触上下拆分；`ad55450` 改用几何窄条后删除了该覆盖，提交说明明确写“deleted, not narrowed”。
- 当前状态：默认 `true`；workspace 无覆盖，所以“拒绝 Vertical”的 `false` 分支不会被走到。`docs/ARCHITECTURE.md:190` 仍把它列为有效补丁，与代码现状不一致。
- 上游化：纯增量、无应用类型依赖；可上游。若只为当前行为，删掉也不改变结果。
- 测试：没有覆盖 `false` 分支。

### P2 — `DROP_ZONE_THICKNESS` 与薄边缘投放带

上游 0.16.0 / 0.18.0 的 `DropContext::on_tile`：

```rust
// 垂直候选是半块面板
rect.split_top_bottom_at_fraction(0.5).0
rect.split_top_bottom_at_fraction(0.5).1
```

本地：

```rust
// lib.rs:327-328
pub(crate) const DROP_ZONE_THICKNESS: f32 = 12.0;

// lib.rs:361-370
rect.split_top_bottom_at_y(rect.top() + DROP_ZONE_THICKNESS).0
rect.split_top_bottom_at_y(rect.bottom() - DROP_ZONE_THICKNESS).1
```

`container/linear.rs:491` 原本硬编码：

```rust
let preview_thickness = 12.0;
```

改为 `crate::DROP_ZONE_THICKNESS`，让 `Linear` 自己的插入带与 `DropContext::on_tile` 的垂直带使用同一常数。

- 上游状态：无。0.18 仍在 `lib.rs:347-373` 用半块面板，`linear.rs:500` 仍硬编码 `12.0`。
- 行为事实：任意 tile 的垂直拆分目标只剩上/下各 12pt；中间区域只提供标签组合并（以及左右拆分的一半区域）；水平拆分仍是半块。
- 提交说明记录：右栏 `Tabs` 面板能向下拆分依赖 `Tiles::insert_at` 把该 `Tabs` 包进新的 `Vertical` 容器；顶部约 6pt 会优先“上方拆分”而非标签重排。
- 上游化：可；属于几何行为调整，最好同时带测试。无外部实现点。
- 测试：
  - `lib.rs:554-580` `vertical_drop_zones_are_thin_edge_strips`（断言 12.0 高）。
  - `lib.rs:582-591` `tile_halves_are_not_vertical_drop_targets`（y=210/300 中部不得解析为 Vertical）。
  - `tiles.rs:605-635` `inserting_below_a_tab_tile_splits_it_downward`（`Tabs` 下方插入会生成 Vertical 父容器，原标签组保留）。

### P3 — 拖拽经过标签不切换 active

上游 0.16.0 / 0.18.0 中（0.18 `container/tabs.rs:428-435`）：

```rust
if let Some(mouse_pos) = drop_context.mouse_pos
    && drop_context.dragged_tile_id.is_some()
    && response.rect.contains(mouse_pos)
{
    // Expand this tab - maybe the user wants to drop something into it!
    behavior.on_edit(EditAction::TabSelected);
    next_active = Some(child_id);
}
```

本地整段删除（`tabs.rs:315-322` 只留下说明注释）。

- 上游状态：0.16/0.17/0.18/main 全部保留；`git log -S'Expand this tab'` 只命中上游初始提交 `7642b82`，说明这是上游原始设计而非临时缺陷。
- 行为事实：拖拽悬停不再改变 `Tabs::active`，也不再触发 `on_edit(TabSelected)`；点击标签仍会切换。
- 持久化影响：`Tabs::active` 参与 serde（`tabs.rs:11-18`）；`on_edit` 在应用里调用 `mark_layout_dirty()`（`shared_shell.rs:283-284`）。删除悬停切换后，横穿窗口不会把途经标签组的 active 状态写进 `workspace.json`。
- 上游化：技术上只是删代码，但上游有明确注释表达相反意图；若上游化更合理的形态是新增“拖拽悬停是否激活”的 opt-in 钩子。无法应用侧实现。
- 测试：无。没有测试断言“拖拽悬停不切 active”。

### P4 — 拖拽结束清理预览动画

本地在 `preview_dragged_tile` 的提前返回分支加入：

```rust
// tree.rs:446-455
let (Some(mouse_pos), Some(dragged_tile_id)) = … else {
    for tile_id in self.tiles.tile_ids() {
        clear_smooth_preview_rect(ui, tile_id);
    }
    return;
};
```

- 上游状态：无此清理。上游只在指针 `any_released` 分支调用 `clear_smooth_preview_rect`（0.18 `tree.rs:547`）；Esc 取消时 `dragged_id` 已是 `None`，提前返回，动画状态残留。`git log -S'clear_smooth_preview_rect'` 只显示上游 `ac2f904`（`Remove smoothed_preview_rect from Tree`）与路径迁移 `f56c4f6`，没有“结束时清理所有 tile”的提交。
- 行为事实：每次非拖拽帧都会遍历所有 tile 清 egui 临时状态；tile 数量与面板数同阶。它修复的是下一次拖动同一 tile 的起跳，不是持久化布局。
- 上游化：技术可行，属于小型 bug fix；但需要上游确认 Esc 语义。
- 测试：无。没有针对 Esc 后残留矩形的测试。

### P5 — `MAX_DROP_DISTANCE`

```rust
// lib.rs:310-311
const MAX_DROP_DISTANCE: f32 = 16.0;

// lib.rs:382-396
fn suggest_rect(&mut self, insertion: InsertionPoint, preview_rect: Rect) {
    if !self.enabled { return; }
    let Some(mouse_pos) = self.mouse_pos else { return; };
    if preview_rect.distance_to_pos(mouse_pos) > MAX_DROP_DISTANCE {
        return;
    }
    let target_point = preview_rect.center();
    let dist_sq = mouse_pos.distance_sq(target_point);
    if dist_sq < self.best_dist_sq { … }
}
```

- 上游状态：无上限。0.18 `lib.rs:375-390` 仍只按 `best_dist_sq` 选最近候选。
- 行为事实：光标离所有候选矩形的距离都 >16pt 时，`best_insertion` 为 `None`，松手不移动面板。16pt 是到矩形边缘的距离，不是到边缘条中心的距离。
- 上游化：可，但硬编码阈值属于产品交互选择；更可上游的形态是 `Behavior` 上的配置方法。无外部实现点。
- 测试：`lib.rs:482-505` `drop_candidate_requires_the_cursor_to_stay_close`：
  - 距目标矩形 100pt 拒绝；
  - 矩形内部接受；
  - 距上边缘 `MAX_DROP_DISTANCE - 1` 接受。

### P6 — active tab 下划线

```rust
// behavior.rs:177-185
let underline = self.tab_underline_stroke(state);
if underline.width > 0.0 {
    ui.painter().hline(
        tab_rect.x_range(),
        tab_rect.bottom() - underline.width * 0.5,
        underline,
    );
}
```

```rust
// behavior.rs:409-412
fn tab_underline_stroke(&self, _state: &TabState) -> Stroke { Stroke::NONE }
```

应用实现：`crates/app/src/shared_shell.rs:257-263`，active 时返回 `Stroke::new(1.5, theme::blue())`。

- 上游状态：无。
- 上游化：可，纯增量 trait 钩子。
- 应用侧替代：覆盖 `Behavior::tab_ui`（默认实现是公开的）复制约 120 行标签渲染后加下划线；或在 `on_tab_button` 的 `Response.rect` 上画线，但需要自行判断 active。事实是替代可行但比 10 行钩子重。
- 测试：无（视觉）。

### P7 / P8 — 测试与打包

- 本地新增 5 个测试（P2/P5）；上游 0.16.0 自带的 `behavior.rs` 1 个、`grid.rs` 1 个测试仍在。
- 上游 `tests/serialize.rs`（JSON/RON round-trip）和 `examples/simple.rs`、`examples/advanced.rs` **未**进入 vendor；`vendor/egui_tiles/Cargo.toml` 也没有 dev-deps/lints。`cargo test -p egui_tiles` 只跑库内测试。
- 本地对外持久化由 `crates/panels/src/manager.rs` 的 `TilesLayout` 覆盖：它直接 serde `Tree<PanelId>`，测试 `tiles_layout_round_trips_through_workspace_json`（`manager.rs:1556-1564`）。
- `91901ae` 还有一批**应用侧**同批改动（不属于 vendor 源码）：`crates/panels/src/manager.rs` 的 `RegionSlot`、`remember_region_panes`、`restore_region`、`attach_region_to_root`，用于在 `prune_empty_tabs` 剪掉空区域后按原面板重建；manager 的 19 个测试中包含区域恢复/无悬空子节点用例。替换 dock 库时这部分也要重写。
- 应用侧适配不属于 vendor 补丁，但属于 fork 成本：
  - `crates/app/src/shared_shell.rs:135-153` `show_dock`；`175-365` `SharedTiles`（382 行文件）。
  - `crates/panels/src/manager.rs:273-294` `TilesLayout`（`tree`、`main_tabs`、`bottom_tabs`、`right_tabs`、插件/区域记录）。
  - 架构守卫：`crates/application/tests/architecture.rs:224-233` 断言 `crates/` 之外只有 `vendor/egui_tiles` 一个 workspace 成员；`crates/app/tests/manifest_deps.rs:290-304` 把 `egui_tiles` 列进非 presentation crate 的 UI 禁令。
  - 打包：`package.bat:56` 复制 `vendor/egui_tiles/LICENSE-MIT`；`THIRD_PARTY_NOTICES.md:6-13` 登记来源。

## 3. 对行为与资产的影响

### 3.1 Dock 布局持久化

- 所有本地补丁都**没有修改 serde 派生结构**：`Tree`、`Tiles`、`Tabs`、`Linear`、`Grid`、`Tile`、`TileId` 的字段与本地基线/上游 0.16-0.18 对照未发现字段增删。`workspace.json` 的 `schema_version = 2`（`crates/app/src/config.rs:25`）不需要因这些补丁迁移。
- P3 影响的是运行期是否修改 `Tabs::active`；该字段会被序列化。去掉悬停切换后，拖拽横穿不再改写持久化的 active 页。
- P1 的文档注释明确“只过滤新提议目标，不动已有容器”，所以不会重写已存布局。
- P2/P5 只影响拖拽时选择哪个 `InsertionPoint`；用户最终落点仍走 `move_tile`/`insert_at`，持久化结构仍由同一套 `Tree` 序列化。
- P0/P4/P6 不接触持久化数据。
- 升级到 0.17/0.18：本次比对未发现 serde 字段变化；但应用升级还受 egui/MSRV 约束（见 §5）。

### 3.2 拖拽 / 投放

| 行为 | 上游 0.16.0 | 本地 |
|---|---|---|
| 垂直拆分目标 | 面板上半/下半各 50% | 上/下各 12pt 边缘条 |
| 水平拆分目标 | 左/右各 50% | 不变（50%） |
| 标签组合并目标 | 标签栏以下整块 | 不变 |
| 远离所有目标松手 | 吸附最近候选并移动 | 距离 >16pt 取消 |
| 拖拽经过标签 | 激活悬停标签并触发 `TabSelected` | 不激活 |
| 拖拽中预览 | `parent_rect + preview_rect`，绘制由应用实现 | `DragPreview` 含插入种类/目标 tile，应用画方向徽标 |
| Esc 结束 | 平滑预览矩形残留 | 清掉所有 tile 的预览矩形 |

提交记录中的未验证项：`ad55450` 与 `91901ae` 都写明“没有在运行的应用里真的拖过面板”。本报告也没有做运行时拖拽验证。

### 3.3 标签页

- 点击标签：两版都切 active。
- 拖拽悬停：本地不切；上游切。
- active 下划线：本地有可配置钩子；上游没有。
- 标签关闭按钮/滚动区域：两边都走 `Behavior` 默认/应用覆盖，本地补丁未改。
- P3 与 P6 都与“当前活动页”相关，但一个改状态机、一个只改绘制；二者没有测试交叉覆盖。

### 3.4 测试覆盖

- 本地 vendor 测试 5 个，覆盖 P2、P5；P0/P1/P3/P4/P6 没有专测。
- `crates/panels/src/manager.rs` 有 19 个测试，覆盖区域剪枝/恢复、插件分组、布局 round-trip 等结构行为；**没有** egui 拖拽 UI 测试。
- `crates/app/src/shared_shell.rs` 没有测试；`crates/app/src/ui/tiles.rs` 没有测试。
- egui_kittest 用于 `crates/panels/src/design.rs`、`sender.rs`、`terminal.rs`，没有用于 dock。
- 因此：改坏 P3/P4/P6 或拖拽徽标不会被现有测试发现；P2/P5 有局部单测；持久化有 `manager` round-trip 测试。

### 3.5 性能

- P4 在每个非拖拽帧遍历 `tiles.tile_ids()` 并调用 `clear_smooth_preview_rect`（每 tile 一次 egui 临时数据移除）。面板数量级为十几到几十，量级小但每帧发生；上游该帧直接返回。
- P5 只在 `suggest_rect` 多一次矩形距离计算；P3 少了一次 hover 分支；P2 不增加每帧计算；P6 每个可见标签多画一条 hline。

## 4. 四条路径的事实与取舍

> 以下只列事实和成本项，不给出选择。

### A. 继续维护 `vendor/egui_tiles` fork（现状）

事实：

- 4,537 行第三方代码 + 338+/43- 本地修改 + 5 个本地测试；`[patch.crates-io]` 指向 workspace 成员（`Cargo.toml:16,35,50-51`）。
- 完全控制 P0-P6 的行为，不需要上游接受。
- 上游 0.16.0 → 0.18.0 源码差异为 **1,314 insertions / 176 deletions**（8 个源文件）；0.17 要求 egui 0.36，0.18 要求 egui 0.37，而本 workspace 是 egui/eframe 0.35；0.17/0.18 的 MSRV 为 Rust 1.95，workspace 声明 1.92。上游 0.18 还把 crate 移到了 `crates/egui_tiles`、仓库迁到 `rerun-io/egui_crates`。
- 上游的 `tests/`、`examples/`、dev-deps 已被 vendor 裁掉；升级时要单独决定是否恢复。
- 补丁登记目前不完整：`docs/ARCHITECTURE.md:185-198` 未列 P0 与 `2688df3`。升级时以本报告的 P0-P6 为准。
- 行为风险：P3/P4/P6 无测试；只靠人工拖拽回归。P2 的 12pt 窄条和 P5 的 16pt 取消阈值可能改变用户手感。

成本项：每次上游升级重打 P0-P6 七组补丁（跨 6 个源文件）、对齐 egui/MSRV、重跑全 workspace、人工验证拖拽。

### B. 回到上游（crates.io 依赖）

事实：

- 删除 `vendor/egui_tiles`、`[patch.crates-io]` 和 workspace 成员；架构守卫 `architecture.rs:224-233` 的“唯一 crates/ 外成员”断言需要改。
- 若停在 0.16.0：失去 P0-P6 全部本地行为。P1 无行为损失（当前未使用）；P2/P3/P4/P5/P6 会回退；应用 `SharedTiles` 的 `DragPreview` 与 `tab_underline_stroke` 无法编译。
- 若升到 0.17/0.18：还要把 workspace 从 egui 0.35 升到 0.36/0.37、MSRV 1.95；应用需适配上游 `Behavior` 的新增/变化 API（0.18 有 `LayoutContext`、无障碍标签、`tab_bar_left_ui`、`is_tab_bar_visible`、键盘切标签等）。
- 上游化候选：P1、P2、P4、P6 是相对独立的增量/修正；P3 与上游既有意图冲突；P5 需要产品决策；P0 是破坏性 API。上游是否接受没有证据（未查 issue/PR 讨论），属未知。
- 好处：上游测试/示例恢复、egui 版本跟进、无本地 rebase；代价：要么接受交互回退，要么先完成上游 PR 并等待发布。

### C. 抽独立 crate

事实：

- “薄 wrapper 包住 crates.io egui_tiles”无法实现 P0-P5：它们都在私有 `DropContext`、`Tabs::ui`、`Tree::preview_dragged_tile` 内部，`Behavior` 没有对应钩子。唯一可行的“独立 crate”形态是**把 fork 搬到一个自有 crate 名下**（继续维护同一份补丁），或先让上游接受钩子再写薄封装。
- 搬成独立 crate 的资产影响：
  - workspace 成员从 `vendor/egui_tiles` 变为自有 crate 名/路径；`architecture.rs:224-233` 的 allowlist 要改。
  - `Cargo.toml` 的 `[patch.crates-io]` 或 workspace 依赖形态要改；`Cargo.lock` 条目会变。
  - `crates/app/tests/manifest_deps.rs:290-304` 的 UI 禁令要把新 crate 名加入。
  - `package.bat:56`、`THIRD_PARTY_NOTICES.md:6-13` 的许可证复制/登记要跟着改名。
  - 仍需跟上游 0.18 的 1,314+/176- 和 egui 0.37 变化；维护量不比 fork 小。
- 潜在收益：所有权/命名清晰、可只暴露需要的最小 API、可独立版本号；不改变底层补丁的存在。

### D. 替换为其它 dock 方案（例如 egui_dock）

事实：

- 上游 README 自述：`egui_dock` 只支持二叉左右/上下拆分；`egui_tiles` 支持完整水平/垂直布局和 Grid。这是上游 README 的说法，本次未独立审计 `egui_dock` 当前版本。
- 本仓库依赖的 egui_tiles 能力：
  - `Tree<PanelId>` 直接序列化进 `workspace.json`（`manager.rs:273-294`），包含 `main_tabs`/`bottom_tabs`/`right_tabs`、区域面板记忆、插件分组。
  - `TilesLayout` 的 19 个测试按 `Tree`/`Tiles`/`TileId`/`Container` 建模。
  - `SharedTiles` 382 行 Behavior 实现，含自定义 tab 标题、下划线、拖拽方向徽标、缩放/最小尺寸。
  - 区域恢复使用 `Tiles::insert_at`、`prune_empty_tabs` 等语义（提交 `91901ae`、`ad55450`）。
- 替换的必做项：布局模型与序列化格式迁移（否则 `workspace.json` v2 不兼容）、19 个 manager 测试重写、382 行 SharedTiles 重写、拖拽/区域/插件分组语义复刻、许可证与架构守卫更新。
- 未知：目标库当前版本的拖拽 UX、序列化能力、与 egui 0.35/新版本兼容性、是否支持 Grid/多叉布局；需要单独 spike。
- 收益：换到维护中的上游、可能自带标签关闭/滚动；风险：行为/持久化迁移面最大，且 P0-P6 的交互语义要重新实现。

## 5. 升级上游的重打清单与验证

### 5.1 重打顺序（按依赖与冲突面）

1. P0 `DragPreview`：先改 `behavior.rs` 结构/签名、`lib.rs` 导出、`tree.rs` 构造；否则应用不编译。
2. P1 `is_container_kind_allowed`：若仍需保留，加 trait 方法与 `on_tile` 三个过滤点。当前应用不覆盖，可最后决定是否删除。
3. P2 `DROP_ZONE_THICKNESS`：加常数、改 `on_tile` 垂直分支、改 `linear.rs` 的 `preview_thickness`。
4. P5 `MAX_DROP_DISTANCE`：加常数与 `suggest_rect` 距离上限（与 P2 同一函数，先 P2 后 P5）。
5. P3 删除 `Tabs::ui` 的悬停激活块。
6. P4 `tree.rs` 拖拽结束清理。
7. P6 `tab_underline_stroke` 钩子与绘制。
8. P7 移植 5 个测试；若使用上游 0.18，注意测试里 `DropContext` 字段可能随 `LayoutContext` 重构变化。

### 5.2 命令

```bash
# 差异与补丁存在性
git log --oneline -- vendor/egui_tiles
git show b68adb8 -- vendor/egui_tiles
git show ad55450 -- vendor/egui_tiles
git show 91901ae -- vendor/egui_tiles
git show 2688df3 -- vendor/egui_tiles

# 上游 0.16.0 对照
curl -L -o egui_tiles-0.16.0.crate \
  https://static.crates.io/crates/egui_tiles/egui_tiles-0.16.0.crate
sha256sum egui_tiles-0.16.0.crate
tar xzf egui_tiles-0.16.0.crate
diff -ru --strip-trailing-cr egui_tiles-0.16.0/src vendor/egui_tiles/src

# 格式/静态检查/测试（提交记录使用的口径）
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p egui_tiles
cargo test -p tool-panels manager::
cargo test --workspace --all-targets
```

### 5.3 定向测试名

- `egui_tiles`：
  - `vertical_drop_candidates_only_appear_near_the_edges`
  - `drop_candidate_requires_the_cursor_to_stay_close`
  - `vertical_drop_zones_are_thin_edge_strips`
  - `tile_halves_are_not_vertical_drop_targets`
  - `inserting_below_a_tab_tile_splits_it_downward`
- `tool-panels`（结构/持久化，非拖拽 UI）：
  - `tiles_layout_round_trips_through_workspace_json`
  - `moving_the_last_bottom_pane_away_prunes_the_region`
  - `showing_the_bottom_region_rebuilds_it_with_its_previous_panes`
  - `showing_the_right_region_rebuilds_it_with_its_previous_panes`
  - `hiding_a_region_keeps_it_reopenable`
  - `dragging_a_plugin_panel_out_clears_the_automatic_group_label`

### 5.4 人工回归清单（提交记录未覆盖的部分）

- 拖到顶栏/状态栏/中央空白松手：应取消，不移动面板（P5）。
- 拖拽中按 Esc，再拖同一面板：预览位置不应从旧位置跳变（P4）。
- 拖拽一个标签横穿多个标签组：途经组的 active 页不应变化；松手后不应把途经组的 active 写进 `workspace.json`（P3）。
- 拖到右栏日志面板下边缘：应出现“下方拆分”；拖到面板中部：应只出现“加入当前标签组”（P2）。
- active 标签下划线是否随选中变化（P6）。
- 拖拽徽标是否显示正确的左/右/上/下/标签组文案（P0）。

## 6. 未知与证据边界

- 未查上游 issue/PR 讨论；“上游是否接受 P0-P6”是未知，不是已证结论。
- 未运行任何构建/测试/格式化；未做运行时拖拽验证。提交 `ad55450`、`91901ae` 也明确记录“没有在运行的应用里真的拖过面板”。
- P0 在 `cd3196c` 之前来自哪里：本仓库无更早提交，无法从历史判断它是手工改写还是移植自某个未合并分支。
- `egui_dock` 当前版本的能力/兼容性未独立审计；替换选项里的对比来自 egui_tiles 上游 README，不是对 egui_dock 的实测。
- 未估算人日/工期；只列可观测的规模、版本与测试面。

## 7. 决策 08 可直接使用的事实摘要

1. 本地补丁不是 3 组而是 **7 组生产改动（P0-P6）+ 1 组测试 + 1 组打包差异**；文档只按 3 个提交登记，未列 P0 与 P6。
2. **没有任何一组进入上游 0.16.0、0.17.0、0.18.0 或 main**；上游 0.18 仍保留 P3 所删除的悬停激活和 P2 所替换的半块投放区。
3. P1 当前是**未使用的死钩子**；删除对行为无影响。
4. P0/P2/P3/P4/P5 无法用应用侧 wrapper 等价实现；P6 可应用侧覆盖 `tab_ui` 复制实现但代价更高。其余选择是 fork/独立 crate、上游化或换库。
5. 本地补丁不改序列化结构；`workspace.json` v2 对这些补丁不需要迁移。
6. 升级到上游 0.18 不是只重打补丁：还要 egui 0.35→0.37、MSRV 1.92→1.95，并处理上游 1,314+/176- 的源码变化与仓库/路径迁移。
7. 测试缺口集中在 P0/P1/P3/P4/P6；P2/P5 有 vendor 单测，持久化有 19 个 manager 测试中的 round-trip。
