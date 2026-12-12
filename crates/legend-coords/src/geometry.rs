use crate::point::LayoutConfig;

// ── 经典 1024×768（录制基准 / ROI 基准）──────────────────────────

/// 经典内部逻辑宽度。
pub const CLASSIC_WIDTH: u32 = 1024;
/// 经典内部逻辑高度。
pub const CLASSIC_HEIGHT: u32 = 768;
/// 经典人物锚点 X。
pub const CLASSIC_ANCHOR_X: u32 = 485;
/// 经典人物锚点 Y。
pub const CLASSIC_ANCHOR_Y: u32 = 270;
/// 经典单格宽度。
pub const CLASSIC_TILE_WIDTH: u32 = 48;
/// 经典单格高度。
pub const CLASSIC_TILE_HEIGHT: u32 = 32;

/// 自动检测支持的内部逻辑分辨率。
pub const INTERNAL_MODES: [(u32, u32); 5] = [
    (800, 600),
    (900, 600),
    (1024, 768),
    (1152, 864),
    (1280, 720),
];

/// Windows 常见显示缩放（与截图宽 / 内宽比较）。
pub const DPI_SCALES: [f32; 10] = [1.0, 1.25, 1.5, 1.75, 2.0, 2.25, 2.5, 3.0, 3.5, 4.0];

/// 二维缩放系数。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scale {
    /// 横向系数。
    pub x: f32,
    /// 纵向系数。
    pub y: f32,
}

impl Scale {
    /// 构造缩放系数。
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    /// 1:1。
    pub const ONE: Self = Self::new(1.0, 1.0);
}

/// 整数比例缩放（四舍五入，至少为 1）。
const fn scale_dimension(value: u32, numerator: u32, denominator: u32) -> u32 {
    let scaled = (value as u64 * numerator as u64 + denominator as u64 / 2) / denominator as u64;
    if scaled < 1 { 1 } else { scaled as u32 }
}

/// 从经典 1024×768 布局缩放到目标内部分辨率。
pub const fn layout_for_internal(width: u32, height: u32) -> LayoutConfig {
    LayoutConfig {
        internal_width: width,
        internal_height: height,
        anchor_x: scale_dimension(CLASSIC_ANCHOR_X, width, CLASSIC_WIDTH),
        anchor_y: scale_dimension(CLASSIC_ANCHOR_Y, height, CLASSIC_HEIGHT),
        tile_width: scale_dimension(CLASSIC_TILE_WIDTH, width, CLASSIC_WIDTH),
        tile_height: scale_dimension(CLASSIC_TILE_HEIGHT, height, CLASSIC_HEIGHT),
    }
}

/// 经典 1024×768 布局。
pub const fn classic_layout() -> LayoutConfig {
    LayoutConfig {
        internal_width: CLASSIC_WIDTH,
        internal_height: CLASSIC_HEIGHT,
        anchor_x: CLASSIC_ANCHOR_X,
        anchor_y: CLASSIC_ANCHOR_Y,
        tile_width: CLASSIC_TILE_WIDTH,
        tile_height: CLASSIC_TILE_HEIGHT,
    }
}

/// 相对经典基准的缩放系数（ROI、内部点换算用）。
pub fn classic_scale(internal_width: u32, internal_height: u32) -> Scale {
    Scale::new(
        internal_width as f32 / CLASSIC_WIDTH as f32,
        internal_height as f32 / CLASSIC_HEIGHT as f32,
    )
}

/// 在常见 DPI 列表中找与 `scale` 最接近的一项；偏差超过 2% 返回 `None`。
pub fn match_dpi_scale(scale: f32) -> Option<f32> {
    DPI_SCALES
        .iter()
        .map(|&candidate| ((scale - candidate).abs() / candidate, candidate))
        .filter(|(error, _)| *error <= 0.02)
        .min_by(|(left, _), (right, _)| left.total_cmp(right))
        .map(|(_, candidate)| candidate)
}

/// 截图宽 / 内宽 → 吸附后的 DPI 比例；无法吸附则返回原值。
pub fn snap_scale(scale: f32) -> f32 {
    match_dpi_scale(scale).unwrap_or(scale)
}

/// 1024×768 基准矩形（ROI 以这一层存储）。
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct BaseRect {
    /// 左上角 X（1024×768 基准）。
    pub x: f32,
    /// 左上角 Y（1024×768 基准）。
    pub y: f32,
    /// 宽度（基准）。
    pub width: f32,
    /// 高度（基准）。
    pub height: f32,
}

impl BaseRect {
    /// 构造基准矩形。
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }
}

/// 截图像素矩形。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Region {
    /// 左上角 X。
    pub x: u32,
    /// 左上角 Y。
    pub y: u32,
    /// 宽度。
    pub width: u32,
    /// 高度。
    pub height: u32,
}

impl Region {
    /// 构造像素矩形。
    pub const fn new(x: u32, y: u32, width: u32, height: u32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// 右边界（不越过 `u32::MAX`）。
    pub const fn right(self) -> u32 {
        self.x.saturating_add(self.width)
    }

    /// 下边界（不越过 `u32::MAX`）。
    pub const fn bottom(self) -> u32 {
        self.y.saturating_add(self.height)
    }

    /// 两个矩形的包围盒；空矩形按至少 1 像素处理。
    pub fn union(self, other: Self) -> Self {
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        let right = self.right().max(other.right());
        let bottom = self.bottom().max(other.bottom());
        Self {
            x,
            y,
            width: right.saturating_sub(x).max(1),
            height: bottom.saturating_sub(y).max(1),
        }
    }
}

/// 从截图（或客户区）推断出的几何。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CaptureGeometry {
    /// 截图宽度。
    pub image_width: u32,
    /// 截图高度。
    pub image_height: u32,
    /// 推断出的内部逻辑宽度。
    pub internal_width: u32,
    /// 推断出的内部逻辑高度。
    pub internal_height: u32,
    /// 截图宽 / 内宽，约等于 DPI 缩放。
    pub scale: f32,
    /// 画布相对截图顶部的偏移（标题栏等）。
    pub canvas_top: u32,
}

impl CaptureGeometry {
    /// 从截图尺寸自动推断 internal / DPI / canvas_top。
    ///
    /// 优先匹配「截图宽 / 内宽」接近常见 DPI 档位的 internal 模式；
    /// 匹配不到时按宽高比例回退到最接近的模式。
    pub fn detect(width: u32, height: u32) -> Self {
        let image_width = width as f32;
        let image_height = height as f32;
        let candidate = Self::dpi_candidate(image_width, image_height)
            .unwrap_or_else(|| Self::ratio_candidate(image_width, image_height));
        Self::from_candidate(width, height, candidate)
    }

    /// DPI 优先模式：截图像素宽 / 内部逻辑宽必须接近常见 DPI 档位。
    fn dpi_candidate(image_width: f32, image_height: f32) -> Option<ModeCandidate> {
        INTERNAL_MODES
            .iter()
            .filter_map(|&(internal_width, internal_height)| {
                let scale = image_width / internal_width as f32;
                let dpi_error = DPI_SCALES
                    .iter()
                    .map(|dpi| (scale - dpi).abs() / dpi)
                    .fold(f32::INFINITY, f32::min);
                if dpi_error > 0.02 {
                    return None;
                }

                let canvas_height = internal_height as f32 * scale;
                if canvas_height > image_height + 1.0 {
                    return None;
                }

                let canvas_top = (image_height - canvas_height).max(0.0);
                if canvas_top > image_height * 0.35 {
                    return None;
                }

                let ratio_error =
                    (scale - image_height / internal_height as f32).abs() / scale.max(1e-6);
                let score = dpi_error * 10.0 + ratio_error + canvas_top / image_height.max(1.0);
                Some(ModeCandidate {
                    internal_width,
                    internal_height,
                    scale,
                    canvas_top,
                    score,
                })
            })
            .min_by(|left, right| left.score.total_cmp(&right.score))
    }

    /// 比例回退模式：选宽高比最接近、顶部偏移最小的内部模式。
    fn ratio_candidate(image_width: f32, image_height: f32) -> ModeCandidate {
        INTERNAL_MODES
            .iter()
            .map(|&(internal_width, internal_height)| {
                let scale = image_width / internal_width as f32;
                let scale_y = image_height / internal_height as f32;
                let ratio_error = (scale - scale_y).abs() / scale.max(scale_y).max(1e-6);
                let canvas_top = (image_height - internal_height as f32 * scale).max(0.0);
                ModeCandidate {
                    internal_width,
                    internal_height,
                    scale,
                    canvas_top,
                    score: ratio_error + canvas_top / image_height.max(1.0),
                }
            })
            .min_by(|left, right| left.score.total_cmp(&right.score))
            .expect("INTERNAL_MODES 非空")
    }

    fn from_candidate(width: u32, height: u32, candidate: ModeCandidate) -> Self {
        Self {
            image_width: width,
            image_height: height,
            internal_width: candidate.internal_width,
            internal_height: candidate.internal_height,
            scale: candidate.scale,
            canvas_top: candidate.canvas_top.round().max(0.0) as u32,
        }
    }

    /// 画布宽度（内部逻辑宽 × scale）。
    pub fn canvas_width(self) -> u32 {
        (self.internal_width as f32 * self.scale).round() as u32
    }

    /// 画布高度（内部逻辑高 × scale）。
    pub fn canvas_height(self) -> u32 {
        (self.internal_height as f32 * self.scale).round() as u32
    }

    /// DPI 百分比（150 表示 150%）。
    pub fn dpi_percent(self) -> u32 {
        (self.scale * 100.0).round() as u32
    }

    /// 将 scale 吸附到常见 DPI；无法吸附则保持原值。
    pub fn snapped_scale(self) -> f32 {
        snap_scale(self.scale)
    }

    /// 由推断出的内部尺寸得到布局。
    pub fn layout(self) -> LayoutConfig {
        layout_for_internal(self.internal_width, self.internal_height)
    }

    /// 将 1024×768 基准 ROI 映射到截图像素矩形。
    pub fn roi_to_region(self, rect: BaseRect) -> Region {
        let scale = classic_scale(self.internal_width, self.internal_height);
        Region {
            x: round_u32(rect.x * scale.x * self.scale),
            y: round_u32(self.canvas_top as f32 + rect.y * scale.y * self.scale),
            width: round_size(rect.width * scale.x * self.scale),
            height: round_size(rect.height * scale.y * self.scale),
        }
    }

    /// 客户区逻辑矩形 → 截图像素（已含 canvas_top）。
    pub fn client_region_to_capture(self, region: Region) -> Region {
        Region {
            x: round_u32(region.x as f32 * self.scale),
            y: self.canvas_top + round_u32(region.y as f32 * self.scale),
            width: round_size(region.width as f32 * self.scale),
            height: round_size(region.height as f32 * self.scale),
        }
    }
}

/// 一次检测的候选模式。
#[derive(Debug, Clone, Copy)]
struct ModeCandidate {
    internal_width: u32,
    internal_height: u32,
    scale: f32,
    canvas_top: f32,
    score: f32,
}

/// 非负像素值：四舍五入并夹到 0。
fn round_u32(value: f32) -> u32 {
    value.round().max(0.0) as u32
}

/// 像素尺寸：四舍五入并至少为 1。
fn round_size(value: f32) -> u32 {
    value.round().max(1.0) as u32
}

/// 游戏 UI 固定区域（1024×768 基准）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiRoi {
    /// 属性文字块。
    AttributeText,
    /// 复活状态。
    Revive,
    /// 地图名。
    MapName,
    /// 人物坐标。
    Coordinate,
    /// HP / MP 条。
    HpMp,
    /// 自动挂机开关。
    AutoFarm,
    /// 自动捡物开关。
    AutoPick,
    /// 右侧面板。
    Panel,
}

impl UiRoi {
    /// 全部固定区域（默认模板预填用）。
    pub const ALL: [Self; 8] = [
        Self::AttributeText,
        Self::Revive,
        Self::MapName,
        Self::Coordinate,
        Self::HpMp,
        Self::AutoFarm,
        Self::AutoPick,
        Self::Panel,
    ];

    /// 1024×768 基准矩形。
    pub fn base_rect(self) -> BaseRect {
        match self {
            Self::AttributeText => BaseRect::new(2.67, 378.67, 215.33, 150.0),
            Self::Revive => BaseRect::new(2.67, 530.0, 215.33, 26.0),
            Self::MapName => BaseRect::new(1.0, 548.0, 39.0, 44.0),
            Self::Coordinate => BaseRect::new(35.0, 548.0, 92.0, 44.0),
            Self::HpMp => BaseRect::new(2.67, 720.0, 215.33, 46.0),
            Self::AutoFarm => BaseRect::new(240.0, 551.33, 114.0, 48.0),
            Self::AutoPick => BaseRect::new(716.67, 549.33, 115.33, 49.33),
            Self::Panel => BaseRect::new(824.67, 614.0, 196.0, 151.33),
        }
    }

    /// 在当前截图几何下的像素矩形。
    pub fn region(self, geometry: CaptureGeometry) -> Region {
        geometry.roi_to_region(self.base_rect())
    }
}

/// 坐标条 + 地图名合并条带（覆盖两个 ROI 并略扩边）。
pub fn coordinate_ocr_region(geometry: CaptureGeometry) -> Region {
    UiRoi::MapName
        .region(geometry)
        .union(UiRoi::Coordinate.region(geometry))
}

/// 地图名 OCR 区域。
pub fn map_name_ocr_region(geometry: CaptureGeometry) -> Region {
    UiRoi::MapName.region(geometry)
}

/// 人物坐标 OCR 区域。
pub fn player_coord_ocr_region(geometry: CaptureGeometry) -> Region {
    UiRoi::Coordinate.region(geometry)
}
