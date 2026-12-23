use crate::plan::Plan;

/// Keep comparisons independent of OCR spacing and configured display names.
pub(super) fn normalize_map_name(value: &str) -> String {
    value.chars().filter(|ch| !ch.is_whitespace()).collect()
}

/// Resolve OCR text against maps from the active plan. Exact matches take precedence.
/// Correct one substituted character only when it identifies a unique configured map.
pub(super) fn resolve_ocr_map_name(value: &str, plan: &Plan) -> String {
    let observed = normalize_map_name(value);
    if observed.is_empty() {
        return observed;
    }

    let configured: std::collections::BTreeSet<String> = plan
        .route_plan
        .routes
        .iter()
        .flat_map(|route| &route.stages)
        .map(|stage| normalize_map_name(&stage.map_name))
        .filter(|name| !name.is_empty())
        .collect();

    if configured.contains(&observed) {
        return observed;
    }

    let actual: Vec<char> = observed.chars().collect();
    if actual.len() < 4 {
        return observed;
    }
    let mut candidates = configured.into_iter().filter(|name| {
        let expected: Vec<char> = name.chars().collect();
        actual.len() == expected.len()
            && actual
                .iter()
                .zip(expected.iter())
                .filter(|(left, right)| left != right)
                .count()
                == 1
    });
    match (candidates.next(), candidates.next()) {
        (Some(unique), None) => unique,
        _ => observed,
    }
}

#[cfg(test)]
mod tests {
    use super::{normalize_map_name, resolve_ocr_map_name};
    use crate::plan::{Plan, Stage, StageId, StageKind};

    fn plan_with_maps(maps: &[&str]) -> Plan {
        let mut plan = Plan::new("test", "test plan");
        plan.route_plan.routes[0].stages = maps
            .iter()
            .enumerate()
            .map(|(index, name)| Stage {
                id: StageId::from(format!("stage-{index}")),
                name: name.to_string(),
                kind: StageKind::Transfer,
                map_name: name.to_string(),
                template_id: None,
                steps: vec![],
            })
            .collect();
        plan
    }

    #[test]
    fn map_names_are_normalized_without_fixed_aliases() {
        assert_eq!(normalize_map_name(" 天 光 城 "), "天光城");
        assert_ne!(normalize_map_name("天花城"), normalize_map_name("天光城"));
    }

    #[test]
    fn unique_configured_map_corrects_one_ocr_substitution() {
        let plan = plan_with_maps(&["天光之城", "星河之城"]);
        assert_eq!(resolve_ocr_map_name("天亮之城", &plan), "天光之城");
    }

    #[test]
    fn exact_configured_stage_wins_over_similar_later_stage() {
        let plan = plan_with_maps(&["第三大陆", "第五大陆"]);
        assert_eq!(resolve_ocr_map_name("第三大陆", &plan), "第三大陆");
    }

    #[test]
    fn ambiguous_or_unrelated_ocr_is_not_guessed() {
        let plan = plan_with_maps(&["天光之城", "天花之城"]);
        assert_eq!(resolve_ocr_map_name("天亮之城", &plan), "天亮之城");
        assert_eq!(resolve_ocr_map_name("无名之地", &plan), "无名之地");
    }
}
