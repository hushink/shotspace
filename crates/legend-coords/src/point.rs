/// 地图格坐标（非负整数）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct MapPoint {
    /// 横向格。
    pub x: u32,
    /// 纵向格。
    pub y: u32,
}

impl MapPoint {
    /// 构造地图格坐标。
    pub const fn new(x: u32, y: u32) -> Self {
        Self { x, y }
    }
}

/// 内部逻辑像素（1024×768 基准坐标系；可为负或越界）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct InternalPoint {
    /// 横向逻辑像素。
    pub x: i64,
    /// 纵向逻辑像素。
    pub y: i64,
}

impl InternalPoint {
    /// 构造内部逻辑点。
    pub const fn new(x: i64, y: i64) -> Self {
        Self { x, y }
    }
}

/// 客户区像素（相对窗口客户区左上角）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ClientPoint {
    /// 横向像素。
    pub x: i32,
    /// 纵向像素。
    pub y: i32,
}

impl ClientPoint {
    /// 构造客户区点。
    pub const fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }
}

/// 桌面屏幕像素（虚拟桌面坐标；多屏时可为负）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ScreenPoint {
    /// 横向像素。
    pub x: i32,
    /// 纵向像素。
    pub y: i32,
}

impl ScreenPoint {
    /// 构造屏幕点。
    pub const fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }
}

/// 游戏客户端内部逻辑布局（录制与投影共用）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct LayoutConfig {
    /// 内部逻辑宽度（如 1024）。
    pub internal_width: u32,
    /// 内部逻辑高度（如 768）。
    pub internal_height: u32,
    /// 人物所在格的锚点 X（格左上附近）。
    pub anchor_x: u32,
    /// 人物所在格的锚点 Y。
    pub anchor_y: u32,
    /// 单格宽度（内部逻辑像素）。
    pub tile_width: u32,
    /// 单格高度（内部逻辑像素）。
    pub tile_height: u32,
}

impl Default for LayoutConfig {
    fn default() -> Self {
        crate::geometry::classic_layout()
    }
}

/// 一次投影所需的窗口与人物上下文。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ViewContext {
    /// 当前人物地图坐标（锚点所在格）。
    pub player: MapPoint,
    /// 客户区宽度。
    pub client_width: u32,
    /// 客户区高度。
    pub client_height: u32,
    /// 客户区左上角的桌面 X（可为负）。
    pub origin_x: i32,
    /// 客户区左上角的桌面 Y（可为负）。
    pub origin_y: i32,
}

impl ViewContext {
    /// 构造一个投影上下文。
    pub const fn new(
        player: MapPoint,
        client_width: u32,
        client_height: u32,
        origin_x: i32,
        origin_y: i32,
    ) -> Self {
        Self {
            player,
            client_width,
            client_height,
            origin_x,
            origin_y,
        }
    }
}
