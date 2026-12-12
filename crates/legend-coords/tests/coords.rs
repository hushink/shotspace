use legend_coords::{
    ClientPoint, CoordError, CoordinateMapper, InternalPoint, LayoutConfig, MapPoint, ScreenPoint,
    ViewContext,
};

fn mapper() -> CoordinateMapper {
    CoordinateMapper::default()
}

#[test]
fn default_layout_is_classic_1024x768() {
    let layout = mapper().layout();
    assert_eq!(layout.internal_width, 1024);
    assert_eq!(layout.internal_height, 768);
    assert_eq!(layout.anchor_x, 485);
    assert_eq!(layout.anchor_y, 270);
    assert_eq!(layout.tile_width, 48);
    assert_eq!(layout.tile_height, 32);
    assert_eq!(LayoutConfig::default(), layout);
}

#[test]
fn custom_layout_is_honored() {
    let layout = LayoutConfig {
        internal_width: 800,
        internal_height: 600,
        anchor_x: 100,
        anchor_y: 100,
        tile_width: 10,
        tile_height: 10,
    };
    let mapper = CoordinateMapper::new(layout);
    assert_eq!(mapper.layout(), layout);
    assert_eq!(
        mapper.map_to_internal(MapPoint::new(5, 5), MapPoint::new(6, 6)),
        InternalPoint::new(120, 120)
    );
}

#[test]
fn map_to_internal_uses_anchor_tile_and_player_offset() {
    let m = mapper();
    let player = MapPoint::new(10, 20);
    let target = MapPoint::new(12, 19);
    assert_eq!(
        m.map_to_internal(player, target),
        InternalPoint::new(485 + 48 + 2 * 48, 270 + 32 - 32)
    );
}

#[test]
fn map_internal_roundtrip() {
    let m = mapper();
    let player = MapPoint::new(100, 200);
    let target = MapPoint::new(105, 203);
    let internal = m.map_to_internal(player, target);
    assert_eq!(m.internal_to_map(player, internal), target);
}

#[test]
fn internal_to_map_rounds_and_clamps_to_zero() {
    let m = mapper();
    let player = MapPoint::new(10, 10);
    assert_eq!(
        m.internal_to_map(player, InternalPoint::new(-1000, -1000)),
        MapPoint::new(0, 0)
    );
}

#[test]
fn internal_client_roundtrip_at_same_size() {
    let m = mapper();
    let internal = InternalPoint::new(512, 384);
    let client = m.internal_to_client(internal, 1024, 768);
    assert_eq!(client, ClientPoint::new(512, 384));
    assert_eq!(m.client_to_internal(client, 1024, 768), internal);
}

#[test]
fn internal_client_scales_with_client_size() {
    let m = mapper();
    let internal = InternalPoint::new(512, 384);
    let client = m.internal_to_client(internal, 2048, 1536);
    assert_eq!(client, ClientPoint::new(1024, 768));
    assert_eq!(m.client_to_internal(client, 2048, 1536), internal);
}

#[test]
fn client_screen_roundtrip_with_negative_origin() {
    let m = mapper();
    let client = ClientPoint::new(10, 20);
    let screen = m.client_to_screen(client, -1920, 0);
    assert_eq!(screen, ScreenPoint::new(-1910, 20));
    assert_eq!(m.screen_to_client(screen, -1920, 0), client);
}

#[test]
fn internal_screen_roundtrip() {
    let m = mapper();
    let ctx = ViewContext::new(MapPoint::new(100, 100), 1024, 768, 100, 50);
    let internal = InternalPoint::new(512, 384);
    let screen = m.internal_to_screen(internal, ctx);
    assert_eq!(screen, ScreenPoint::new(612, 434));
    assert_eq!(m.screen_to_internal(screen, ctx), internal);
}

#[test]
fn map_client_roundtrip() {
    let m = mapper();
    let player = MapPoint::new(100, 100);
    let target = MapPoint::new(102, 101);
    let client = m
        .map_to_client(player, target, 1024, 768)
        .expect("可视区内");
    assert_eq!(m.client_to_map(player, client, 1024, 768), target);
}

#[test]
fn map_screen_roundtrip_near_player() {
    let m = mapper();
    let player = MapPoint::new(100, 100);
    let target = MapPoint::new(102, 101);
    let ctx = ViewContext::new(player, 1024, 768, 100, 50);
    let screen = m.map_to_screen(ctx, target).expect("可视区内");
    assert_eq!(m.screen_to_map(ctx, screen), target);
}

#[test]
fn all_directed_pairs_are_reversible() {
    let m = mapper();
    let player = MapPoint::new(100, 100);
    let target = MapPoint::new(102, 101);
    let ctx = ViewContext::new(player, 1024, 768, 100, 50);
    let internal = m.map_to_internal(player, target);
    let client = m
        .map_to_client(player, target, 1024, 768)
        .expect("可视区内");
    let screen = m.map_to_screen(ctx, target).expect("可视区内");

    assert_eq!(m.internal_to_map(player, internal), target);
    assert_eq!(m.client_to_map(player, client, 1024, 768), target);
    assert_eq!(m.screen_to_map(ctx, screen), target);
    assert_eq!(m.internal_to_client(internal, 1024, 768), client);
    assert_eq!(m.client_to_internal(client, 1024, 768), internal);
    assert_eq!(m.client_to_screen(client, 100, 50), screen);
    assert_eq!(m.screen_to_client(screen, 100, 50), client);
    assert_eq!(m.internal_to_screen(internal, ctx), screen);
    assert_eq!(m.screen_to_internal(screen, ctx), internal);
    assert_eq!(m.map_to_screen_visible(ctx, target), Some(screen));
}

#[test]
fn map_to_client_rejects_target_out_of_view() {
    let m = mapper();
    let player = MapPoint::new(0, 0);
    let target = MapPoint::new(100, 0);
    assert!(matches!(
        m.map_to_client(player, target, 1024, 768),
        Err(CoordError::TargetOutOfView { .. })
    ));
    let ctx = ViewContext::new(player, 1024, 768, 0, 0);
    assert_eq!(m.map_to_screen_visible(ctx, target), None);
}

#[test]
fn larger_window_scales_client_point() {
    let m = mapper();
    let player = MapPoint::new(100, 100);
    let target = MapPoint::new(110, 100);
    let c1 = m
        .map_to_client(player, target, 1024, 768)
        .expect("可视区内");
    let c2 = m
        .map_to_client(player, target, 2048, 1536)
        .expect("可视区内");
    assert!((f64::from(c2.x) / f64::from(c1.x) - 2.0).abs() < 0.01);
}
