use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{
    DuplicationReport, EntityReport, FidelityDepth, FidelityTree, Language, LanguageType,
    Languages, RustComplexityReport, aggregate_language_complexity, aggregate_language_entities,
    aggregate_language_fidelity,
    classify::{CategoryBreakdown, categorize_report},
};

/// A language-keyed map used in structured machine output.
// [spec:tokei:def:output]
pub type LanguageMap = BTreeMap<LanguageType, Language>;

/// Structured machine-readable output for a tokei analysis run.
// [spec:tokei:def:output]
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct MachineOutput {
    /// Per-language statistics keyed by language type.
    #[serde(flatten)]
    pub languages: LanguageMap,
    /// Overall totals across all returned languages.
    #[serde(rename = "Total")]
    pub totals: Language,
    /// Optional fidelity aggregates.
    #[serde(rename = "Fidelity", default, skip_serializing_if = "Option::is_none")]
    pub fidelity: Option<FidelityOutput>,
    /// Optional complexity aggregates.
    #[serde(
        rename = "Complexity",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub complexity: Option<ComplexityOutput>,
    /// Optional entity aggregates.
    #[serde(rename = "Entities", default, skip_serializing_if = "Option::is_none")]
    pub entities: Option<EntitiesOutput>,
    /// Optional Rust duplication analysis.
    #[serde(
        rename = "Duplication",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub duplication: Option<DuplicationOutput>,
    /// Code/tests/docs classification breakdown.
    #[serde(rename = "Categories")]
    pub categories: CategoriesOutput,
}

impl MachineOutput {
    /// Build structured output from an analyzed language map.
    // [spec:tokei:req:output.analysis-sections]
    #[must_use]
    pub fn from_languages(
        languages: &Languages,
        fidelity_depth: Option<FidelityDepth>,
        duplication: Option<&DuplicationReport>,
    ) -> Self {
        Self {
            languages: (*languages).clone(),
            totals: languages.total(),
            fidelity: build_fidelity_output(languages, fidelity_depth),
            complexity: build_complexity_output(languages),
            entities: build_entities_output(languages),
            duplication: duplication.cloned().map(|rust| DuplicationOutput { rust }),
            categories: build_categories_output(languages),
        }
    }
}

/// Structured fidelity aggregates keyed by language type.
// [spec:tokei:def:output]
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct FidelityOutput {
    /// Per-language fidelity trees.
    #[serde(flatten)]
    pub languages: BTreeMap<LanguageType, FidelityTree>,
    /// Overall fidelity totals.
    #[serde(rename = "Total")]
    pub totals: FidelityTree,
}

/// Structured complexity aggregates keyed by language type.
// [spec:tokei:def:output]
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ComplexityOutput {
    /// Per-language complexity reports.
    #[serde(flatten)]
    pub languages: BTreeMap<LanguageType, RustComplexityReport>,
}

/// Structured entity aggregates keyed by language type.
// [spec:tokei:def:output]
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct EntitiesOutput {
    /// Per-language entity reports.
    #[serde(flatten)]
    pub languages: BTreeMap<LanguageType, EntityReport>,
    /// Overall entity totals.
    #[serde(rename = "Total")]
    pub totals: EntityReport,
}

/// Per-language code/tests/docs classification breakdown.
// [spec:tokei:def:output]
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct CategoriesOutput {
    /// Per-language category breakdowns.
    #[serde(flatten)]
    pub languages: BTreeMap<LanguageType, CategoryBreakdown>,
    /// Overall category totals.
    #[serde(rename = "Total")]
    pub total: CategoryBreakdown,
}

/// Structured Rust duplication analysis output.
// [spec:tokei:def:output]
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct DuplicationOutput {
    /// Rust duplication report.
    #[serde(rename = "Rust")]
    pub rust: DuplicationReport,
}

// [spec:tokei:req:output.analysis-sections]
fn build_fidelity_output(
    languages: &Languages,
    fidelity_depth: Option<FidelityDepth>,
) -> Option<FidelityOutput> {
    let depth = fidelity_depth?;
    let mut language_trees = BTreeMap::new();
    let mut total: Option<FidelityTree> = None;

    for (language_type, language) in languages {
        let Some(tree) = aggregate_language_fidelity(language) else {
            continue;
        };

        if let Some(total_tree) = total.as_mut() {
            total_tree.merge(&tree);
        } else {
            total = Some(tree.clone());
        }

        language_trees.insert(*language_type, tree.truncate_paths(depth));
    }

    total.map(|tree| FidelityOutput {
        languages: language_trees,
        totals: tree.truncate_paths(depth),
    })
}

// [spec:tokei:req:output.analysis-sections]
fn build_complexity_output(languages: &Languages) -> Option<ComplexityOutput> {
    let mut output = BTreeMap::new();

    for (language_type, language) in languages {
        let Some(report) = aggregate_language_complexity(language) else {
            continue;
        };
        output.insert(*language_type, report);
    }

    (!output.is_empty()).then_some(ComplexityOutput { languages: output })
}

// [spec:tokei:req:output.analysis-sections]
fn build_entities_output(languages: &Languages) -> Option<EntitiesOutput> {
    let mut output = BTreeMap::new();
    let mut total: Option<EntityReport> = None;

    for (language_type, language) in languages {
        let Some(report) = aggregate_language_entities(language) else {
            continue;
        };

        if let Some(existing) = total.as_mut() {
            existing.merge(&report);
        } else {
            total = Some(report.clone());
        }

        output.insert(*language_type, report);
    }

    total.map(|totals| EntitiesOutput {
        languages: output,
        totals,
    })
}

// [spec:tokei:req:output.analysis-sections]
fn build_categories_output(languages: &Languages) -> CategoriesOutput {
    let mut per_language = BTreeMap::new();
    let mut total = CategoryBreakdown::default();

    for (language_type, language) in languages {
        let mut cat = CategoryBreakdown::default();
        for report in &language.reports {
            let summary = report.stats.summarise();
            cat.merge(&categorize_report(
                &report.name,
                *language_type,
                summary.code,
                summary.comments,
            ));
        }
        total.merge(&cat);
        per_language.insert(*language_type, cat);
    }

    CategoriesOutput {
        languages: per_language,
        total,
    }
}
