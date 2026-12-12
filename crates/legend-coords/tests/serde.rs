#![cfg(feature = "serde")]

use legend_coords::{BaseRect, LayoutConfig, MapPoint, Region};

#[test]
fn points_roundtrip_through_json() {
    let point = MapPoint::new(12, 34);
    let json = serde_json::to_string(&point).expect("序列化");
    assert_eq!(
        serde_json::from_str::<MapPoint>(&json).expect("反序列化"),
        point
    );
}

#[test]
fn layout_and_rects_roundtrip_through_json() {
    let layout = LayoutConfig {
        internal_width: 1024,
        internal_height: 768,
        anchor_x: 485,
        anchor_y: 270,
        tile_width: 48,
        tile_height: 32,
    };
    let json = serde_json::to_string(&layout).expect("序列化布局");
    assert_eq!(
        serde_json::from_str::<LayoutConfig>(&json).expect("反序列化布局"),
        layout
    );

    let base = BaseRect::new(35.0, 548.0, 92.0, 44.0);
    let json = serde_json::to_string(&base).expect("序列化基准矩形");
    assert_eq!(
        serde_json::from_str::<BaseRect>(&json).expect("反序列化基准矩形"),
        base
    );

    let region = Region::new(1, 2, 3, 4);
    let json = serde_json::to_string(&region).expect("序列化像素矩形");
    assert_eq!(
        serde_json::from_str::<Region>(&json).expect("反序列化像素矩形"),
        region
    );
}
