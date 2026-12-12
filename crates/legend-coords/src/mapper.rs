use crate::geometry::classic_layout;
use crate::point::{ClientPoint, InternalPoint, LayoutConfig, MapPoint, ScreenPoint, ViewContext};

/// 坐标换算错误。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CoordError {
    /// 目标地图格在当前镜头下不可见。
    #[error("目标 ({target_x}, {target_y}) 相对人物 ({player_x}, {player_y}) 超出可视区域")]
    TargetOutOfView {
        /// 目标格 X。
        target_x: u32,
        /// 目标格 Y。
        target_y: u32,
        /// 人物格 X。
        player_x: u32,
        /// 人物格 Y。
        player_y: u32,
    },
}

/// 四套坐标的双向换算器。
///
/// ```text
/// Map（地图格） ↔ Internal（内部逻辑像素） ↔ Client（客户区像素） ↔ Screen（桌面像素）
/// ```
///
/// - 地图格 ↔ 内部像素需要当前人物坐标；
/// - 内部像素 ↔ 客户区像素需要实时客户区宽高；
/// - 客户区像素 ↔ 屏幕像素需要客户区左上角屏幕原点（可为负，多屏）；
/// - 地图格 → 客户区 / 屏幕在目标超出内部视口时返回 [`CoordError`]。
///
/// 录制时用 [`screen_to_map`](Self::screen_to_map) 反查；执行时用
/// [`map_to_screen`](Self::map_to_screen) 投影，不可见时走小地图或分段移动。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CoordinateMapper {
    layout: LayoutConfig,
}

impl Default for CoordinateMapper {
    fn default() -> Self {
        Self::new(classic_layout())
    }
}

impl CoordinateMapper {
    /// 用指定布局构造换算器。
    pub const fn new(layout: LayoutConfig) -> Self {
        Self { layout }
    }

    /// 当前布局。
    pub const fn layout(&self) -> LayoutConfig {
        self.layout
    }

    /// 地图格 → 内部逻辑像素（相对当前人物锚点）。
    pub fn map_to_internal(&self, player: MapPoint, target: MapPoint) -> InternalPoint {
        let (origin_x, origin_y) = map_origin(self.layout);
        let dx = i64::from(target.x) - i64::from(player.x);
        let dy = i64::from(target.y) - i64::from(player.y);
        InternalPoint::new(
            origin_x + dx * i64::from(self.layout.tile_width),
            origin_y + dy * i64::from(self.layout.tile_height),
        )
    }

    /// 内部逻辑像素 → 地图格（需已知人物位置；四舍五入到格，负数夹到 0）。
    pub fn internal_to_map(&self, player: MapPoint, internal: InternalPoint) -> MapPoint {
        let (origin_x, origin_y) = map_origin(self.layout);
        let tile_width = i64::from(self.layout.tile_width).max(1) as f64;
        let tile_height = i64::from(self.layout.tile_height).max(1) as f64;
        let dx = (internal.x as f64 - origin_x as f64) / tile_width;
        let dy = (internal.y as f64 - origin_y as f64) / tile_height;
        MapPoint::new(
            round_map_axis(f64::from(player.x) + dx),
            round_map_axis(f64::from(player.y) + dy),
        )
    }

    /// 内部逻辑点是否落在内部视口内。
    pub fn is_internal_visible(&self, internal: InternalPoint) -> bool {
        (0..i64::from(self.layout.internal_width)).contains(&internal.x)
            && (0..i64::from(self.layout.internal_height)).contains(&internal.y)
    }

    /// 内部逻辑像素 → 客户区像素。
    pub fn internal_to_client(
        &self,
        internal: InternalPoint,
        client_width: u32,
        client_height: u32,
    ) -> ClientPoint {
        ClientPoint::new(
            scale_axis(internal.x as f64, self.layout.internal_width, client_width).round() as i32,
            scale_axis(
                internal.y as f64,
                self.layout.internal_height,
                client_height,
            )
            .round() as i32,
        )
    }

    /// 客户区像素 → 内部逻辑像素。
    pub fn client_to_internal(
        &self,
        client: ClientPoint,
        client_width: u32,
        client_height: u32,
    ) -> InternalPoint {
        InternalPoint::new(
            scale_axis(
                f64::from(client.x),
                client_width,
                self.layout.internal_width,
            )
            .round() as i64,
            scale_axis(
                f64::from(client.y),
                client_height,
                self.layout.internal_height,
            )
            .round() as i64,
        )
    }

    /// 客户区像素 → 屏幕像素。
    pub const fn client_to_screen(
        &self,
        client: ClientPoint,
        origin_x: i32,
        origin_y: i32,
    ) -> ScreenPoint {
        ScreenPoint::new(origin_x + client.x, origin_y + client.y)
    }

    /// 屏幕像素 → 客户区像素。
    pub const fn screen_to_client(
        &self,
        screen: ScreenPoint,
        origin_x: i32,
        origin_y: i32,
    ) -> ClientPoint {
        ClientPoint::new(screen.x - origin_x, screen.y - origin_y)
    }

    /// 内部逻辑像素 → 屏幕像素。
    pub fn internal_to_screen(&self, internal: InternalPoint, ctx: ViewContext) -> ScreenPoint {
        let client = self.internal_to_client(internal, ctx.client_width, ctx.client_height);
        self.client_to_screen(client, ctx.origin_x, ctx.origin_y)
    }

    /// 屏幕像素 → 内部逻辑像素。
    pub fn screen_to_internal(&self, screen: ScreenPoint, ctx: ViewContext) -> InternalPoint {
        let client = self.screen_to_client(screen, ctx.origin_x, ctx.origin_y);
        self.client_to_internal(client, ctx.client_width, ctx.client_height)
    }

    /// 地图格 → 客户区像素；目标不可见时返回错误。
    pub fn map_to_client(
        &self,
        player: MapPoint,
        target: MapPoint,
        client_width: u32,
        client_height: u32,
    ) -> Result<ClientPoint, CoordError> {
        self.visible_client_point(player, target, client_width, client_height)
            .ok_or(CoordError::TargetOutOfView {
                target_x: target.x,
                target_y: target.y,
                player_x: player.x,
                player_y: player.y,
            })
    }

    /// 客户区像素 → 地图格。
    pub fn client_to_map(
        &self,
        player: MapPoint,
        client: ClientPoint,
        client_width: u32,
        client_height: u32,
    ) -> MapPoint {
        let internal = self.client_to_internal(client, client_width, client_height);
        self.internal_to_map(player, internal)
    }

    /// 地图格 → 屏幕像素；目标不可见时返回错误。
    pub fn map_to_screen(
        &self,
        ctx: ViewContext,
        target: MapPoint,
    ) -> Result<ScreenPoint, CoordError> {
        let client = self.map_to_client(ctx.player, target, ctx.client_width, ctx.client_height)?;
        Ok(self.client_to_screen(client, ctx.origin_x, ctx.origin_y))
    }

    /// 地图格 → 屏幕像素；目标不可见时返回 `None`。
    pub fn map_to_screen_visible(&self, ctx: ViewContext, target: MapPoint) -> Option<ScreenPoint> {
        self.visible_client_point(ctx.player, target, ctx.client_width, ctx.client_height)
            .map(|client| self.client_to_screen(client, ctx.origin_x, ctx.origin_y))
    }

    /// 屏幕像素 → 地图格（录制反查）。
    pub fn screen_to_map(&self, ctx: ViewContext, screen: ScreenPoint) -> MapPoint {
        let client = self.screen_to_client(screen, ctx.origin_x, ctx.origin_y);
        self.client_to_map(ctx.player, client, ctx.client_width, ctx.client_height)
    }

    fn visible_client_point(
        &self,
        player: MapPoint,
        target: MapPoint,
        client_width: u32,
        client_height: u32,
    ) -> Option<ClientPoint> {
        let internal = self.map_to_internal(player, target);
        self.is_internal_visible(internal)
            .then(|| self.internal_to_client(internal, client_width, client_height))
    }
}

/// 人物格锚点 + 单元格尺寸 = 人物格在内部坐标系中的参考原点。
fn map_origin(layout: LayoutConfig) -> (i64, i64) {
    (
        i64::from(layout.anchor_x) + i64::from(layout.tile_width),
        i64::from(layout.anchor_y) + i64::from(layout.tile_height),
    )
}

/// 沿单轴缩放：`value * to / from`；`from` 为 0 时按 1 处理。
fn scale_axis(value: f64, from: u32, to: u32) -> f64 {
    value * f64::from(to) / f64::from(from.max(1))
}

/// 地图轴四舍五入并夹到 `u32` 范围。
fn round_map_axis(value: f64) -> u32 {
    value.round().clamp(0.0, f64::from(u32::MAX)) as u32
}
