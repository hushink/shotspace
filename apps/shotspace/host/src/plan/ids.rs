use serde::{Deserialize, Serialize};

macro_rules! string_id {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub String);

        impl $name {
            pub fn new(value: impl Into<String>) -> Self {
                Self(value.into())
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl From<&str> for $name {
            fn from(value: &str) -> Self {
                Self(value.to_owned())
            }
        }

        impl From<String> for $name {
            fn from(value: String) -> Self {
                Self(value)
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str(&self.0)
            }
        }
    };
}

string_id!(
    /// 方案唯一标识。
    PlanId
);
string_id!(
    /// 路线唯一标识。
    RouteId
);
string_id!(
    /// 环节唯一标识。
    StageId
);
string_id!(
    /// 步骤唯一标识。
    StepId
);
string_id!(
    /// 地图模板唯一标识。
    TemplateId
);
string_id!(
    /// 匹配规则组唯一标识。
    RuleGroupId
);
string_id!(
    /// 补货条目唯一标识。
    PurchaseItemId
);
