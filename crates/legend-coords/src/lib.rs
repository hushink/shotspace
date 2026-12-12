//! 传奇助手坐标层：Map（地图格）↔ Internal（内部逻辑像素）↔ Client（客户区像素）↔ Screen（桌面像素）。
//!
//! 四套坐标全部双向可逆；[`CaptureGeometry`] 从截图尺寸自动推断 internal / DPI / canvas_top；
//! [`UiRoi`] 提供 1024×768 基准的默认 UI 区域。
//!
//! # 示例
//!
//! ```
//! use legend_coords::{CoordinateMapper, MapPoint, ViewContext};
//!
//! let mapper = CoordinateMapper::default();
//! let ctx = ViewContext::new(MapPoint::new(100, 100), 1024, 768, 0, 0);
//! let screen = mapper.map_to_screen(ctx, MapPoint::new(102, 101)).unwrap();
//! assert!(screen.x > 0);
//! ```

#![deny(missing_docs)]

mod geometry;
mod mapper;
mod point;

pub use geometry::{
    BaseRect, CLASSIC_ANCHOR_X, CLASSIC_ANCHOR_Y, CLASSIC_HEIGHT, CLASSIC_TILE_HEIGHT,
    CLASSIC_TILE_WIDTH, CLASSIC_WIDTH, CaptureGeometry, DPI_SCALES, INTERNAL_MODES, Region, Scale,
    UiRoi, classic_layout, classic_scale, coordinate_ocr_region, layout_for_internal,
    map_name_ocr_region, match_dpi_scale, player_coord_ocr_region, snap_scale,
};
pub use mapper::{CoordError, CoordinateMapper};
pub use point::{ClientPoint, InternalPoint, LayoutConfig, MapPoint, ScreenPoint, ViewContext};
