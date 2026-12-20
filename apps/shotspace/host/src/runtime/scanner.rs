//! 运行时窗口扫描与实例分配。
//!
//! 复用临时扫描的规则匹配（规则组、排除名单、二次确认的尺寸 / 响应 /
//! 标题排除），并在运行时补充确认窗口可见且未最小化。
//! 分配以方案库顺序优先：同一窗口只归第一个命中的启用方案。

use crate::plan::{Plan, PlanId, SecondaryCheck};
use crate::window_scan::{self, ScannedWindow};

use super::world::WindowView;

/// 一次运行时扫描得到的窗口：系统扫描结果 + 客户区视图。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeWindow {
    /// 系统枚举并匹配出的窗口快照。
    pub scanned: ScannedWindow,
    /// 客户区尺寸与屏幕原点。
    pub view: WindowView,
}

/// 运行时窗口来源抽象（真实实现枚举桌面窗口；测试用 mock）。
pub trait WindowSource: Send + Sync {
    /// 枚举当前桌面窗口并附带客户区视图。
    fn scan_windows(&self) -> Vec<RuntimeWindow>;

    /// 新实例执行前确认窗口能提供截图；测试来源默认无需预热。
    fn prewarm_window(&self, _handle: &str) -> Result<(), String> {
        Ok(())
    }
}

/// 一条窗口 → 方案分配。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowAssignment {
    /// 窗口指纹。
    pub fingerprint: String,
    /// 接管方案。
    pub plan_id: PlanId,
    /// 窗口句柄（十六进制）。
    pub handle: String,
    /// 窗口标题。
    pub title: String,
    /// 客户区视图。
    pub view: WindowView,
}

/// 按方案库顺序把运行时窗口分配给启用方案。
///
/// 逐窗口按方案库顺序找第一个命中的启用方案；同一窗口只分配一次，
/// 达到内部扫描上限后停止分配。
pub fn assign_windows(
    plans: &[Plan],
    windows: &[RuntimeWindow],
    limit: usize,
) -> Vec<WindowAssignment> {
    let mut assignments = Vec::new();
    if limit == 0 {
        return assignments;
    }

    for window in windows {
        if assignments.len() >= limit {
            break;
        }
        for plan in plans.iter().filter(|plan| plan.enabled) {
            let secondary = &plan.window_binding.match_rules.secondary_check;
            if !runtime_secondary_passes(secondary, &window.scanned) {
                continue;
            }
            let matched = window_scan::match_windows(
                &plan.window_binding,
                std::slice::from_ref(&window.scanned),
            );
            if matched
                .iter()
                .any(|candidate| candidate.fingerprint == window.scanned.fingerprint)
            {
                assignments.push(WindowAssignment {
                    fingerprint: window.scanned.fingerprint.clone(),
                    plan_id: plan.id.clone(),
                    handle: window.scanned.handle.clone(),
                    title: window.scanned.title.clone(),
                    view: window.view,
                });
                break;
            }
        }
    }

    assignments
}

/// 运行时补充的二次确认：窗口可见且未最小化（按绑定配置开关）。
fn runtime_secondary_passes(secondary: &SecondaryCheck, window: &ScannedWindow) -> bool {
    if secondary.require_visible && !window.visible {
        return false;
    }
    if secondary.require_not_minimized && window.minimized {
        return false;
    }
    true
}

#[cfg(test)]
mod tests {
    use crate::plan::{
        MatchCondition, MatchField, MatchOperator, Plan, RuleGroup, RuleLogic, SecondaryCheck,
        WindowBinding,
    };

    use super::*;

    fn window(fingerprint: &str, process: &str, handle: &str) -> RuntimeWindow {
        RuntimeWindow {
            scanned: ScannedWindow {
                fingerprint: fingerprint.into(),
                process_name: process.into(),
                process_path: format!("E:/Games/{process}"),
                app_name: process.trim_end_matches(".exe").into(),
                title: format!("{process} · 测试区"),
                class_name: "LegendWindow".into(),
                handle: handle.into(),
                width: 1024,
                height: 768,
                visible: true,
                minimized: false,
                responsive: true,
            },
            view: WindowView {
                width: 1024,
                height: 768,
                origin_x: 100,
                origin_y: 50,
            },
        }
    }

    fn binding_for(process: &str) -> WindowBinding {
        let mut binding = WindowBinding::default();
        binding.match_rules.groups = vec![RuleGroup {
            id: format!("g-{process}").into(),
            name: "主窗口".into(),
            logic: RuleLogic::And,
            conditions: vec![MatchCondition {
                field: MatchField::ProcessName,
                operator: MatchOperator::Prefix,
                value: process.into(),
            }],
        }];
        binding
    }

    fn plan(id: &str, name: &str, binding: WindowBinding) -> Plan {
        let mut plan = Plan::new(id, name);
        plan.window_binding = binding;
        plan
    }

    #[test]
    fn assign_windows_assigns_in_plan_order() {
        let plans = vec![
            plan("p1", "方案一", binding_for("Mir2")),
            plan("p2", "方案二", binding_for("Mir2")),
        ];
        let windows = vec![
            window("A", "Mir2.exe", "0x1"),
            window("B", "Mir2.exe", "0x2"),
        ];

        let assignments = assign_windows(&plans, &windows, 5);

        assert_eq!(assignments.len(), 2);
        assert_eq!(assignments[0].fingerprint, "A");
        assert_eq!(assignments[0].plan_id, "p1".into());
        assert_eq!(assignments[1].fingerprint, "B");
        assert_eq!(assignments[1].plan_id, "p1".into());
    }

    #[test]
    fn default_runtime_assigns_more_than_five_matching_windows() {
        let plans = vec![plan("p1", "方案一", binding_for("Mir2"))];
        let windows: Vec<_> = (0..6)
            .map(|index| {
                window(
                    &format!("W{index}"),
                    "Mir2.exe",
                    &format!("0x{:X}", index + 1),
                )
            })
            .collect();

        let assignments = assign_windows(
            &plans,
            &windows,
            crate::runtime::manager::RuntimeManagerConfig::default().window_limit,
        );

        assert_eq!(assignments.len(), 6);
    }

    #[test]
    fn assign_windows_skips_disabled_plans_and_respects_limit() {
        let mut disabled = plan("p0", "停用方案", binding_for("Mir2"));
        disabled.enabled = false;
        let plans = vec![
            disabled,
            plan("p1", "方案一", binding_for("Mir2")),
            plan("p2", "方案二", binding_for("Mir2")),
        ];
        let windows = vec![
            window("A", "Mir2.exe", "0x1"),
            window("B", "Mir2.exe", "0x2"),
            window("C", "Mir2.exe", "0x3"),
        ];

        let assignments = assign_windows(&plans, &windows, 2);

        assert_eq!(assignments.len(), 2);
        assert!(
            assignments
                .iter()
                .all(|item| item.plan_id == PlanId::from("p1"))
        );
        assert_eq!(assignments[0].fingerprint, "A");
        assert_eq!(assignments[1].fingerprint, "B");
    }

    #[test]
    fn assign_windows_lets_a_later_plan_take_excluded_windows() {
        let mut first = binding_for("Mir2");
        first.excluded_window_fingerprints = vec!["A".into()];
        let plans = vec![
            plan("p1", "方案一", first),
            plan("p2", "方案二", binding_for("Mir2")),
        ];
        let windows = vec![
            window("A", "Mir2.exe", "0x1"),
            window("B", "Mir2.exe", "0x2"),
        ];

        let assignments = assign_windows(&plans, &windows, 5);

        assert_eq!(assignments.len(), 2);
        assert_eq!(assignments[0].fingerprint, "A");
        assert_eq!(assignments[0].plan_id, "p2".into());
        assert_eq!(assignments[1].fingerprint, "B");
        assert_eq!(assignments[1].plan_id, "p1".into());
    }

    #[test]
    fn assign_windows_requires_visible_and_not_minimized_at_runtime() {
        let plans = vec![plan("p1", "方案一", binding_for("Mir2"))];
        let mut hidden = window("A", "Mir2.exe", "0x1");
        hidden.scanned.visible = false;
        let mut minimized = window("B", "Mir2.exe", "0x2");
        minimized.scanned.minimized = true;
        let visible = window("C", "Mir2.exe", "0x3");

        let assignments = assign_windows(&plans, &[hidden, minimized, visible], 5);

        assert_eq!(assignments.len(), 1);
        assert_eq!(assignments[0].fingerprint, "C");
    }

    #[test]
    fn assign_windows_honours_secondary_flags_when_disabled() {
        let mut binding = binding_for("Mir2");
        binding.match_rules.secondary_check = SecondaryCheck {
            require_visible: false,
            require_not_minimized: false,
            ..SecondaryCheck::default()
        };
        let plans = vec![plan("p1", "方案一", binding)];
        let mut hidden = window("A", "Mir2.exe", "0x1");
        hidden.scanned.visible = false;
        let mut minimized = window("B", "Mir2.exe", "0x2");
        minimized.scanned.minimized = true;

        let assignments = assign_windows(&plans, &[hidden, minimized], 5);

        assert_eq!(assignments.len(), 2);
    }

    #[test]
    fn assign_windows_carries_handle_title_and_view() {
        let plans = vec![plan("p1", "方案一", binding_for("Mir2"))];
        let window = window("A", "Mir2.exe", "0x1A2F");

        let assignments = assign_windows(&plans, &[window.clone()], 5);

        assert_eq!(assignments.len(), 1);
        assert_eq!(assignments[0].handle, "0x1A2F");
        assert_eq!(assignments[0].title, "Mir2.exe · 测试区");
        assert_eq!(assignments[0].view, window.view);
    }
}
