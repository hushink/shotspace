use legend_coords::{
    BaseRect, CLASSIC_ANCHOR_X, CLASSIC_ANCHOR_Y, CLASSIC_HEIGHT, CLASSIC_TILE_HEIGHT,
    CLASSIC_TILE_WIDTH, CLASSIC_WIDTH, CaptureGeometry, INTERNAL_MODES, Region, Scale, UiRoi,
    classic_layout, classic_scale, coordinate_ocr_region, layout_for_internal, match_dpi_scale,
    snap_scale,
};

fn approx(actual: f32, expected: f32) {
    assert!(
        (actual - expected).abs() < 0.01,
        "expected {expected}, got {actual}"
    );
}

#[test]
fn classic_constants_match_reference() {
    assert_eq!((CLASSIC_WIDTH, CLASSIC_HEIGHT), (1024, 768));
    assert_eq!((CLASSIC_ANCHOR_X, CLASSIC_ANCHOR_Y), (485, 270));
    assert_eq!((CLASSIC_TILE_WIDTH, CLASSIC_TILE_HEIGHT), (48, 32));

    let layout = classic_layout();
    assert_eq!((layout.internal_width, layout.internal_height), (1024, 768));
    assert_eq!((layout.anchor_x, layout.anchor_y), (485, 270));
    assert_eq!((layout.tile_width, layout.tile_height), (48, 32));
}

#[test]
fn layout_for_internal_scales_anchor_and_tile() {
    let layout = layout_for_internal(800, 600);
    assert_eq!((layout.internal_width, layout.internal_height), (800, 600));
    assert_eq!((layout.anchor_x, layout.anchor_y), (379, 211));
    assert_eq!((layout.tile_width, layout.tile_height), (38, 25));
    assert_eq!(layout_for_internal(1024, 768), classic_layout());
}

#[test]
fn classic_scale_is_ratio_to_1024x768() {
    let scale = classic_scale(800, 600);
    approx(scale.x, 800.0 / 1024.0);
    approx(scale.y, 600.0 / 768.0);
    assert_eq!(classic_scale(1024, 768), Scale::ONE);
}

#[test]
fn match_dpi_scale_snaps_common_values() {
    assert_eq!(match_dpi_scale(1.5), Some(1.5));
    assert_eq!(match_dpi_scale(1.49), Some(1.5));
    assert_eq!(match_dpi_scale(1.46), None);
    assert_eq!(snap_scale(1.46), 1.46);
    assert_eq!(snap_scale(1.49), 1.5);
}

#[test]
fn detect_each_internal_mode_at_native_size() {
    for (width, height) in INTERNAL_MODES {
        let geometry = CaptureGeometry::detect(width, height);
        assert_eq!(
            (geometry.internal_width, geometry.internal_height),
            (width, height),
            "native {width}x{height}"
        );
        approx(geometry.scale, 1.0);
        assert_eq!(geometry.canvas_top, 0, "native {width}x{height}");
    }
}

#[test]
fn detect_1024_at_150_with_titlebar() {
    let geometry = CaptureGeometry::detect(1536, 1253);
    assert_eq!(
        (geometry.internal_width, geometry.internal_height),
        (1024, 768)
    );
    approx(geometry.scale, 1.5);
    assert_eq!(geometry.canvas_top, 101);
    assert_eq!(geometry.dpi_percent(), 150);
    assert_eq!(geometry.canvas_width(), 1536);
    assert_eq!(geometry.canvas_height(), 1152);
}

#[test]
fn detect_client_only_1536x1152() {
    let geometry = CaptureGeometry::detect(1536, 1152);
    assert_eq!(
        (geometry.internal_width, geometry.internal_height),
        (1024, 768)
    );
    assert_eq!(geometry.canvas_top, 0);
}

#[test]
fn detect_1600x900_as_1280x720_at_125() {
    let geometry = CaptureGeometry::detect(1600, 900);
    assert_eq!(
        (geometry.internal_width, geometry.internal_height),
        (1280, 720)
    );
    approx(geometry.scale, 1.25);
    assert_eq!(geometry.canvas_top, 0);
}

#[test]
fn detect_1280x960_as_classic_at_125() {
    let geometry = CaptureGeometry::detect(1280, 960);
    assert_eq!(
        (geometry.internal_width, geometry.internal_height),
        (1024, 768)
    );
    approx(geometry.scale, 1.25);
    assert_eq!(geometry.canvas_top, 0);
}

#[test]
fn detect_1366x768_falls_back_to_1280x720() {
    let geometry = CaptureGeometry::detect(1366, 768);
    assert_eq!(
        (geometry.internal_width, geometry.internal_height),
        (1280, 720)
    );
    approx(geometry.scale, 1366.0 / 1280.0);
    assert_eq!(geometry.canvas_top, 0);
}

#[test]
fn roi_to_region_maps_1024_baseline_to_capture_pixels() {
    let geometry = CaptureGeometry::detect(1536, 1152);
    let region = geometry.roi_to_region(BaseRect::new(35.0, 548.0, 92.0, 44.0));
    assert_eq!(region, Region::new(53, 822, 138, 66));
}

#[test]
fn roi_to_region_scales_non_classic_internal_mode() {
    let geometry = CaptureGeometry::detect(1280, 720);
    let region = geometry.roi_to_region(BaseRect::new(35.0, 548.0, 92.0, 44.0));
    assert_eq!(region, Region::new(44, 514, 115, 41));
}

#[test]
fn ui_roi_coordinate_region_matches_manual_conversion() {
    let geometry = CaptureGeometry::detect(1536, 1152);
    assert_eq!(
        UiRoi::Coordinate.region(geometry),
        geometry.roi_to_region(BaseRect::new(35.0, 548.0, 92.0, 44.0))
    );
}

#[test]
fn ui_roi_base_rects_match_reference() {
    assert_eq!(
        UiRoi::Coordinate.base_rect(),
        BaseRect::new(35.0, 548.0, 92.0, 44.0)
    );
    assert_eq!(
        UiRoi::HpMp.base_rect(),
        BaseRect::new(2.67, 720.0, 215.33, 46.0)
    );
    assert_eq!(
        UiRoi::AutoFarm.base_rect(),
        BaseRect::new(240.0, 551.33, 114.0, 48.0)
    );
    assert_eq!(
        UiRoi::AutoPick.base_rect(),
        BaseRect::new(716.67, 549.33, 115.33, 49.33)
    );
}

#[test]
fn ui_roi_all_has_eight_entries() {
    assert_eq!(UiRoi::ALL.len(), 8);
}

#[test]
fn region_union_covers_both_rects() {
    let map_name = Region::new(1, 548, 39, 44);
    let coordinate = Region::new(35, 548, 92, 44);
    assert_eq!(map_name.union(coordinate), Region::new(1, 548, 126, 44));
}

#[test]
fn coordinate_ocr_region_merges_map_name_and_coordinate() {
    let geometry = CaptureGeometry::detect(1024, 768);
    assert_eq!(
        coordinate_ocr_region(geometry),
        Region::new(1, 548, 126, 44)
    );
}

#[test]
fn client_region_to_capture_adds_canvas_top() {
    let geometry = CaptureGeometry::detect(1536, 1253);
    let region = geometry.client_region_to_capture(Region::new(10, 20, 30, 40));
    assert_eq!(region, Region::new(15, 131, 45, 60));
}
