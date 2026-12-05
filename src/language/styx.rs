use std::str::FromStr;

use grep_searcher::LineStep;

use crate::{
    config::Config, fidelity::CodeLineMetric, language::LanguageType, stats::CodeStats,
    utils::ext::SliceExt,
};

#[derive(Clone, Copy, Eq, PartialEq)]
enum StyxLineRole {
    Normal,
    Literal,
    Embedded,
}

fn mark_role_range(roles: &mut [StyxLineRole], start: usize, end: usize, role: StyxLineRole) {
    if roles.is_empty() || start > end {
        return;
    }
    let max_idx = roles.len() - 1;
    if start > max_idx {
        return;
    }
    let end = end.min(max_idx);
    for slot in &mut roles[start..=end] {
        if *slot != StyxLineRole::Embedded {
            *slot = role;
        }
    }
}

fn node_line_range(node: ntreesitter_runtime::Node<'_>) -> Option<(usize, usize)> {
    if node.start_byte() >= node.end_byte() {
        return None;
    }
    let start = node.start_position().row;
    let mut end = node.end_position().row;
    if node.end_position().column == 0 && end > start {
        end -= 1;
    }
    Some((start, end))
}

fn resolve_styx_heredoc_lang(lang: &str) -> Option<LanguageType> {
    let lang = lang.trim();
    if lang.is_empty() {
        return None;
    }
    LanguageType::from_str(lang)
        .ok()
        .or_else(|| LanguageType::from_file_extension(lang))
        .or_else(|| {
            let lower = lang.to_ascii_lowercase();
            LanguageType::from_str(&lower)
                .ok()
                .or_else(|| LanguageType::from_file_extension(&lower))
        })
}

fn collect_heredoc(
    node: ntreesitter_runtime::Node<'_>,
    text: &[u8],
    roles: &mut [StyxLineRole],
    embedded_blocks: &mut Vec<(LanguageType, usize, usize)>,
) {
    let mut lang = None;
    let mut content = None;
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        match child.kind() {
            "heredoc_lang" => {
                lang = child
                    .utf8_text(text)
                    .ok()
                    .and_then(resolve_styx_heredoc_lang);
            }
            "heredoc_content" => {
                content = Some(child);
            }
            _ => {}
        }
    }

    if let Some((start, end)) = node_line_range(node) {
        mark_role_range(roles, start, end, StyxLineRole::Literal);
    }

    if let (Some(embedded_lang), Some(content_node)) = (lang, content) {
        if let Some((mut start_row, end_row)) = node_line_range(content_node) {
            let mut content_start = content_node.start_byte();
            let content_end = content_node.end_byte();
            if start_row == node.start_position().row {
                if text.get(content_start) == Some(&b'\r') {
                    content_start += 1;
                }
                if text.get(content_start) == Some(&b'\n') {
                    content_start += 1;
                    start_row += 1;
                }
            }
            if content_start < content_end && start_row <= end_row {
                mark_role_range(roles, start_row, end_row, StyxLineRole::Embedded);
                embedded_blocks.push((embedded_lang, content_start, content_end));
            }
        }
    }
}

fn collect_styx_nodes(
    node: ntreesitter_runtime::Node<'_>,
    text: &[u8],
    roles: &mut [StyxLineRole],
    embedded_blocks: &mut Vec<(LanguageType, usize, usize)>,
) {
    match node.kind() {
        "heredoc" => {
            collect_heredoc(node, text, roles, embedded_blocks);
            return;
        }
        "quoted_scalar" | "raw_scalar" => {
            if let Some((start, end)) = node_line_range(node) {
                mark_role_range(roles, start, end, StyxLineRole::Literal);
            }
            return;
        }
        _ => {}
    }

    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_styx_nodes(child, text, roles, embedded_blocks);
    }
}

// [spec:tokei:req:parser.styx-ast]
pub(super) fn parse_styx(
    text: &[u8],
    config: &Config,
    collect_code_lines: bool,
) -> Option<(CodeStats, Option<Vec<CodeLineMetric>>)> {
    let tree = crate::syntax_tree::parse_tree(LanguageType::Styx, text)?;
    let mut lines = Vec::new();
    let mut stepper = LineStep::new(b'\n', 0, text.len());
    while let Some(range) = stepper.next(text) {
        lines.push(range);
    }
    if lines.is_empty() {
        return Some((CodeStats::new(), collect_code_lines.then(Vec::new)));
    }

    let mut roles = vec![StyxLineRole::Normal; lines.len()];
    let mut embedded_blocks = Vec::new();
    collect_styx_nodes(tree.root_node(), text, &mut roles, &mut embedded_blocks);

    let mut stats = CodeStats::new();
    for (embedded_lang, start_byte, end_byte) in embedded_blocks {
        let blob = embedded_lang.parse_from_slice(&text[start_byte..end_byte], config);
        *stats.blobs.entry(embedded_lang).or_default() += blob;
    }

    let mut code_lines = collect_code_lines.then(Vec::new);
    for (line_number, ((start, end), role)) in lines.into_iter().zip(roles).enumerate() {
        let raw_line = &text[start..end];
        match role {
            StyxLineRole::Embedded => {}
            StyxLineRole::Literal => {
                stats.code += 1;
                LanguageType::push_code_line(
                    &mut code_lines,
                    line_number,
                    LanguageType::first_code_byte(start, raw_line).or(Some(start)),
                );
            }
            StyxLineRole::Normal => {
                let trimmed = raw_line.trim();
                if trimmed.is_empty() {
                    stats.blanks += 1;
                } else if trimmed.starts_with(b"//") {
                    stats.comments += 1;
                } else {
                    stats.code += 1;
                    LanguageType::push_code_line(
                        &mut code_lines,
                        line_number,
                        LanguageType::first_code_byte(start, raw_line),
                    );
                }
            }
        }
    }

    Some((stats, code_lines))
}
